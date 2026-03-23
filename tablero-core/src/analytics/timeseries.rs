use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::db::duckdb::DuckDbPool;
use crate::error::TableroError;

/// Time bucket granularity for timeseries queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bucket {
    Minute,
    Hour,
    Day,
    Week,
}

impl Bucket {
    /// DuckDB `date_trunc` interval string.
    const fn as_trunc(self) -> &'static str {
        match self {
            Self::Minute => "minute",
            Self::Hour => "hour",
            Self::Day => "day",
            Self::Week => "week",
        }
    }
}

/// A single data point in a timeseries.
#[derive(Debug, Clone, Serialize)]
pub struct TimeseriesPoint {
    pub timestamp: String,
    pub pageviews: u64,
    pub visitors: u64,
}

/// Aggregate statistics for a date range, with comparison to the previous
/// period of equal length.
#[derive(Debug, Clone, Serialize)]
pub struct AggregateStats {
    pub pageviews: u64,
    pub visitors: u64,
    pub visits: u64,
    pub bounce_rate: f64,
    pub avg_duration_secs: f64,
    pub views_per_visit: f64,
    /// Percentage change vs previous period.
    pub pageviews_change: f64,
    /// Percentage change vs previous period.
    pub visitors_change: f64,
}

/// Query pageviews and unique visitors over time, bucketed by the given period.
///
/// # Errors
///
/// Returns [`TableroError::DuckDb`] on query failure.
pub fn get_timeseries(
    duck: &DuckDbPool,
    site_id: i64,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    bucket: Bucket,
) -> Result<Vec<TimeseriesPoint>, TableroError> {
    let trunc = bucket.as_trunc();
    let from_str = from.format("%Y-%m-%d %H:%M:%S").to_string();
    let to_str = to.format("%Y-%m-%d %H:%M:%S").to_string();

    let sql = format!(
        "SELECT CAST(date_trunc('{trunc}', timestamp) AS VARCHAR) AS ts,
                COUNT(*) AS pageviews,
                COUNT(DISTINCT visitor_hash) AS visitors
         FROM events
         WHERE site_id = ?1
           AND timestamp >= ?2::TIMESTAMP
           AND timestamp < ?3::TIMESTAMP
         GROUP BY date_trunc('{trunc}', timestamp)
         ORDER BY date_trunc('{trunc}', timestamp)"
    );

    let mut stmt = duck
        .conn
        .prepare(&sql)
        .map_err(|e| TableroError::DuckDb(e.to_string()))?;

    let points = stmt
        .query_map(duckdb::params![site_id, from_str, to_str], |row| {
            Ok(TimeseriesPoint {
                timestamp: row.get::<_, String>(0)?,
                pageviews: row.get(1)?,
                visitors: row.get(2)?,
            })
        })
        .map_err(|e| TableroError::DuckDb(e.to_string()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| TableroError::DuckDb(e.to_string()))?;

    Ok(points)
}

/// Compute a period's raw stats (pageviews, visitors, visits, bounce rate,
/// avg session duration, views per visit).
fn compute_period_stats(
    duck: &DuckDbPool,
    site_id: i64,
    from_str: &str,
    to_str: &str,
) -> Result<(u64, u64, u64, f64, f64, f64), TableroError> {
    // Basic counts
    let (pageviews, visitors, visits): (u64, u64, u64) = duck
        .conn
        .query_row(
            "SELECT COALESCE(COUNT(*), 0),
                    COALESCE(COUNT(DISTINCT visitor_hash), 0),
                    COALESCE(COUNT(DISTINCT session_hash), 0)
             FROM events
             WHERE site_id = ?1
               AND timestamp >= ?2::TIMESTAMP
               AND timestamp < ?3::TIMESTAMP",
            duckdb::params![site_id, from_str, to_str],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .map_err(|e| TableroError::DuckDb(e.to_string()))?;

    if visits == 0 {
        return Ok((0, 0, 0, 0.0, 0.0, 0.0));
    }

    // Bounce rate: sessions with exactly 1 pageview / total sessions
    let bounced_sessions: u64 = duck
        .conn
        .query_row(
            "SELECT COUNT(*) FROM (
                SELECT session_hash
                FROM events
                WHERE site_id = ?1
                  AND timestamp >= ?2::TIMESTAMP
                  AND timestamp < ?3::TIMESTAMP
                GROUP BY session_hash
                HAVING COUNT(*) = 1
             )",
            duckdb::params![site_id, from_str, to_str],
            |row| row.get(0),
        )
        .map_err(|e| TableroError::DuckDb(e.to_string()))?;

    #[allow(clippy::cast_precision_loss)]
    let bounce_rate = bounced_sessions as f64 / visits as f64 * 100.0;

    // Average session duration (seconds between first and last event per session)
    let avg_duration: f64 = duck
        .conn
        .query_row(
            "SELECT COALESCE(AVG(dur), 0) FROM (
                SELECT EXTRACT(EPOCH FROM (MAX(timestamp) - MIN(timestamp))) AS dur
                FROM events
                WHERE site_id = ?1
                  AND timestamp >= ?2::TIMESTAMP
                  AND timestamp < ?3::TIMESTAMP
                GROUP BY session_hash
                HAVING COUNT(*) > 1
             )",
            duckdb::params![site_id, from_str, to_str],
            |row| row.get(0),
        )
        .map_err(|e| TableroError::DuckDb(e.to_string()))?;

    #[allow(clippy::cast_precision_loss)]
    let views_per_visit = pageviews as f64 / visits as f64;

    Ok((pageviews, visitors, visits, bounce_rate, avg_duration, views_per_visit))
}

/// Percentage change helper. Returns 0.0 when the previous value is 0.
#[allow(clippy::cast_precision_loss)]
fn pct_change(current: u64, previous: u64) -> f64 {
    if previous == 0 {
        if current == 0 {
            0.0
        } else {
            100.0
        }
    } else {
        (current as f64 - previous as f64) / previous as f64 * 100.0
    }
}

/// Compute aggregate stats for a date range and compare them to the
/// immediately preceding period of equal length.
///
/// # Errors
///
/// Returns [`TableroError::DuckDb`] on query failure.
pub fn get_aggregate_stats(
    duck: &DuckDbPool,
    site_id: i64,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Result<AggregateStats, TableroError> {
    let from_str = from.format("%Y-%m-%d %H:%M:%S").to_string();
    let to_str = to.format("%Y-%m-%d %H:%M:%S").to_string();

    let (pageviews, visitors, visits, bounce_rate, avg_duration_secs, views_per_visit) =
        compute_period_stats(duck, site_id, &from_str, &to_str)?;

    // Previous period: same duration, shifted back
    let duration = to - from;
    let prev_from = from - duration;
    let prev_to = from;
    let prev_from_str = prev_from.format("%Y-%m-%d %H:%M:%S").to_string();
    let prev_to_str = prev_to.format("%Y-%m-%d %H:%M:%S").to_string();

    let (prev_pageviews, prev_visitors, _, _, _, _) =
        compute_period_stats(duck, site_id, &prev_from_str, &prev_to_str)?;

    Ok(AggregateStats {
        pageviews,
        visitors,
        visits,
        bounce_rate,
        avg_duration_secs,
        views_per_visit,
        pageviews_change: pct_change(pageviews, prev_pageviews),
        visitors_change: pct_change(visitors, prev_visitors),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDateTime;

    fn setup_test_db() -> DuckDbPool {
        let pool = DuckDbPool::open_in_memory().unwrap();

        // Insert events spanning a known date range for deterministic tests
        pool.conn
            .execute_batch(
                "INSERT INTO events (site_id, event_type, visitor_hash, session_hash, timestamp, url_path, url_host, device_type) VALUES
                    -- Day 1: 2025-01-01
                    (1, 0, 'v1', 's1', '2025-01-01 10:00:00', '/',      'example.com', 0),
                    (1, 0, 'v1', 's1', '2025-01-01 10:05:00', '/about', 'example.com', 0),
                    (1, 0, 'v2', 's2', '2025-01-01 11:00:00', '/',      'example.com', 0),
                    -- Day 2: 2025-01-02
                    (1, 0, 'v1', 's3', '2025-01-02 09:00:00', '/',      'example.com', 0),
                    (1, 0, 'v3', 's4', '2025-01-02 14:00:00', '/',      'example.com', 0),
                    (1, 0, 'v3', 's4', '2025-01-02 14:02:00', '/pricing', 'example.com', 0);",
            )
            .unwrap();

        pool
    }

    fn ts(s: &str) -> DateTime<Utc> {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S")
            .unwrap()
            .and_utc()
    }

    #[test]
    fn timeseries_by_day() {
        let db = setup_test_db();
        let points = get_timeseries(
            &db,
            1,
            ts("2025-01-01 00:00:00"),
            ts("2025-01-03 00:00:00"),
            Bucket::Day,
        )
        .unwrap();

        assert_eq!(points.len(), 2);
        // Day 1: 3 pageviews, 2 visitors
        assert_eq!(points[0].pageviews, 3);
        assert_eq!(points[0].visitors, 2);
        // Day 2: 3 pageviews, 2 visitors
        assert_eq!(points[1].pageviews, 3);
        assert_eq!(points[1].visitors, 2);
    }

    #[test]
    fn timeseries_by_hour() {
        let db = setup_test_db();
        let points = get_timeseries(
            &db,
            1,
            ts("2025-01-01 00:00:00"),
            ts("2025-01-01 23:59:59"),
            Bucket::Hour,
        )
        .unwrap();

        // Two distinct hours on day 1: 10:xx and 11:xx
        assert_eq!(points.len(), 2);
    }

    #[test]
    fn aggregate_stats_basic() {
        let db = setup_test_db();
        let stats = get_aggregate_stats(
            &db,
            1,
            ts("2025-01-01 00:00:00"),
            ts("2025-01-03 00:00:00"),
        )
        .unwrap();

        assert_eq!(stats.pageviews, 6);
        assert_eq!(stats.visitors, 3);
        assert_eq!(stats.visits, 4);
        // s2 and s3 are single-event sessions => 2 bounced out of 4 => 50%
        assert!((stats.bounce_rate - 50.0).abs() < 0.01);
        assert!(stats.views_per_visit > 1.0);
    }

    #[test]
    fn aggregate_stats_empty_period() {
        let db = setup_test_db();
        let stats = get_aggregate_stats(
            &db,
            1,
            ts("2024-01-01 00:00:00"),
            ts("2024-01-02 00:00:00"),
        )
        .unwrap();

        assert_eq!(stats.pageviews, 0);
        assert_eq!(stats.visitors, 0);
        assert_eq!(stats.visits, 0);
        assert!((stats.bounce_rate - 0.0).abs() < 0.01);
    }

    #[test]
    fn aggregate_stats_comparison() {
        let db = setup_test_db();

        // Insert events in the "previous period" (Dec 31)
        db.conn
            .execute_batch(
                "INSERT INTO events (site_id, event_type, visitor_hash, session_hash, timestamp, url_path, url_host, device_type) VALUES
                    (1, 0, 'v1', 'sp1', '2024-12-31 10:00:00', '/', 'example.com', 0),
                    (1, 0, 'v2', 'sp2', '2024-12-31 11:00:00', '/', 'example.com', 0);",
            )
            .unwrap();

        // Current period: Jan 1 (3 pageviews, 2 visitors)
        // Previous period: Dec 31 (2 pageviews, 2 visitors)
        let stats = get_aggregate_stats(
            &db,
            1,
            ts("2025-01-01 00:00:00"),
            ts("2025-01-02 00:00:00"),
        )
        .unwrap();

        assert_eq!(stats.pageviews, 3);
        // pageviews changed from 2 to 3 => +50%
        assert!((stats.pageviews_change - 50.0).abs() < 0.01);
        // visitors changed from 2 to 2 => 0%
        assert!((stats.visitors_change - 0.0).abs() < 0.01);
    }

    #[test]
    fn pct_change_edge_cases() {
        assert!((pct_change(0, 0) - 0.0).abs() < f64::EPSILON);
        assert!((pct_change(10, 0) - 100.0).abs() < f64::EPSILON);
        assert!((pct_change(10, 10) - 0.0).abs() < f64::EPSILON);
        assert!((pct_change(15, 10) - 50.0).abs() < f64::EPSILON);
    }
}
