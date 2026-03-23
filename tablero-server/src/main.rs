use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use axum::middleware as axum_mw;
use axum::routing::{get, post};
use axum::Router;
use clap::Parser;
use tokio::sync::Mutex;
use tracing::info;
use tracing_subscriber::EnvFilter;

use tablero_core::db::duckdb::DuckDbPool;
use tablero_core::db::sqlite::SqlitePool;
use tablero_core::ingestion::buffer::EventBuffer;
use tablero_core::session::SessionTracker;

mod middleware;
mod routes;
mod state;

use state::AppState;

#[derive(Parser)]
#[command(name = "tablero", version, about = "Privacy-first web analytics")]
struct Cli {
    /// Path to the TOML configuration file.
    #[arg(short, long, default_value = "tablero.toml")]
    config: PathBuf,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .init();

    let cli = Cli::parse();
    let config = tablero_core::config::load_config(&cli.config)?;

    // Extract bind address before moving config into Arc
    let addr = format!("{}:{}", config.server.host, config.server.port);

    // Initialize databases
    let duck = DuckDbPool::open(std::path::Path::new(&config.database.duckdb_path))?;
    let sqlite = SqlitePool::open(std::path::Path::new(&config.database.sqlite_path))?;

    // Load registered domains from SQLite
    let domains = sqlite.get_all_domains()?;
    info!(count = domains.len(), "loaded registered domains");

    // Create a second DuckDB connection for the event buffer (it takes ownership)
    let buffer_duck = DuckDbPool::open(std::path::Path::new(&config.database.duckdb_path))?;
    let buffer = Arc::new(EventBuffer::new(buffer_duck, Some(500), Some(Duration::from_secs(5))));

    // Initialize session tracker
    let session_timeout =
        Duration::from_secs(u64::from(config.privacy.session_timeout_minutes) * 60);
    let sessions = Arc::new(Mutex::new(SessionTracker::new(session_timeout)));

    let state = AppState {
        config: Arc::new(config),
        duck: Arc::new(Mutex::new(duck)),
        sqlite: Arc::new(Mutex::new(sqlite)),
        buffer,
        sessions,
        registered_domains: Arc::new(domains),
    };

    // Build router
    //
    // Dashboard routes are behind auth middleware; public routes are not.
    let dashboard_routes = Router::new()
        .route("/dashboard/{site_id}", get(routes::dashboard::overview))
        .route(
            "/dashboard/{site_id}/realtime",
            get(routes::dashboard::realtime_page),
        )
        .route(
            "/dashboard/{site_id}/realtime/fragment",
            get(routes::dashboard::realtime_fragment),
        )
        .route(
            "/dashboard/{site_id}/realtime/pages-fragment",
            get(routes::dashboard::realtime_pages_fragment),
        )
        .route(
            "/dashboard/{site_id}/pages",
            get(routes::dashboard::pages),
        )
        .route(
            "/dashboard/{site_id}/referrers",
            get(routes::dashboard::referrers),
        )
        .route(
            "/dashboard/{site_id}/countries",
            get(routes::dashboard::countries),
        )
        .route(
            "/dashboard/{site_id}/devices",
            get(routes::dashboard::devices),
        )
        .route(
            "/dashboard/{site_id}/utms",
            get(routes::dashboard::utms),
        )
        .route(
            "/dashboard/{site_id}/goals",
            get(routes::dashboard::goals),
        )
        .layer(axum_mw::from_fn_with_state(
            state.clone(),
            middleware::auth::require_auth,
        ));

    let app = Router::new()
        // Ingestion
        .route("/api/event", post(routes::ingest::handle_event))
        // Tracking snippet
        .route("/js/tablero.js", get(routes::snippet::serve_snippet))
        // Health check
        .route("/healthz", get(routes::healthz::healthz))
        // Analytics API
        .route("/api/stats/realtime", get(routes::api::realtime_stats))
        .route("/api/stats/aggregate", get(routes::api::aggregate))
        .route("/api/stats/pages", get(routes::api::pages))
        .route("/api/stats/referrers", get(routes::api::referrers))
        .route("/api/stats/countries", get(routes::api::countries))
        .route("/api/stats/devices", get(routes::api::devices))
        // Auth (form POST handlers)
        .route("/login", post(routes::auth::login))
        .route("/register", post(routes::auth::register))
        .route("/logout", post(routes::auth::logout))
        // Auth (page GET handlers)
        .route("/login", get(routes::dashboard::login_page))
        .route("/register", get(routes::dashboard::register_page))
        // Dashboard (auth-protected)
        .merge(dashboard_routes)
        // Static files
        .nest_service(
            "/static",
            tower_http::services::ServeDir::new("tablero-server/templates/static"),
        )
        // Middleware
        .layer(middleware::cors::cors_layer())
        .with_state(state);

    info!(addr = %addr, "starting tablero server");
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    axum::serve(listener, app).await?;

    Ok(())
}
