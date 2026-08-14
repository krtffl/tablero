use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::db::duckdb::DuckDbPool;
use crate::error::TableroError;

/// Dimensions available for breakdown queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dimension {
    Pages,
    EntryPages,
    ExitPages,
    Referrers,
    Countries,
    Browsers,
    Os,
    DeviceTypes,
    UtmSources,
    UtmMediums,
    UtmCampaigns,
}

impl Dimension {
    /// The raw `DuckDB` column (or expression) for this dimension.
    fn column_expr(self) -> &'static str {
        match self {
            Self::Pages | Self::EntryPages | Self::ExitPages => "url_path",
            Self::Referrers => "referrer_source",
            Self::Countries => "country_code",
            Self::Browsers => "browser",
            Self::Os => "os",
            Self::DeviceTypes => "device_type",
            Self::UtmSources => "utm_source",
            Self::UtmMediums => "utm_medium",
            Self::UtmCampaigns => "utm_campaign",
        }
    }
}

/// A single row in a breakdown result.
#[derive(Debug, Clone, Serialize)]
pub struct BreakdownItem {
    pub name: String,
    pub visitors: u64,
    pub pageviews: u64,
    pub percentage: f64,
}

/// Paginated breakdown result.
#[derive(Debug, Clone, Serialize)]
pub struct BreakdownResult {
    pub items: Vec<BreakdownItem>,
    pub total: u64,
}

/// Translate raw `device_type` integer to Spanish label.
fn device_type_label(raw: &str) -> String {
    match raw {
        "0" => "Escritorio".to_owned(),
        "1" => "Movil".to_owned(),
        "2" => "Tablet".to_owned(),
        _ => "Desconocido".to_owned(),
    }
}

/// Apply Spanish-friendly display transformations to a dimension value.
fn display_name(dim: Dimension, raw: Option<String>) -> String {
    match dim {
        Dimension::DeviceTypes => device_type_label(&raw.unwrap_or_default()),
        Dimension::Referrers => raw.unwrap_or_else(|| "(directo)".to_owned()),
        Dimension::Countries => match raw.as_deref() {
            Some("ES") => "Espana".to_owned(),
            Some(code) => code.to_owned(),
            None => "Desconocido".to_owned(),
        },
        _ => raw.unwrap_or_else(|| "Desconocido".to_owned()),
    }
}

/// Get top-N breakdown for a dimension with pagination.
///
/// For `EntryPages` only the first event per session is considered.
/// For `ExitPages` only the last event per session is considered.
///
/// # Errors
///
/// Returns [`TableroError::DuckDb`] on query failure.
// 109 lines against clippy's 100: this is a single flat SQL-building function
// with one branch per dimension. Splitting it would scatter one query across
// several functions for no readability gain.
#[allow(clippy::too_many_lines)]
pub fn get_breakdown(
    duck: &DuckDbPool,
    site_id: i64,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    dimension: Dimension,
    limit: u32,
    offset: u32,
) -> Result<BreakdownResult, TableroError> {
    let from_str = from.format("%Y-%m-%d %H:%M:%S").to_string();
    let to_str = to.format("%Y-%m-%d %H:%M:%S").to_string();

    let col = dimension.column_expr();

    // Total distinct visitors for percentage calculation
    let total_visitors: u64 = duck
        .conn
        .query_row(
            "SELECT COALESCE(COUNT(DISTINCT visitor_hash), 0)
             FROM events
             WHERE site_id = ?1
               AND timestamp >= ?2::TIMESTAMP
               AND timestamp < ?3::TIMESTAMP",
            duckdb::params![site_id, from_str, to_str],
            |row| row.get(0),
        )
        .map_err(|e| TableroError::DuckDb(e.to_string()))?;

    let sql = match dimension {
        Dimension::EntryPages => "WITH entry AS (
                SELECT session_hash, url_path,
                       ROW_NUMBER() OVER (PARTITION BY session_hash ORDER BY timestamp ASC) AS rn
                FROM events
                WHERE site_id = ?1
                  AND timestamp >= ?2::TIMESTAMP
                  AND timestamp < ?3::TIMESTAMP
            )
            SELECT entry.url_path AS dim_val,
                   COUNT(DISTINCT e.visitor_hash) AS visitors,
                   COUNT(*) AS pageviews
            FROM entry
            JOIN events e ON entry.session_hash = e.session_hash
                         AND e.site_id = ?1
                         AND e.timestamp >= ?2::TIMESTAMP
                         AND e.timestamp < ?3::TIMESTAMP
            WHERE entry.rn = 1
            GROUP BY entry.url_path
            ORDER BY visitors DESC
            LIMIT ?4 OFFSET ?5"
            .to_owned(),
        Dimension::ExitPages => "WITH exit_page AS (
                SELECT session_hash, url_path,
                       ROW_NUMBER() OVER (PARTITION BY session_hash ORDER BY timestamp DESC) AS rn
                FROM events
                WHERE site_id = ?1
                  AND timestamp >= ?2::TIMESTAMP
                  AND timestamp < ?3::TIMESTAMP
            )
            SELECT exit_page.url_path AS dim_val,
                   COUNT(DISTINCT e.visitor_hash) AS visitors,
                   COUNT(*) AS pageviews
            FROM exit_page
            JOIN events e ON exit_page.session_hash = e.session_hash
                         AND e.site_id = ?1
                         AND e.timestamp >= ?2::TIMESTAMP
                         AND e.timestamp < ?3::TIMESTAMP
            WHERE exit_page.rn = 1
            GROUP BY exit_page.url_path
            ORDER BY visitors DESC
            LIMIT ?4 OFFSET ?5"
            .to_owned(),
        _ => format!(
            "SELECT CAST({col} AS VARCHAR) AS dim_val,
                    COUNT(DISTINCT visitor_hash) AS visitors,
                    COUNT(*) AS pageviews
             FROM events
             WHERE site_id = ?1
               AND timestamp >= ?2::TIMESTAMP
               AND timestamp < ?3::TIMESTAMP
             GROUP BY dim_val
             ORDER BY visitors DESC
             LIMIT ?4 OFFSET ?5"
        ),
    };

    let mut stmt = duck
        .conn
        .prepare(&sql)
        .map_err(|e| TableroError::DuckDb(e.to_string()))?;

    let items = stmt
        .query_map(
            duckdb::params![site_id, from_str, to_str, limit, offset],
            |row| {
                let raw_name: Option<String> = row.get(0)?;
                let visitors: u64 = row.get(1)?;
                let pageviews: u64 = row.get(2)?;

                Ok((raw_name, visitors, pageviews))
            },
        )
        .map_err(|e| TableroError::DuckDb(e.to_string()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| TableroError::DuckDb(e.to_string()))?;

    #[allow(clippy::cast_precision_loss)]
    let items: Vec<BreakdownItem> = items
        .into_iter()
        .map(|(raw_name, visitors, pageviews)| {
            let percentage = if total_visitors > 0 {
                visitors as f64 / total_visitors as f64 * 100.0
            } else {
                0.0
            };
            BreakdownItem {
                name: display_name(dimension, raw_name),
                visitors,
                pageviews,
                percentage,
            }
        })
        .collect();

    Ok(BreakdownResult {
        items,
        total: total_visitors,
    })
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

        pool.conn
            .execute_batch(
                "INSERT INTO events (site_id, event_type, visitor_hash, session_hash, timestamp, url_path, url_host, referrer_source, referrer_medium, country_code, browser, os, device_type, utm_source, utm_medium, utm_campaign) VALUES
                    (1, 0, 'v1', 's1', '2025-01-01 10:00:00', '/',        'example.com', 'google',  'organic', 'ES', 'Chrome',  'Windows', 0, 'newsletter', 'email', 'jan'),
                    (1, 0, 'v1', 's1', '2025-01-01 10:05:00', '/about',   'example.com', 'google',  'organic', 'ES', 'Chrome',  'Windows', 0, 'newsletter', 'email', 'jan'),
                    (1, 0, 'v2', 's2', '2025-01-01 11:00:00', '/',        'example.com', NULL,      NULL,      'US', 'Firefox', 'macOS',   1, NULL, NULL, NULL),
                    (1, 0, 'v3', 's3', '2025-01-01 14:00:00', '/pricing', 'example.com', 'twitter', 'social',  NULL, 'Safari',  'iOS',     2, 'twitter', 'social', 'promo');",
            )
            .unwrap();

        pool
    }

    #[test]
    fn breakdown_pages() {
        let db = setup_test_db();
        let result = get_breakdown(
            &db,
            1,
            ts("2025-01-01 00:00:00"),
            ts("2025-01-02 00:00:00"),
            Dimension::Pages,
            10,
            0,
        )
        .unwrap();

        assert_eq!(result.total, 3); // 3 distinct visitors
        assert!(!result.items.is_empty());
        // "/" has the most visitors (v1, v2) = 2
        assert_eq!(result.items[0].name, "/");
        assert_eq!(result.items[0].visitors, 2);
    }

    #[test]
    fn breakdown_referrers_with_null() {
        let db = setup_test_db();
        let result = get_breakdown(
            &db,
            1,
            ts("2025-01-01 00:00:00"),
            ts("2025-01-02 00:00:00"),
            Dimension::Referrers,
            10,
            0,
        )
        .unwrap();

        let names: Vec<&str> = result.items.iter().map(|i| i.name.as_str()).collect();
        assert!(names.contains(&"(directo)"));
        assert!(names.contains(&"google"));
    }

    #[test]
    fn breakdown_countries_with_spanish_name() {
        let db = setup_test_db();
        let result = get_breakdown(
            &db,
            1,
            ts("2025-01-01 00:00:00"),
            ts("2025-01-02 00:00:00"),
            Dimension::Countries,
            10,
            0,
        )
        .unwrap();

        let names: Vec<&str> = result.items.iter().map(|i| i.name.as_str()).collect();
        assert!(names.contains(&"Espana"));
        assert!(names.contains(&"US"));
        assert!(names.contains(&"Desconocido")); // NULL country
    }

    #[test]
    fn breakdown_device_types_spanish() {
        let db = setup_test_db();
        let result = get_breakdown(
            &db,
            1,
            ts("2025-01-01 00:00:00"),
            ts("2025-01-02 00:00:00"),
            Dimension::DeviceTypes,
            10,
            0,
        )
        .unwrap();

        let names: Vec<&str> = result.items.iter().map(|i| i.name.as_str()).collect();
        assert!(names.contains(&"Escritorio"));
        assert!(names.contains(&"Movil"));
        assert!(names.contains(&"Tablet"));
    }

    #[test]
    fn breakdown_browsers() {
        let db = setup_test_db();
        let result = get_breakdown(
            &db,
            1,
            ts("2025-01-01 00:00:00"),
            ts("2025-01-02 00:00:00"),
            Dimension::Browsers,
            10,
            0,
        )
        .unwrap();

        assert_eq!(result.items.len(), 3); // Chrome, Firefox, Safari
    }

    #[test]
    fn breakdown_os() {
        let db = setup_test_db();
        let result = get_breakdown(
            &db,
            1,
            ts("2025-01-01 00:00:00"),
            ts("2025-01-02 00:00:00"),
            Dimension::Os,
            10,
            0,
        )
        .unwrap();

        let names: Vec<&str> = result.items.iter().map(|i| i.name.as_str()).collect();
        assert!(names.contains(&"Windows"));
        assert!(names.contains(&"macOS"));
        assert!(names.contains(&"iOS"));
    }

    #[test]
    fn breakdown_utm_sources() {
        let db = setup_test_db();
        let result = get_breakdown(
            &db,
            1,
            ts("2025-01-01 00:00:00"),
            ts("2025-01-02 00:00:00"),
            Dimension::UtmSources,
            10,
            0,
        )
        .unwrap();

        let names: Vec<&str> = result.items.iter().map(|i| i.name.as_str()).collect();
        assert!(names.contains(&"newsletter"));
        assert!(names.contains(&"twitter"));
    }

    #[test]
    fn breakdown_pagination() {
        let db = setup_test_db();
        let page1 = get_breakdown(
            &db,
            1,
            ts("2025-01-01 00:00:00"),
            ts("2025-01-02 00:00:00"),
            Dimension::Pages,
            1,
            0,
        )
        .unwrap();

        let page2 = get_breakdown(
            &db,
            1,
            ts("2025-01-01 00:00:00"),
            ts("2025-01-02 00:00:00"),
            Dimension::Pages,
            1,
            1,
        )
        .unwrap();

        assert_eq!(page1.items.len(), 1);
        assert_eq!(page2.items.len(), 1);
        assert_ne!(page1.items[0].name, page2.items[0].name);
    }

    #[test]
    fn breakdown_percentage_sums_correctly() {
        let db = setup_test_db();
        let result = get_breakdown(
            &db,
            1,
            ts("2025-01-01 00:00:00"),
            ts("2025-01-02 00:00:00"),
            Dimension::Browsers,
            10,
            0,
        )
        .unwrap();

        // Each browser has 1 visitor out of 3 total => ~33.33% each
        for item in &result.items {
            assert!((item.percentage - 100.0 / 3.0).abs() < 0.1);
        }
    }

    #[test]
    fn breakdown_entry_pages() {
        let db = setup_test_db();
        let result = get_breakdown(
            &db,
            1,
            ts("2025-01-01 00:00:00"),
            ts("2025-01-02 00:00:00"),
            Dimension::EntryPages,
            10,
            0,
        )
        .unwrap();

        // All sessions start on "/" or "/pricing"
        let names: Vec<&str> = result.items.iter().map(|i| i.name.as_str()).collect();
        assert!(names.contains(&"/"));
        assert!(names.contains(&"/pricing"));
    }

    #[test]
    fn breakdown_exit_pages() {
        let db = setup_test_db();
        let result = get_breakdown(
            &db,
            1,
            ts("2025-01-01 00:00:00"),
            ts("2025-01-02 00:00:00"),
            Dimension::ExitPages,
            10,
            0,
        )
        .unwrap();

        // s1 exits on /about, s2 exits on /, s3 exits on /pricing
        let names: Vec<&str> = result.items.iter().map(|i| i.name.as_str()).collect();
        assert!(names.contains(&"/about"));
    }
}
