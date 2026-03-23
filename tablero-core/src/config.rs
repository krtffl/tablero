use std::path::Path;

use serde::Deserialize;

use crate::error::TableroError;

#[derive(Debug, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub server: ServerConfig,
    #[serde(default)]
    pub database: DatabaseConfig,
    #[serde(default)]
    pub privacy: PrivacyConfig,
    #[serde(default)]
    pub rate_limit: RateLimitConfig,
    pub geoip: Option<GeoIpConfig>,
    pub cloud: Option<CloudConfig>,
}

#[derive(Debug, Deserialize)]
pub struct ServerConfig {
    #[serde(default = "default_host")]
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    pub base_url: String,
}

#[derive(Debug, Deserialize)]
pub struct DatabaseConfig {
    #[serde(default = "default_sqlite_path")]
    pub sqlite_path: String,
    #[serde(default = "default_duckdb_path")]
    pub duckdb_path: String,
}

#[derive(Debug, Deserialize)]
pub struct PrivacyConfig {
    #[serde(default = "default_salt_rotation_hours")]
    pub salt_rotation_hours: u32,
    #[serde(default = "default_session_timeout_minutes")]
    pub session_timeout_minutes: u32,
    #[serde(default = "default_true")]
    pub strip_query_params: bool,
    #[serde(default = "default_true")]
    pub respect_dnt: bool,
}

#[derive(Debug, Deserialize)]
pub struct RateLimitConfig {
    #[serde(default = "default_per_site_events_per_second")]
    pub per_site_events_per_second: u32,
    #[serde(default = "default_global_events_per_second")]
    pub global_events_per_second: u32,
    #[serde(default = "default_burst_multiplier")]
    pub burst_multiplier: u32,
}

#[derive(Debug, Deserialize)]
pub struct GeoIpConfig {
    pub database_path: String,
}

#[derive(Debug, Deserialize)]
pub struct CloudConfig {
    pub api_key: String,
    pub endpoint: String,
}

// --- Default value functions ---

fn default_host() -> String {
    "0.0.0.0".to_owned()
}

fn default_port() -> u16 {
    8080
}

fn default_sqlite_path() -> String {
    "./data/tablero.sqlite".to_owned()
}

fn default_duckdb_path() -> String {
    "./data/tablero.duckdb".to_owned()
}

fn default_salt_rotation_hours() -> u32 {
    24
}

fn default_session_timeout_minutes() -> u32 {
    30
}

const fn default_true() -> bool {
    true
}

fn default_per_site_events_per_second() -> u32 {
    50
}

fn default_global_events_per_second() -> u32 {
    10_000
}

fn default_burst_multiplier() -> u32 {
    2
}

// --- Default trait impls ---

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            host: default_host(),
            port: default_port(),
            base_url: String::new(),
        }
    }
}

impl Default for DatabaseConfig {
    fn default() -> Self {
        Self {
            sqlite_path: default_sqlite_path(),
            duckdb_path: default_duckdb_path(),
        }
    }
}

impl Default for PrivacyConfig {
    fn default() -> Self {
        Self {
            salt_rotation_hours: default_salt_rotation_hours(),
            session_timeout_minutes: default_session_timeout_minutes(),
            strip_query_params: true,
            respect_dnt: true,
        }
    }
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        Self {
            per_site_events_per_second: default_per_site_events_per_second(),
            global_events_per_second: default_global_events_per_second(),
            burst_multiplier: default_burst_multiplier(),
        }
    }
}

/// Load configuration from a TOML file at the given path.
///
/// # Errors
///
/// Returns `TableroError::Config` if the file cannot be read or parsed.
pub fn load_config(path: &Path) -> crate::error::Result<Config> {
    let content = std::fs::read_to_string(path)
        .map_err(|e| TableroError::Config(format!("failed to read config file: {e}")))?;

    toml::from_str(&content)
        .map_err(|e| TableroError::Config(format!("failed to parse config: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_minimal_config() {
        let toml_str = r#"
[server]
base_url = "https://analytics.example.com"
"#;

        let config: Config = toml::from_str(toml_str).expect("should parse minimal config");
        assert_eq!(config.server.host, "0.0.0.0");
        assert_eq!(config.server.port, 8080);
        assert_eq!(config.server.base_url, "https://analytics.example.com");
        assert_eq!(config.database.sqlite_path, "./data/tablero.sqlite");
        assert_eq!(config.database.duckdb_path, "./data/tablero.duckdb");
        assert_eq!(config.privacy.salt_rotation_hours, 24);
        assert_eq!(config.privacy.session_timeout_minutes, 30);
        assert!(config.privacy.strip_query_params);
        assert!(config.privacy.respect_dnt);
        assert_eq!(config.rate_limit.per_site_events_per_second, 50);
        assert_eq!(config.rate_limit.global_events_per_second, 10_000);
        assert_eq!(config.rate_limit.burst_multiplier, 2);
        assert!(config.geoip.is_none());
        assert!(config.cloud.is_none());
    }

    #[test]
    fn parse_full_config() {
        let toml_str = r#"
[server]
host = "127.0.0.1"
port = 3000
base_url = "https://analytics.example.com"

[database]
sqlite_path = "/var/lib/tablero/meta.sqlite"
duckdb_path = "/var/lib/tablero/events.duckdb"

[privacy]
salt_rotation_hours = 12
session_timeout_minutes = 15
strip_query_params = false
respect_dnt = false

[rate_limit]
per_site_events_per_second = 100
global_events_per_second = 50000
burst_multiplier = 3

[geoip]
database_path = "/var/lib/tablero/GeoLite2-Country.mmdb"
"#;

        let config: Config = toml::from_str(toml_str).expect("should parse full config");
        assert_eq!(config.server.host, "127.0.0.1");
        assert_eq!(config.server.port, 3000);
        assert_eq!(config.database.sqlite_path, "/var/lib/tablero/meta.sqlite");
        assert_eq!(config.privacy.salt_rotation_hours, 12);
        assert!(!config.privacy.strip_query_params);
        assert_eq!(config.rate_limit.per_site_events_per_second, 100);
        assert!(config.geoip.is_some());
    }

    #[test]
    fn load_config_missing_file() {
        let result = load_config(Path::new("/nonexistent/path/config.toml"));
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(matches!(err, TableroError::Config(_)));
    }
}
