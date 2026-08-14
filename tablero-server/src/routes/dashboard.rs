use std::fmt::Write as _;

use askama::Template;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use serde::Deserialize;

use tablero_core::analytics::breakdown::{self, BreakdownItem, BreakdownResult, Dimension};
use tablero_core::analytics::realtime::{self, RealtimeData};
use tablero_core::analytics::timeseries::{self, AggregateStats, Bucket, TimeseriesPoint};

use crate::state::AppState;

// ---------------------------------------------------------------------------
// Query parameters
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct DashboardQuery {
    pub period: Option<String>,
    pub page: Option<u32>,
}

// ---------------------------------------------------------------------------
// Period parsing (shared with API routes)
// ---------------------------------------------------------------------------

fn parse_period(period: &str) -> (chrono::DateTime<chrono::Utc>, chrono::DateTime<chrono::Utc>) {
    let now = chrono::Utc::now();
    let from = match period {
        "day" => now - chrono::Duration::hours(24),
        "30d" => now - chrono::Duration::days(30),
        "12mo" => now - chrono::Duration::days(365),
        // "7d" and any unrecognised period default to 7 days
        _ => now - chrono::Duration::days(7),
    };
    (from, now)
}

fn bucket_for_period(period: &str) -> Bucket {
    match period {
        "day" => Bucket::Hour,
        "12mo" => Bucket::Week,
        // 7d, 30d, and anything else use daily buckets
        _ => Bucket::Day,
    }
}

// ---------------------------------------------------------------------------
// Template rendering helper
// ---------------------------------------------------------------------------

fn render_template(tmpl: impl Template) -> Response {
    match tmpl.render() {
        Ok(html) => Html(html).into_response(),
        Err(e) => {
            tracing::error!(error = %e, "template render failed");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

// ---------------------------------------------------------------------------
// Auth page templates
// ---------------------------------------------------------------------------

#[derive(Template)]
#[template(path = "login.html")]
struct LoginTemplate {
    error: Option<String>,
}

#[derive(Template)]
#[template(path = "register.html")]
struct RegisterTemplate {
    error: Option<String>,
}

/// `GET /login`
pub async fn login_page() -> impl IntoResponse {
    render_template(LoginTemplate { error: None })
}

/// `GET /register`
pub async fn register_page() -> impl IntoResponse {
    render_template(RegisterTemplate { error: None })
}

// ---------------------------------------------------------------------------
// Overview
// ---------------------------------------------------------------------------

#[derive(Template)]
#[template(path = "dashboard/overview.html")]
struct OverviewTemplate {
    site_id: i64,
    site_name: String,
    period: String,
    active: String,
    stats: AggregateStats,
    timeseries: Vec<TimeseriesPoint>,
    max_pageviews: u64,
    top_pages: Vec<BreakdownItem>,
    top_referrers: Vec<BreakdownItem>,
    top_countries: Vec<BreakdownItem>,
}

/// `GET /dashboard/:site_id`
pub async fn overview(
    State(state): State<AppState>,
    Path(site_id): Path<i64>,
    Query(params): Query<DashboardQuery>,
) -> Response {
    let period = params.period.as_deref().unwrap_or("7d");
    let (from, to) = parse_period(period);
    let bucket = bucket_for_period(period);

    let site_name = match load_site_name(&state, site_id).await {
        Ok(name) => name,
        Err(resp) => return resp,
    };

    let duck = state.duck.lock().await;

    let aggregate = timeseries::get_aggregate_stats(&duck, site_id, from, to).unwrap_or_else(|e| {
        tracing::error!(error = %e, "aggregate stats failed");
        default_stats()
    });

    let series = timeseries::get_timeseries(&duck, site_id, from, to, bucket).unwrap_or_default();

    let max_pageviews = series.iter().map(|p| p.pageviews).max().unwrap_or(0);

    let top_pages = breakdown::get_breakdown(&duck, site_id, from, to, Dimension::Pages, 5, 0)
        .map(|r| r.items)
        .unwrap_or_default();

    let top_referrers =
        breakdown::get_breakdown(&duck, site_id, from, to, Dimension::Referrers, 5, 0)
            .map(|r| r.items)
            .unwrap_or_default();

    let top_countries =
        breakdown::get_breakdown(&duck, site_id, from, to, Dimension::Countries, 5, 0)
            .map(|r| r.items)
            .unwrap_or_default();

    render_template(OverviewTemplate {
        site_id,
        site_name,
        period: period.to_owned(),
        active: "overview".to_owned(),
        stats: aggregate,
        timeseries: series,
        max_pageviews,
        top_pages,
        top_referrers,
        top_countries,
    })
}

// ---------------------------------------------------------------------------
// Realtime
// ---------------------------------------------------------------------------

#[derive(Template)]
#[template(path = "dashboard/realtime.html")]
struct RealtimeTemplate {
    site_id: i64,
    site_name: String,
    period: String,
    active: String,
    realtime: RealtimeData,
}

/// `GET /dashboard/:site_id/realtime`
pub async fn realtime_page(
    State(state): State<AppState>,
    Path(site_id): Path<i64>,
    Query(params): Query<DashboardQuery>,
) -> Response {
    let period = params.period.as_deref().unwrap_or("7d");

    let site_name = match load_site_name(&state, site_id).await {
        Ok(name) => name,
        Err(resp) => return resp,
    };

    let duck = state.duck.lock().await;
    let data = realtime::get_realtime_visitors(&duck, site_id).unwrap_or(RealtimeData {
        active_visitors: 0,
        top_pages: vec![],
    });

    render_template(RealtimeTemplate {
        site_id,
        site_name,
        period: period.to_owned(),
        active: "realtime".to_owned(),
        realtime: data,
    })
}

/// `GET /dashboard/:site_id/realtime/fragment` (htmx partial for visitor count)
pub async fn realtime_fragment(
    State(state): State<AppState>,
    Path(site_id): Path<i64>,
) -> impl IntoResponse {
    let duck = state.duck.lock().await;
    let data = realtime::get_realtime_visitors(&duck, site_id).unwrap_or(RealtimeData {
        active_visitors: 0,
        top_pages: vec![],
    });

    Html(format!(
        r#"<div class="realtime-count">
            <span class="realtime-dot"></span>
            <span class="realtime-number">{}</span>
            <span class="realtime-label">visitantes activos</span>
        </div>"#,
        data.active_visitors
    ))
}

/// `GET /dashboard/:site_id/realtime/pages-fragment` (htmx partial for pages table)
pub async fn realtime_pages_fragment(
    State(state): State<AppState>,
    Path(site_id): Path<i64>,
) -> impl IntoResponse {
    let duck = state.duck.lock().await;
    let data = realtime::get_realtime_visitors(&duck, site_id).unwrap_or(RealtimeData {
        active_visitors: 0,
        top_pages: vec![],
    });

    let mut html = String::new();
    if data.top_pages.is_empty() {
        html.push_str(
            r#"<tr><td colspan="2" class="empty-state">Ning&uacute;n visitante activo</td></tr>"#,
        );
    } else {
        for page in &data.top_pages {
            let _ = write!(
                html,
                r#"<tr><td class="cell-name">{}</td><td class="cell-num">{}</td></tr>"#,
                escape_html(&page.path),
                page.visitors,
            );
        }
    }
    Html(html)
}

// ---------------------------------------------------------------------------
// Pages breakdown
// ---------------------------------------------------------------------------

#[derive(Template)]
#[template(path = "dashboard/pages.html")]
struct PagesTemplate {
    site_id: i64,
    site_name: String,
    period: String,
    active: String,
    breakdown: BreakdownResult,
    page: u32,
    has_more: bool,
}

/// `GET /dashboard/:site_id/pages`
pub async fn pages(
    State(state): State<AppState>,
    Path(site_id): Path<i64>,
    Query(params): Query<DashboardQuery>,
) -> Response {
    let period = params.period.as_deref().unwrap_or("7d");
    let page = params.page.unwrap_or(1).max(1);
    let (from, to) = parse_period(period);

    let site_name = match load_site_name(&state, site_id).await {
        Ok(name) => name,
        Err(resp) => return resp,
    };

    let limit: u32 = 20;
    let offset = (page - 1) * limit;
    let duck = state.duck.lock().await;
    let result = breakdown::get_breakdown(
        &duck,
        site_id,
        from,
        to,
        Dimension::Pages,
        limit + 1,
        offset,
    )
    .unwrap_or(BreakdownResult {
        items: vec![],
        total: 0,
    });

    let has_more = result.items.len() > limit as usize;
    let items = if has_more {
        result.items[..limit as usize].to_vec()
    } else {
        result.items
    };

    render_template(PagesTemplate {
        site_id,
        site_name,
        period: period.to_owned(),
        active: "pages".to_owned(),
        breakdown: BreakdownResult {
            items,
            total: result.total,
        },
        page,
        has_more,
    })
}

// ---------------------------------------------------------------------------
// Referrers breakdown
// ---------------------------------------------------------------------------

#[derive(Template)]
#[template(path = "dashboard/referrers.html")]
struct ReferrersTemplate {
    site_id: i64,
    site_name: String,
    period: String,
    active: String,
    breakdown: BreakdownResult,
    page: u32,
    has_more: bool,
}

/// `GET /dashboard/:site_id/referrers`
pub async fn referrers(
    State(state): State<AppState>,
    Path(site_id): Path<i64>,
    Query(params): Query<DashboardQuery>,
) -> Response {
    let period = params.period.as_deref().unwrap_or("7d");
    let page = params.page.unwrap_or(1).max(1);
    let (from, to) = parse_period(period);

    let site_name = match load_site_name(&state, site_id).await {
        Ok(name) => name,
        Err(resp) => return resp,
    };

    let limit: u32 = 20;
    let offset = (page - 1) * limit;
    let duck = state.duck.lock().await;
    let result = breakdown::get_breakdown(
        &duck,
        site_id,
        from,
        to,
        Dimension::Referrers,
        limit + 1,
        offset,
    )
    .unwrap_or(BreakdownResult {
        items: vec![],
        total: 0,
    });

    let has_more = result.items.len() > limit as usize;
    let items = if has_more {
        result.items[..limit as usize].to_vec()
    } else {
        result.items
    };

    render_template(ReferrersTemplate {
        site_id,
        site_name,
        period: period.to_owned(),
        active: "referrers".to_owned(),
        breakdown: BreakdownResult {
            items,
            total: result.total,
        },
        page,
        has_more,
    })
}

// ---------------------------------------------------------------------------
// Countries breakdown
// ---------------------------------------------------------------------------

#[derive(Template)]
#[template(path = "dashboard/countries.html")]
struct CountriesTemplate {
    site_id: i64,
    site_name: String,
    period: String,
    active: String,
    breakdown: BreakdownResult,
    page: u32,
    has_more: bool,
}

/// `GET /dashboard/:site_id/countries`
pub async fn countries(
    State(state): State<AppState>,
    Path(site_id): Path<i64>,
    Query(params): Query<DashboardQuery>,
) -> Response {
    let period = params.period.as_deref().unwrap_or("7d");
    let page = params.page.unwrap_or(1).max(1);
    let (from, to) = parse_period(period);

    let site_name = match load_site_name(&state, site_id).await {
        Ok(name) => name,
        Err(resp) => return resp,
    };

    let limit: u32 = 20;
    let offset = (page - 1) * limit;
    let duck = state.duck.lock().await;
    let result = breakdown::get_breakdown(
        &duck,
        site_id,
        from,
        to,
        Dimension::Countries,
        limit + 1,
        offset,
    )
    .unwrap_or(BreakdownResult {
        items: vec![],
        total: 0,
    });

    let has_more = result.items.len() > limit as usize;
    let items = if has_more {
        result.items[..limit as usize].to_vec()
    } else {
        result.items
    };

    render_template(CountriesTemplate {
        site_id,
        site_name,
        period: period.to_owned(),
        active: "countries".to_owned(),
        breakdown: BreakdownResult {
            items,
            total: result.total,
        },
        page,
        has_more,
    })
}

// ---------------------------------------------------------------------------
// Devices breakdown
// ---------------------------------------------------------------------------

#[derive(Template)]
#[template(path = "dashboard/devices.html")]
struct DevicesTemplate {
    site_id: i64,
    site_name: String,
    period: String,
    active: String,
    browsers: BreakdownResult,
    os_list: BreakdownResult,
    device_types: BreakdownResult,
}

/// `GET /dashboard/:site_id/devices`
pub async fn devices(
    State(state): State<AppState>,
    Path(site_id): Path<i64>,
    Query(params): Query<DashboardQuery>,
) -> Response {
    let period = params.period.as_deref().unwrap_or("7d");
    let (from, to) = parse_period(period);

    let site_name = match load_site_name(&state, site_id).await {
        Ok(name) => name,
        Err(resp) => return resp,
    };

    let duck = state.duck.lock().await;
    let empty = || BreakdownResult {
        items: vec![],
        total: 0,
    };

    let browsers = breakdown::get_breakdown(&duck, site_id, from, to, Dimension::Browsers, 20, 0)
        .unwrap_or_else(|_| empty());
    let os_list = breakdown::get_breakdown(&duck, site_id, from, to, Dimension::Os, 20, 0)
        .unwrap_or_else(|_| empty());
    let device_types =
        breakdown::get_breakdown(&duck, site_id, from, to, Dimension::DeviceTypes, 20, 0)
            .unwrap_or_else(|_| empty());

    render_template(DevicesTemplate {
        site_id,
        site_name,
        period: period.to_owned(),
        active: "devices".to_owned(),
        browsers,
        os_list,
        device_types,
    })
}

// ---------------------------------------------------------------------------
// UTMs breakdown
// ---------------------------------------------------------------------------

#[derive(Template)]
#[template(path = "dashboard/utms.html")]
struct UtmsTemplate {
    site_id: i64,
    site_name: String,
    period: String,
    active: String,
    utm_sources: BreakdownResult,
    utm_mediums: BreakdownResult,
    utm_campaigns: BreakdownResult,
}

/// `GET /dashboard/:site_id/utms`
pub async fn utms(
    State(state): State<AppState>,
    Path(site_id): Path<i64>,
    Query(params): Query<DashboardQuery>,
) -> Response {
    let period = params.period.as_deref().unwrap_or("7d");
    let (from, to) = parse_period(period);

    let site_name = match load_site_name(&state, site_id).await {
        Ok(name) => name,
        Err(resp) => return resp,
    };

    let duck = state.duck.lock().await;
    let empty = || BreakdownResult {
        items: vec![],
        total: 0,
    };

    let utm_sources =
        breakdown::get_breakdown(&duck, site_id, from, to, Dimension::UtmSources, 20, 0)
            .unwrap_or_else(|_| empty());
    let utm_mediums =
        breakdown::get_breakdown(&duck, site_id, from, to, Dimension::UtmMediums, 20, 0)
            .unwrap_or_else(|_| empty());
    let utm_campaigns =
        breakdown::get_breakdown(&duck, site_id, from, to, Dimension::UtmCampaigns, 20, 0)
            .unwrap_or_else(|_| empty());

    render_template(UtmsTemplate {
        site_id,
        site_name,
        period: period.to_owned(),
        active: "utms".to_owned(),
        utm_sources,
        utm_mediums,
        utm_campaigns,
    })
}

// ---------------------------------------------------------------------------
// Goals
// ---------------------------------------------------------------------------

/// Goal completion stats for template rendering.
pub struct GoalStats {
    pub name: String,
    pub completions: u64,
    pub conversion_rate: f64,
}

#[derive(Template)]
#[template(path = "dashboard/goals.html")]
struct GoalsTemplate {
    site_id: i64,
    site_name: String,
    period: String,
    active: String,
    goals: Vec<GoalStats>,
}

/// `GET /dashboard/:site_id/goals`
pub async fn goals(
    State(state): State<AppState>,
    Path(site_id): Path<i64>,
    Query(params): Query<DashboardQuery>,
) -> Response {
    let period = params.period.as_deref().unwrap_or("7d");

    let site_name = match load_site_name(&state, site_id).await {
        Ok(name) => name,
        Err(resp) => return resp,
    };

    // Goal definitions live in SQLite; completions would need DuckDB custom events.
    // For v1.0 we show configured goals with placeholder data.
    let goals = {
        let sqlite = state.sqlite.lock().await;
        sqlite
            .list_goals_for_site(site_id)
            .unwrap_or_default()
            .into_iter()
            .map(|g| GoalStats {
                name: g.name,
                completions: 0,
                conversion_rate: 0.0,
            })
            .collect()
    };

    render_template(GoalsTemplate {
        site_id,
        site_name,
        period: period.to_owned(),
        active: "goals".to_owned(),
        goals,
    })
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Load the site domain name from `SQLite`, returning an error response on failure.
async fn load_site_name(state: &AppState, site_id: i64) -> Result<String, Response> {
    let sqlite = state.sqlite.lock().await;
    match sqlite.get_site_by_id(site_id) {
        Ok(Some(site)) => Ok(site.domain),
        Ok(None) => Err(StatusCode::NOT_FOUND.into_response()),
        Err(e) => {
            tracing::error!(error = %e, site_id, "failed to load site");
            Err(StatusCode::INTERNAL_SERVER_ERROR.into_response())
        }
    }
}

/// Minimal HTML escaping for dynamic fragment content.
fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#x27;")
}

fn default_stats() -> AggregateStats {
    AggregateStats {
        pageviews: 0,
        visitors: 0,
        visits: 0,
        bounce_rate: 0.0,
        avg_duration_secs: 0.0,
        views_per_visit: 0.0,
        pageviews_change: 0.0,
        visitors_change: 0.0,
    }
}
