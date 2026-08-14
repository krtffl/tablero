use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use axum::Router;
use axum::middleware as axum_mw;
use axum::routing::{get, post};
use clap::Parser;
use tokio::sync::Mutex;
use tracing::{debug, info, warn};
use tracing_subscriber::EnvFilter;

use tablero_core::db::duckdb::DuckDbPool;
use tablero_core::db::sqlite::SqlitePool;
use tablero_core::geo::GeoIpReader;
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

// 187 lines against clippy's 100. main() is a flat startup sequence — config,
// tracing, DB pools, router, background tasks, listener — read top to bottom.
#[allow(clippy::too_many_lines)]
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

    // Initialize compliance schema when feature is enabled
    #[cfg(feature = "compliance")]
    {
        tablero_compliance::db::init_compliance_schema(sqlite.connection())?;
        info!("compliance schema initialized");
    }

    // Load registered domains from SQLite
    let domains = sqlite.get_all_domains()?;
    info!(count = domains.len(), "loaded registered domains");

    // Create a second DuckDB connection for the event buffer (it takes ownership)
    let buffer_duck = DuckDbPool::open(std::path::Path::new(&config.database.duckdb_path))?;
    let buffer = Arc::new(EventBuffer::new(
        buffer_duck,
        Some(500),
        Some(Duration::from_secs(5)),
    ));

    // Initialize session tracker
    let session_timeout =
        Duration::from_secs(u64::from(config.privacy.session_timeout_minutes) * 60);
    let sessions = Arc::new(Mutex::new(SessionTracker::new(session_timeout)));

    // Initialize optional GeoIP reader
    let geo_reader = config.geoip.as_ref().and_then(|geoip_config| {
        let path = std::path::Path::new(&geoip_config.database_path);
        if !path.exists() {
            warn!(
                path = %geoip_config.database_path,
                "geoip database file not found, GeoIP enrichment disabled"
            );
            return None;
        }
        match GeoIpReader::open(path) {
            Ok(reader) => {
                info!(path = %geoip_config.database_path, "geoip database loaded");
                Some(Arc::new(reader))
            }
            Err(e) => {
                warn!(
                    path = %geoip_config.database_path,
                    error = %e,
                    "failed to open geoip database, GeoIP enrichment disabled"
                );
                None
            }
        }
    });

    // Load compliance rules and checklists when feature is enabled
    #[cfg(feature = "compliance")]
    let (compliance_trees, compliance_checklists) = {
        let rules_dir = std::path::Path::new("tablero-compliance/rules/classification");
        let checklists_dir = std::path::Path::new("tablero-compliance/rules/checklists");

        let trees = tablero_compliance::rules::loader::load_trees_from_dir(rules_dir)
            .unwrap_or_else(|e| {
                warn!(error = %e, "failed to load compliance classification trees");
                std::collections::HashMap::new()
            });
        info!(
            count = trees.len(),
            "loaded compliance classification trees"
        );

        let checklists =
            tablero_compliance::checklist::definition::load_checklists_from_dir(checklists_dir)
                .unwrap_or_else(|e| {
                    warn!(error = %e, "failed to load compliance checklists");
                    std::collections::HashMap::new()
                });
        info!(count = checklists.len(), "loaded compliance checklists");

        (Some(Arc::new(trees)), Some(Arc::new(checklists)))
    };

    let state = AppState {
        config: Arc::new(config),
        duck: Arc::new(Mutex::new(duck)),
        sqlite: Arc::new(Mutex::new(sqlite)),
        buffer,
        sessions,
        registered_domains: Arc::new(domains),
        geo_reader,
        #[cfg(feature = "compliance")]
        compliance_trees,
        #[cfg(feature = "compliance")]
        compliance_checklists,
    };

    // --- Background task: salt rotation ---
    {
        let sqlite_for_salt = state.sqlite.clone();
        let salt_hours = state.config.privacy.salt_rotation_hours;
        // Ensure today's salt exists on startup
        {
            let db = sqlite_for_salt.lock().await;
            if let Err(e) = db.get_or_create_today_salt(salt_hours) {
                warn!(error = %e, "failed to initialize daily salt");
            }
        }
        tokio::spawn(async move {
            loop {
                // Sleep until the salt rotation interval elapses
                tokio::time::sleep(Duration::from_secs(u64::from(salt_hours) * 3600)).await;
                let db = sqlite_for_salt.lock().await;
                match db.get_or_create_today_salt(salt_hours) {
                    Ok(_) => info!("daily_salt_rotated"),
                    Err(e) => warn!(error = %e, "salt_rotation_failed"),
                }
            }
        });
    }

    // --- Background task: session memory cleanup ---
    {
        let sessions_for_cleanup = state.sessions.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_mins(5));
            loop {
                interval.tick().await;
                let mut tracker = sessions_for_cleanup.lock().await;
                tracker.cleanup_expired();
                debug!(active_sessions = tracker.active_count(), "session_cleanup");
            }
        });
    }

    // --- Rate limiter for ingestion endpoint ---
    let _rate_limiter = middleware::rate_limit::create_limiter(
        state.config.rate_limit.per_site_events_per_second,
        state.config.rate_limit.burst_multiplier,
    );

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
        .route("/dashboard/{site_id}/pages", get(routes::dashboard::pages))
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
        .route("/dashboard/{site_id}/utms", get(routes::dashboard::utms))
        .route("/dashboard/{site_id}/goals", get(routes::dashboard::goals))
        .layer(axum_mw::from_fn_with_state(
            state.clone(),
            middleware::auth::require_auth,
        ));

    #[allow(unused_mut)]
    let mut app = Router::new()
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
        .merge(dashboard_routes);

    // P7 cumpleia: merge compliance routes when feature is enabled
    #[cfg(feature = "compliance")]
    {
        app = app.merge(routes::compliance::compliance::router());
    }

    let app = app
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
