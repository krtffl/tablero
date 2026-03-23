use thiserror::Error;

pub type Result<T> = std::result::Result<T, TableroError>;

#[derive(Debug, Error)]
pub enum TableroError {
    #[error("invalid event: {reason}")]
    InvalidEvent { reason: String },

    #[error("site not found: {domain}")]
    SiteNotFound { domain: String },

    #[error("rate limited")]
    RateLimited,

    #[error("invalid credentials")]
    InvalidCredentials,

    #[error("session expired")]
    SessionExpired,

    #[error("unauthorized for site {site_id}")]
    Unauthorized { site_id: i64 },

    #[error("duckdb error: {0}")]
    DuckDb(String),

    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("config error: {0}")]
    Config(String),

    #[error("internal error: {0}")]
    Internal(String),
}
