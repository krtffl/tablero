use std::net::IpAddr;
use std::num::NonZeroU32;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use governor::clock::DefaultClock;
use governor::state::keyed::DefaultKeyedStateStore;
use governor::{Quota, RateLimiter};

/// Keyed rate limiter: one bucket per IP address.
pub type KeyedLimiter = RateLimiter<IpAddr, DefaultKeyedStateStore<IpAddr>, DefaultClock>;

/// Create a global rate limiter for the ingestion endpoint.
///
/// `events_per_second` controls the sustained rate; burst allows a short spike
/// of up to `burst_multiplier * events_per_second` events.
pub fn create_limiter(events_per_second: u32, burst_multiplier: u32) -> Arc<KeyedLimiter> {
    let burst = events_per_second.saturating_mul(burst_multiplier).max(1);
    let quota = Quota::per_second(
        NonZeroU32::new(events_per_second.max(1)).expect("events_per_second > 0"),
    )
    .allow_burst(NonZeroU32::new(burst).expect("burst > 0"));

    Arc::new(RateLimiter::keyed(quota))
}

/// Axum middleware that rate-limits requests by client IP.
///
/// NOT CURRENTLY WIRED UP. `main()` calls `create_limiter` but binds the result
/// to `_rate_limiter` and never attaches this middleware to the router, so the
/// server runs with no rate limiting at all. Suppressed rather than deleted
/// because the intent is to attach it — see the tracking issue.
#[allow(dead_code)]
pub async fn rate_limit_middleware(
    ConnectInfo(addr): ConnectInfo<std::net::SocketAddr>,
    request: Request<Body>,
    next: Next,
) -> Response {
    // Extract the limiter from request extensions (set in main.rs layer)
    let limiter = request.extensions().get::<Arc<KeyedLimiter>>().cloned();

    if let Some(limiter) = limiter {
        match limiter.check_key(&addr.ip()) {
            Ok(()) => {}
            Err(not_until) => {
                let wait = not_until.wait_time_from(governor::clock::Clock::now(
                    &governor::clock::DefaultClock::default(),
                ));
                return (
                    StatusCode::TOO_MANY_REQUESTS,
                    [("retry-after", wait.as_secs().to_string())],
                    "Rate limit exceeded",
                )
                    .into_response();
            }
        }
    }

    next.run(request).await
}
