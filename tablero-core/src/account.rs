use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// A registered account (maps to the `accounts` `SQLite` table).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Account {
    pub id: i64,
    pub email: String,
    pub password_hash: String,
    pub created_at: DateTime<Utc>,
}

/// A tracked website (maps to the `sites` `SQLite` table).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Site {
    pub id: i64,
    pub account_id: i64,
    pub domain: String,
    pub timezone: String,
    pub public: bool,
    pub created_at: DateTime<Utc>,
}

/// Daily rotating salt used for privacy-preserving visitor hashing.
/// A new salt is generated every `salt_rotation_hours` (default 24h).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DailySalt {
    pub id: i64,
    pub salt: String,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

/// A named goal that can be tracked as a custom event.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoalDefinition {
    pub id: i64,
    pub site_id: i64,
    pub name: String,
    pub goal_type: GoalType,
    pub created_at: DateTime<Utc>,
}

/// The kind of goal trigger.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GoalType {
    /// Triggered by a custom event name.
    Event,
    /// Triggered when a visitor reaches a specific page path.
    PagePath,
}
