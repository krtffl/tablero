use serde::Serialize;

use crate::db::duckdb::DuckDbPool;
use crate::error::TableroError;

/// A page path with its current active visitor count.
#[derive(Debug, Clone, Serialize)]
pub struct PageCount {
    pub path: String,
    pub visitors: u64,
}

/// Real-time analytics snapshot.
#[derive(Debug, Clone, Serialize)]
pub struct RealtimeData {
    pub active_visitors: u64,
    pub top_pages: Vec<PageCount>,
}

/// Count distinct visitors in the last 5 minutes and return the top 10 pages.
///
/// # Errors
///
/// Returns [`TableroError::DuckDb`] on query failure.
pub fn get_realtime_visitors(
    duck: &DuckDbPool,
    site_id: i64,
) -> Result<RealtimeData, TableroError> {
    let active_visitors: u64 = duck
        .conn
        .query_row(
            "SELECT COUNT(DISTINCT visitor_hash)
             FROM events
             WHERE site_id = ?1
               AND timestamp > now()::TIMESTAMP - INTERVAL 5 MINUTE",
            duckdb::params![site_id],
            |row| row.get(0),
        )
        .map_err(|e| TableroError::DuckDb(e.to_string()))?;

    let mut stmt = duck
        .conn
        .prepare(
            "SELECT url_path, COUNT(DISTINCT visitor_hash) AS visitors
             FROM events
             WHERE site_id = ?1
               AND timestamp > now()::TIMESTAMP - INTERVAL 5 MINUTE
             GROUP BY url_path
             ORDER BY visitors DESC
             LIMIT 10",
        )
        .map_err(|e| TableroError::DuckDb(e.to_string()))?;

    let top_pages = stmt
        .query_map(duckdb::params![site_id], |row| {
            Ok(PageCount {
                path: row.get(0)?,
                visitors: row.get(1)?,
            })
        })
        .map_err(|e| TableroError::DuckDb(e.to_string()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| TableroError::DuckDb(e.to_string()))?;

    Ok(RealtimeData {
        active_visitors,
        top_pages,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup_test_db() -> DuckDbPool {
        let pool = DuckDbPool::open_in_memory().unwrap();

        // Insert events: two visitors on different pages, timestamps in the future
        // to guarantee they fall within the 5-minute window relative to now().
        pool.conn
            .execute_batch(
                "INSERT INTO events (site_id, event_type, visitor_hash, session_hash, timestamp, url_path, url_host, device_type) VALUES
                    (1, 0, 'v1', 's1', now(), '/', 'example.com', 0),
                    (1, 0, 'v1', 's1', now(), '/about', 'example.com', 0),
                    (1, 0, 'v2', 's2', now(), '/', 'example.com', 0),
                    (1, 0, 'v3', 's3', now(), '/pricing', 'example.com', 0),
                    (2, 0, 'v4', 's4', now(), '/', 'other.com', 0);",
            )
            .unwrap();

        pool
    }

    #[test]
    fn realtime_counts_distinct_visitors() {
        let db = setup_test_db();
        let data = get_realtime_visitors(&db, 1).unwrap();
        assert_eq!(data.active_visitors, 3);
    }

    #[test]
    fn realtime_top_pages_ordered_by_visitors() {
        let db = setup_test_db();
        let data = get_realtime_visitors(&db, 1).unwrap();

        // "/" has 2 visitors (v1, v2), others have 1 each
        assert!(!data.top_pages.is_empty());
        assert_eq!(data.top_pages[0].path, "/");
        assert_eq!(data.top_pages[0].visitors, 2);
    }

    #[test]
    fn realtime_filters_by_site_id() {
        let db = setup_test_db();
        let data = get_realtime_visitors(&db, 2).unwrap();
        assert_eq!(data.active_visitors, 1);
        assert_eq!(data.top_pages.len(), 1);
    }

    #[test]
    fn realtime_empty_site() {
        let db = setup_test_db();
        let data = get_realtime_visitors(&db, 999).unwrap();
        assert_eq!(data.active_visitors, 0);
        assert!(data.top_pages.is_empty());
    }
}
