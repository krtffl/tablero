use std::path::Path;

use tracing::info;

use crate::error::TableroError;
use crate::event::ProcessedEvent;

/// Wrapper around a `DuckDB` connection for analytics event storage.
pub struct DuckDbPool {
    pub(crate) conn: duckdb::Connection,
}

impl DuckDbPool {
    /// Open (or create) a `DuckDB` database at the given path and run
    /// schema migrations.
    ///
    /// # Errors
    ///
    /// Returns [`TableroError::DuckDb`] if the connection or migration fails.
    pub fn open(path: &Path) -> Result<Self, TableroError> {
        let conn =
            duckdb::Connection::open(path).map_err(|e| TableroError::DuckDb(e.to_string()))?;

        let pool = Self { conn };
        pool.init()?;

        info!(path = %path.display(), "DuckDB initialized");
        Ok(pool)
    }

    /// Open an in-memory `DuckDB` database (useful for testing).
    ///
    /// # Errors
    ///
    /// Returns [`TableroError::DuckDb`] on failure.
    pub fn open_in_memory() -> Result<Self, TableroError> {
        let conn = duckdb::Connection::open_in_memory()
            .map_err(|e| TableroError::DuckDb(e.to_string()))?;

        let pool = Self { conn };
        pool.init()?;
        Ok(pool)
    }

    /// Run schema migrations.
    fn init(&self) -> Result<(), TableroError> {
        self.conn
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS events (
                    site_id BIGINT NOT NULL,
                    event_type TINYINT NOT NULL,
                    visitor_hash VARCHAR NOT NULL,
                    session_hash VARCHAR NOT NULL,
                    timestamp TIMESTAMP NOT NULL,
                    url_path VARCHAR NOT NULL,
                    url_host VARCHAR NOT NULL,
                    referrer_source VARCHAR,
                    referrer_medium VARCHAR,
                    utm_source VARCHAR,
                    utm_medium VARCHAR,
                    utm_campaign VARCHAR,
                    utm_term VARCHAR,
                    utm_content VARCHAR,
                    country_code VARCHAR(2),
                    browser VARCHAR,
                    browser_version VARCHAR,
                    os VARCHAR,
                    os_version VARCHAR,
                    device_type TINYINT NOT NULL,
                    screen_width SMALLINT,
                    goal_name VARCHAR,
                    props JSON
                );",
            )
            .map_err(|e| TableroError::DuckDb(e.to_string()))?;

        Ok(())
    }

    /// Insert a batch of processed events into `DuckDB`.
    ///
    /// # Errors
    ///
    /// Returns [`TableroError::DuckDb`] if the batch insert fails.
    pub fn insert_events_batch(&self, events: &[ProcessedEvent]) -> Result<(), TableroError> {
        if events.is_empty() {
            return Ok(());
        }

        let mut stmt = self
            .conn
            .prepare(
                "INSERT INTO events (
                    site_id, event_type, visitor_hash, session_hash, timestamp,
                    url_path, url_host, referrer_source, referrer_medium,
                    utm_source, utm_medium, utm_campaign, utm_term, utm_content,
                    country_code, browser, browser_version, os, os_version,
                    device_type, screen_width, goal_name, props
                ) VALUES (
                    ?, ?, ?, ?, ?,
                    ?, ?, ?, ?,
                    ?, ?, ?, ?, ?,
                    ?, ?, ?, ?, ?,
                    ?, ?, ?, ?
                )",
            )
            .map_err(|e| TableroError::DuckDb(e.to_string()))?;

        for event in events {
            let props_json = event
                .props
                .as_ref()
                .map(|v| serde_json::to_string(v).unwrap_or_default());

            let timestamp_str = event.timestamp.format("%Y-%m-%d %H:%M:%S%.f").to_string();

            stmt.execute(duckdb::params![
                event.site_id,
                event.event_type,
                event.visitor_hash,
                event.session_hash,
                timestamp_str,
                event.url_path,
                event.url_host,
                event.referrer_source,
                event.referrer_medium,
                event.utm_source,
                event.utm_medium,
                event.utm_campaign,
                event.utm_term,
                event.utm_content,
                event.country_code,
                event.browser,
                event.browser_version,
                event.os,
                event.os_version,
                event.device_type,
                event.screen_width,
                event.goal_name,
                props_json,
            ])
            .map_err(|e| TableroError::DuckDb(e.to_string()))?;
        }

        Ok(())
    }
}
