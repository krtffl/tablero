use axum::Json;
use axum::extract::{Query, State};
use axum::response::IntoResponse;
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use tablero_core::analytics::realtime;

use crate::state::AppState;

// ---------------------------------------------------------------------------
// Query parameter structs
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct StatsQuery {
    pub site_id: i64,
    pub period: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct BreakdownQuery {
    /// Deserialized from the query string but never read by the handler.
    #[allow(dead_code)]
    pub site_id: i64,
    pub period: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct DeviceQuery {
    /// Deserialized from the query string but never read by the handler.
    #[allow(dead_code)]
    pub site_id: i64,
    pub period: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub breakdown: Option<String>,
}

// ---------------------------------------------------------------------------
// Shared response types (stubs until analytics module is complete)
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct AggregateStats {
    pub visitors: u64,
    pub pageviews: u64,
    pub sessions: u64,
    pub bounce_rate: f64,
    pub avg_session_duration: f64,
}

#[derive(Debug, Serialize)]
pub struct BreakdownEntry {
    pub name: String,
    pub visitors: u64,
    pub pageviews: u64,
}

// ---------------------------------------------------------------------------
// Period parsing
// ---------------------------------------------------------------------------

/// Parse a period string into a `(from, to)` `DateTime<Utc>` pair.
fn parse_period(period: &str) -> (DateTime<Utc>, DateTime<Utc>) {
    let now = Utc::now();
    let from = match period {
        "day" => now - Duration::hours(24),
        "30d" => now - Duration::days(30),
        "month" => now
            .date_naive()
            .with_day(1)
            .and_then(|d: NaiveDate| d.and_hms_opt(0, 0, 0))
            .map_or(now - Duration::days(30), |dt| dt.and_utc()),
        "6mo" => now - Duration::days(180),
        "12mo" => now - Duration::days(365),
        // "7d" and any unrecognised period default to 7 days
        _ => now - Duration::days(7),
    };
    (from, now)
}

/// Resolve the time range from query parameters, preferring explicit
/// `from`/`to` over the `period` shorthand.
fn resolve_time_range(
    period: Option<&str>,
    from: Option<&str>,
    to: Option<&str>,
) -> (DateTime<Utc>, DateTime<Utc>) {
    if let (Some(f), Some(t)) = (from, to)
        && let (Ok(from_dt), Ok(to_dt)) = (f.parse::<DateTime<Utc>>(), t.parse::<DateTime<Utc>>())
    {
        return (from_dt, to_dt);
    }
    let period_str = period.unwrap_or("7d");
    parse_period(period_str)
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

/// `GET /api/stats/realtime?site_id=1`
pub async fn realtime_stats(
    State(state): State<AppState>,
    Query(params): Query<StatsQuery>,
) -> impl IntoResponse {
    let duck = state.duck.lock().await;
    match realtime::get_realtime_visitors(&duck, params.site_id) {
        Ok(data) => Json(serde_json::json!({
            "active_visitors": data.active_visitors,
            "top_pages": data.top_pages,
        }))
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, site_id = params.site_id, "realtime query failed");
            axum::http::StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

/// `GET /api/stats/aggregate?site_id=1&period=7d`
///
/// Returns aggregate stats for the given time period.
/// Stub implementation until the timeseries analytics module is complete.
pub async fn aggregate(
    State(_state): State<AppState>,
    Query(params): Query<StatsQuery>,
) -> impl IntoResponse {
    let (_from, _to) = resolve_time_range(
        params.period.as_deref(),
        params.from.as_deref(),
        params.to.as_deref(),
    );

    // TODO: Wire to analytics::timeseries once implemented
    Json(AggregateStats {
        visitors: 0,
        pageviews: 0,
        sessions: 0,
        bounce_rate: 0.0,
        avg_session_duration: 0.0,
    })
}

/// `GET /api/stats/pages?site_id=1&period=7d&limit=10`
///
/// Returns page-level breakdown. Stub until `analytics::breakdown` is complete.
pub async fn pages(
    State(_state): State<AppState>,
    Query(params): Query<BreakdownQuery>,
) -> impl IntoResponse {
    let (_from, _to) = resolve_time_range(
        params.period.as_deref(),
        params.from.as_deref(),
        params.to.as_deref(),
    );
    let _limit = params.limit.unwrap_or(10);
    let _offset = params.offset.unwrap_or(0);

    // TODO: Wire to analytics::breakdown once implemented
    Json(serde_json::json!({
        "results": Vec::<BreakdownEntry>::new(),
    }))
}

/// `GET /api/stats/referrers?site_id=1&period=7d`
///
/// Returns referrer breakdown. Stub until `analytics::breakdown` is complete.
pub async fn referrers(
    State(_state): State<AppState>,
    Query(params): Query<BreakdownQuery>,
) -> impl IntoResponse {
    let (_from, _to) = resolve_time_range(
        params.period.as_deref(),
        params.from.as_deref(),
        params.to.as_deref(),
    );
    let _limit = params.limit.unwrap_or(10);
    let _offset = params.offset.unwrap_or(0);

    // TODO: Wire to analytics::breakdown once implemented
    Json(serde_json::json!({
        "results": Vec::<BreakdownEntry>::new(),
    }))
}

/// `GET /api/stats/countries?site_id=1&period=7d`
///
/// Returns country breakdown. Stub until `analytics::breakdown` is complete.
pub async fn countries(
    State(_state): State<AppState>,
    Query(params): Query<BreakdownQuery>,
) -> impl IntoResponse {
    let (_from, _to) = resolve_time_range(
        params.period.as_deref(),
        params.from.as_deref(),
        params.to.as_deref(),
    );
    let _limit = params.limit.unwrap_or(10);
    let _offset = params.offset.unwrap_or(0);

    // TODO: Wire to analytics::breakdown once implemented
    Json(serde_json::json!({
        "results": Vec::<BreakdownEntry>::new(),
    }))
}

/// `GET /api/stats/devices?site_id=1&period=7d&breakdown=device_type`
///
/// Returns device breakdown. Stub until `analytics::breakdown` is complete.
pub async fn devices(
    State(_state): State<AppState>,
    Query(params): Query<DeviceQuery>,
) -> impl IntoResponse {
    let (_from, _to) = resolve_time_range(
        params.period.as_deref(),
        params.from.as_deref(),
        params.to.as_deref(),
    );
    let _breakdown = params.breakdown.as_deref().unwrap_or("device_type");

    // TODO: Wire to analytics::breakdown once implemented
    Json(serde_json::json!({
        "results": Vec::<BreakdownEntry>::new(),
    }))
}
