use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::db::duckdb::DuckDbPool;
use crate::error::TableroError;

/// A single step in a funnel analysis.
#[derive(Debug, Clone, Serialize)]
pub struct FunnelStep {
    pub path: String,
    /// Percentage of step-1 visitors who reached this step.
    pub visitors: u64,
    pub completion_rate: f64,
    /// Percentage of visitors who dropped off between the previous step and
    /// this one (relative to the previous step count).
    pub dropoff_rate: f64,
}

/// Result of a multi-step funnel analysis.
#[derive(Debug, Clone, Serialize)]
pub struct FunnelResult {
    pub steps: Vec<FunnelStep>,
}

/// Perform a multi-step funnel analysis.
///
/// Each step is a URL path. A visitor counts as having completed step N if
/// they visited the page for step N **after** visiting the page for step N-1
/// (based on timestamp ordering within the date range, across any session).
///
/// # Errors
///
/// Returns [`TableroError::DuckDb`] on query failure.
pub fn get_funnel(
    duck: &DuckDbPool,
    site_id: i64,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    steps: &[String],
) -> Result<FunnelResult, TableroError> {
    if steps.is_empty() {
        return Ok(FunnelResult { steps: vec![] });
    }

    let from_str = from.format("%Y-%m-%d %H:%M:%S").to_string();
    let to_str = to.format("%Y-%m-%d %H:%M:%S").to_string();

    // Step 1: get visitors who hit the first page
    let step1_visitors = get_visitors_for_path(duck, site_id, &from_str, &to_str, &steps[0])?;

    if step1_visitors.is_empty() {
        let funnel_steps: Vec<FunnelStep> = steps
            .iter()
            .enumerate()
            .map(|(i, path)| FunnelStep {
                path: path.clone(),
                visitors: 0,
                completion_rate: 0.0,
                dropoff_rate: if i == 0 { 0.0 } else { 100.0 },
            })
            .collect();

        return Ok(FunnelResult {
            steps: funnel_steps,
        });
    }

    #[allow(clippy::cast_precision_loss)]
    let step1_count = step1_visitors.len() as u64;

    let mut funnel_steps = vec![FunnelStep {
        path: steps[0].clone(),
        visitors: step1_count,
        completion_rate: 100.0,
        dropoff_rate: 0.0,
    }];

    // For subsequent steps, we progressively filter visitors who visited
    // each step in order (timestamp of step N > timestamp of step N-1).
    let mut current_visitors = step1_visitors;

    for (i, step_path) in steps.iter().enumerate().skip(1) {
        let prev_path = &steps[i - 1];

        #[allow(clippy::cast_precision_loss)]
        let prev_count = current_visitors.len() as u64;

        // Find visitors from current set who visited step_path after prev_path
        let next_visitors = get_sequential_visitors(
            duck,
            site_id,
            &from_str,
            &to_str,
            prev_path,
            step_path,
            &current_visitors,
        )?;

        #[allow(clippy::cast_precision_loss)]
        let next_count = next_visitors.len() as u64;

        #[allow(clippy::cast_precision_loss)]
        let completion_rate = if step1_count > 0 {
            next_count as f64 / step1_count as f64 * 100.0
        } else {
            0.0
        };

        #[allow(clippy::cast_precision_loss)]
        let dropoff_rate = if prev_count > 0 {
            (prev_count - next_count) as f64 / prev_count as f64 * 100.0
        } else {
            0.0
        };

        funnel_steps.push(FunnelStep {
            path: step_path.clone(),
            visitors: next_count,
            completion_rate,
            dropoff_rate,
        });

        current_visitors = next_visitors;
    }

    Ok(FunnelResult {
        steps: funnel_steps,
    })
}

/// Get distinct visitor hashes that visited a given path in the date range.
fn get_visitors_for_path(
    duck: &DuckDbPool,
    site_id: i64,
    from_str: &str,
    to_str: &str,
    path: &str,
) -> Result<Vec<String>, TableroError> {
    let mut stmt = duck
        .conn
        .prepare(
            "SELECT DISTINCT visitor_hash
             FROM events
             WHERE site_id = ?1
               AND timestamp >= ?2::TIMESTAMP
               AND timestamp < ?3::TIMESTAMP
               AND url_path = ?4",
        )
        .map_err(|e| TableroError::DuckDb(e.to_string()))?;

    let visitors = stmt
        .query_map(duckdb::params![site_id, from_str, to_str, path], |row| {
            row.get::<_, String>(0)
        })
        .map_err(|e| TableroError::DuckDb(e.to_string()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| TableroError::DuckDb(e.to_string()))?;

    Ok(visitors)
}

/// From a set of candidate visitors, find those who visited `next_path`
/// after visiting `prev_path` (by timestamp).
fn get_sequential_visitors(
    duck: &DuckDbPool,
    site_id: i64,
    from_str: &str,
    to_str: &str,
    prev_path: &str,
    next_path: &str,
    candidates: &[String],
) -> Result<Vec<String>, TableroError> {
    if candidates.is_empty() {
        return Ok(vec![]);
    }

    // Use parameterized list via DuckDB's list_value + UNNEST for defense-in-depth
    // (avoids string interpolation for visitor hashes)
    let placeholders: String = candidates
        .iter()
        .enumerate()
        .map(|(i, _)| format!("?{}", i + 6))
        .collect::<Vec<_>>()
        .join(", ");

    let sql = format!(
        "SELECT DISTINCT next_ev.visitor_hash
         FROM events prev_ev
         JOIN events next_ev
           ON prev_ev.visitor_hash = next_ev.visitor_hash
          AND next_ev.timestamp > prev_ev.timestamp
         WHERE prev_ev.site_id = ?1
           AND prev_ev.timestamp >= ?2::TIMESTAMP
           AND prev_ev.timestamp < ?3::TIMESTAMP
           AND prev_ev.url_path = ?4
           AND next_ev.site_id = ?1
           AND next_ev.timestamp >= ?2::TIMESTAMP
           AND next_ev.timestamp < ?3::TIMESTAMP
           AND next_ev.url_path = ?5
           AND prev_ev.visitor_hash IN ({placeholders})"
    );

    let mut stmt = duck
        .conn
        .prepare(&sql)
        .map_err(|e| TableroError::DuckDb(e.to_string()))?;

    // Build params: fixed params + candidate hashes
    use duckdb::types::Value as DuckValue;
    let mut params: Vec<DuckValue> = vec![
        DuckValue::BigInt(site_id),
        DuckValue::Text(from_str.to_owned()),
        DuckValue::Text(to_str.to_owned()),
        DuckValue::Text(prev_path.to_owned()),
        DuckValue::Text(next_path.to_owned()),
    ];
    for c in candidates {
        params.push(DuckValue::Text(c.clone()));
    }

    let param_refs: Vec<&dyn duckdb::ToSql> =
        params.iter().map(|v| v as &dyn duckdb::ToSql).collect();
    let visitors = stmt
        .query_map(&*param_refs, |row| row.get::<_, String>(0))
        .map_err(|e| TableroError::DuckDb(e.to_string()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| TableroError::DuckDb(e.to_string()))?;

    Ok(visitors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDateTime;

    fn ts(s: &str) -> DateTime<Utc> {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S")
            .unwrap()
            .and_utc()
    }

    fn setup_test_db() -> DuckDbPool {
        let pool = DuckDbPool::open_in_memory().unwrap();

        // Three visitors going through a funnel: / -> /pricing -> /signup
        // v1: completes all steps
        // v2: drops off after /pricing
        // v3: drops off after /
        pool.conn
            .execute_batch(
                "INSERT INTO events (site_id, event_type, visitor_hash, session_hash, timestamp, url_path, url_host, device_type) VALUES
                    -- v1: full funnel
                    (1, 0, 'v1', 's1', '2025-01-01 10:00:00', '/',        'example.com', 0),
                    (1, 0, 'v1', 's1', '2025-01-01 10:01:00', '/pricing', 'example.com', 0),
                    (1, 0, 'v1', 's1', '2025-01-01 10:02:00', '/signup',  'example.com', 0),
                    -- v2: drops after pricing
                    (1, 0, 'v2', 's2', '2025-01-01 11:00:00', '/',        'example.com', 0),
                    (1, 0, 'v2', 's2', '2025-01-01 11:01:00', '/pricing', 'example.com', 0),
                    -- v3: only visits /
                    (1, 0, 'v3', 's3', '2025-01-01 12:00:00', '/',        'example.com', 0);",
            )
            .unwrap();

        pool
    }

    #[test]
    fn funnel_basic_flow() {
        let db = setup_test_db();
        let result = get_funnel(
            &db,
            1,
            ts("2025-01-01 00:00:00"),
            ts("2025-01-02 00:00:00"),
            &["/".to_owned(), "/pricing".to_owned(), "/signup".to_owned()],
        )
        .unwrap();

        assert_eq!(result.steps.len(), 3);

        // Step 1: / -> 3 visitors, 100% completion
        assert_eq!(result.steps[0].visitors, 3);
        assert!((result.steps[0].completion_rate - 100.0).abs() < 0.01);
        assert!((result.steps[0].dropoff_rate - 0.0).abs() < 0.01);

        // Step 2: /pricing -> 2 visitors, ~66.67% completion, ~33.33% dropoff
        assert_eq!(result.steps[1].visitors, 2);
        assert!((result.steps[1].completion_rate - 66.666).abs() < 1.0);
        assert!((result.steps[1].dropoff_rate - 33.333).abs() < 1.0);

        // Step 3: /signup -> 1 visitor, ~33.33% completion, 50% dropoff
        assert_eq!(result.steps[2].visitors, 1);
        assert!((result.steps[2].completion_rate - 33.333).abs() < 1.0);
        assert!((result.steps[2].dropoff_rate - 50.0).abs() < 0.01);
    }

    #[test]
    fn funnel_empty_steps() {
        let db = setup_test_db();
        let result = get_funnel(
            &db,
            1,
            ts("2025-01-01 00:00:00"),
            ts("2025-01-02 00:00:00"),
            &[],
        )
        .unwrap();

        assert!(result.steps.is_empty());
    }

    #[test]
    fn funnel_no_matching_visitors() {
        let db = setup_test_db();
        let result = get_funnel(
            &db,
            1,
            ts("2025-01-01 00:00:00"),
            ts("2025-01-02 00:00:00"),
            &["/nonexistent".to_owned(), "/also-nonexistent".to_owned()],
        )
        .unwrap();

        assert_eq!(result.steps.len(), 2);
        assert_eq!(result.steps[0].visitors, 0);
        assert_eq!(result.steps[1].visitors, 0);
    }

    #[test]
    fn funnel_single_step() {
        let db = setup_test_db();
        let result = get_funnel(
            &db,
            1,
            ts("2025-01-01 00:00:00"),
            ts("2025-01-02 00:00:00"),
            &["/".to_owned()],
        )
        .unwrap();

        assert_eq!(result.steps.len(), 1);
        assert_eq!(result.steps[0].visitors, 3);
        assert!((result.steps[0].completion_rate - 100.0).abs() < 0.01);
    }

    #[test]
    fn funnel_respects_timestamp_ordering() {
        let db = DuckDbPool::open_in_memory().unwrap();

        // Visitor visits /signup BEFORE /pricing -- should NOT count as
        // completing the /pricing -> /signup step.
        db.conn
            .execute_batch(
                "INSERT INTO events (site_id, event_type, visitor_hash, session_hash, timestamp, url_path, url_host, device_type) VALUES
                    (1, 0, 'v1', 's1', '2025-01-01 10:00:00', '/',        'example.com', 0),
                    (1, 0, 'v1', 's1', '2025-01-01 10:01:00', '/signup',  'example.com', 0),
                    (1, 0, 'v1', 's1', '2025-01-01 10:02:00', '/pricing', 'example.com', 0);",
            )
            .unwrap();

        let result = get_funnel(
            &db,
            1,
            ts("2025-01-01 00:00:00"),
            ts("2025-01-02 00:00:00"),
            &["/".to_owned(), "/pricing".to_owned(), "/signup".to_owned()],
        )
        .unwrap();

        // v1 visited / then /pricing (in order) => step 2 ok
        assert_eq!(result.steps[1].visitors, 1);
        // But /signup was visited BEFORE /pricing => step 3 should be 0
        assert_eq!(result.steps[2].visitors, 0);
    }
}
