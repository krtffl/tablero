use std::collections::HashMap;
use std::sync::Arc;

use tokio::sync::Mutex;

use tablero_core::config::Config;
use tablero_core::db::duckdb::DuckDbPool;
use tablero_core::db::sqlite::SqlitePool;
use tablero_core::geo::GeoIpReader;
use tablero_core::ingestion::buffer::EventBuffer;
use tablero_core::session::SessionTracker;

/// Shared application state for all axum routes.
///
/// `DuckDB` and `SQLite` connections are not `Sync`, so they live behind
/// a `Mutex` to satisfy axum's `Send + Sync + Clone` requirement.
#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub duck: Arc<Mutex<DuckDbPool>>,
    pub sqlite: Arc<Mutex<SqlitePool>>,
    pub buffer: Arc<EventBuffer>,
    pub sessions: Arc<Mutex<SessionTracker>>,
    pub registered_domains: Arc<HashMap<String, i64>>,
    pub geo_reader: Option<Arc<GeoIpReader>>,

    // P7 cumpleia: compliance module fields
    #[cfg(feature = "compliance")]
    pub compliance_trees: Option<Arc<HashMap<String, tablero_compliance::rules::DecisionTree>>>,
    #[cfg(feature = "compliance")]
    pub compliance_checklists: Option<
        Arc<HashMap<String, tablero_compliance::checklist::definition::ChecklistDefinition>>,
    >,
}
