use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Wire format from the tracking snippet. Field names are kept short
/// to minimise payload size over the wire.
#[derive(Debug, Deserialize)]
pub struct RawEvent {
    /// Event type: `"pageview"` or `"goal"`.
    #[serde(rename = "t")]
    pub event_type: String,

    /// Full page URL.
    #[serde(rename = "u")]
    pub url: String,

    /// Referrer URL (may be empty or absent).
    #[serde(rename = "r")]
    pub referrer: Option<String>,

    /// Viewport width in pixels.
    #[serde(rename = "w")]
    pub screen_width: Option<u16>,

    /// Goal name for custom goal events.
    #[serde(rename = "g")]
    pub goal_name: Option<String>,

    /// Arbitrary custom properties as JSON.
    #[serde(rename = "p")]
    pub props: Option<serde_json::Value>,
}

/// Canonical event type stored in the analytics database.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i8)]
pub enum EventType {
    Pageview = 0,
    Goal = 1,
}

impl EventType {
    /// Parse from the wire string representation.
    ///
    /// # Errors
    ///
    /// Returns `None` if the string is not a recognised event type.
    #[must_use]
    pub fn from_str_value(s: &str) -> Option<Self> {
        match s {
            "pageview" => Some(Self::Pageview),
            "goal" => Some(Self::Goal),
            _ => None,
        }
    }
}

/// Device type derived from screen width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i8)]
pub enum DeviceType {
    Desktop = 0,
    Mobile = 1,
    Tablet = 2,
    Unknown = 3,
}

impl DeviceType {
    /// Classify a device from viewport width in pixels.
    #[must_use]
    pub const fn from_screen_width(width: Option<u16>) -> Self {
        match width {
            Some(w) if w < 768 => Self::Mobile,
            Some(w) if w <= 1024 => Self::Tablet,
            Some(_) => Self::Desktop,
            None => Self::Unknown,
        }
    }
}

/// Fully enriched event ready for storage in `DuckDB`.
#[derive(Debug, Serialize)]
pub struct ProcessedEvent {
    pub site_id: i64,
    pub event_type: i8,
    pub visitor_hash: String,
    pub session_hash: String,
    pub timestamp: DateTime<Utc>,
    pub url_path: String,
    pub url_host: String,
    pub referrer_source: Option<String>,
    pub referrer_medium: Option<String>,
    pub utm_source: Option<String>,
    pub utm_medium: Option<String>,
    pub utm_campaign: Option<String>,
    pub utm_term: Option<String>,
    pub utm_content: Option<String>,
    pub country_code: Option<String>,
    pub browser: Option<String>,
    pub browser_version: Option<String>,
    pub os: Option<String>,
    pub os_version: Option<String>,
    pub device_type: i8,
    pub screen_width: Option<i16>,
    pub goal_name: Option<String>,
    pub props: Option<serde_json::Value>,
}
