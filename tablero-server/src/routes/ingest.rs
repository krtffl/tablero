use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};

use tablero_core::event::RawEvent;
use tablero_core::ingestion::{enrich, privacy, validate};

use crate::state::AppState;

/// Maximum request body size for event ingestion (8 KB).
const MAX_BODY_SIZE: usize = 8192;

/// POST /api/event
///
/// Core ingestion endpoint. Receives tracking snippet events, validates,
/// enriches, and buffers them for batch insert into `DuckDB`.
///
/// Never returns error details to the client (info leak prevention).
/// All errors are logged server-side and result in a plain 400.
pub async fn handle_event(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> StatusCode {
    // 1. Check body size
    if body.len() > MAX_BODY_SIZE {
        tracing::debug!(size = body.len(), "request body too large");
        return StatusCode::BAD_REQUEST;
    }

    // 2. Parse JSON -> RawEvent
    let raw: RawEvent = match serde_json::from_slice(&body) {
        Ok(e) => e,
        Err(e) => {
            tracing::debug!(error = %e, "failed to parse event JSON");
            return StatusCode::BAD_REQUEST;
        }
    };

    // 3. Validate (domain registered, event type valid)
    let site_id = match validate::validate_event(&raw, &state.registered_domains) {
        Ok(id) => id,
        Err(e) => {
            tracing::debug!(error = %e, "event validation failed");
            return StatusCode::BAD_REQUEST;
        }
    };

    // 4. Extract IP and User-Agent from headers
    let ip = extract_client_ip(&headers);
    let user_agent = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");

    // 5. Get daily salt from SQLite
    let salt = {
        let sqlite = state.sqlite.lock().await;
        match sqlite.get_current_salt() {
            Ok(Some(s)) => s.salt,
            Ok(None) => {
                tracing::warn!("no active daily salt found");
                return StatusCode::BAD_REQUEST;
            }
            Err(e) => {
                tracing::error!(error = %e, "failed to fetch daily salt");
                return StatusCode::BAD_REQUEST;
            }
        }
    };

    // 6. Compute visitor_hash = SHA-256(IP + UA + salt)
    let visitor_hash = privacy::compute_visitor_hash(&ip, user_agent, &salt);

    // 7. Track session -> session_hash
    let session_hash = {
        let mut sessions = state.sessions.lock().await;
        sessions.track(&visitor_hash)
    };

    // 8. Enrich: GeoIP, device, UTM, referrer
    let country_code = state
        .geo_reader
        .as_ref()
        .and_then(|reader| reader.lookup_country(&ip));

    let strip_query = state.config.privacy.strip_query_params;
    let processed = enrich::enrich_event(
        &raw,
        site_id,
        visitor_hash,
        session_hash,
        user_agent,
        country_code,
        strip_query,
    );

    // 9. Submit to event buffer
    if let Err(e) = state.buffer.submit(processed).await {
        tracing::error!(error = %e, "failed to submit event to buffer");
        return StatusCode::BAD_REQUEST;
    }

    // 10. Return 202 Accepted
    StatusCode::ACCEPTED
}

/// Extract the client IP from standard proxy headers, falling back to
/// an empty string if none are present (the connection-level IP is not
/// directly available in axum without `ConnectInfo`).
fn extract_client_ip(headers: &HeaderMap) -> String {
    // Try standard forwarding headers in priority order
    if let Some(xff) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
        // X-Forwarded-For may contain multiple IPs; take the leftmost (client)
        if let Some(first) = xff.split(',').next() {
            let trimmed = first.trim();
            if !trimmed.is_empty() {
                return trimmed.to_owned();
            }
        }
    }

    if let Some(real_ip) = headers.get("x-real-ip").and_then(|v| v.to_str().ok()) {
        let trimmed = real_ip.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }

    String::new()
}
