use std::path::Path;

use rand::Rng;
use rusqlite::Connection;
use tracing::info;

use crate::account::{Account, DailySalt, GoalDefinition, GoalType, Site};
use crate::error::TableroError;

/// Wrapper around a `SQLite` connection for metadata storage
/// (accounts, sites, salts, sessions, goal definitions).
pub struct SqlitePool {
    pub(crate) conn: Connection,
}

impl SqlitePool {
    /// Get a reference to the underlying `SQLite` connection.
    ///
    /// Useful for modules that need direct access to the connection
    /// (e.g., the compliance module).
    #[must_use]
    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    /// Open (or create) a `SQLite` database at the given path and run
    /// schema migrations.
    ///
    /// # Errors
    ///
    /// Returns [`TableroError::Sqlite`] if the connection or migration fails.
    pub fn open(path: &Path) -> Result<Self, TableroError> {
        let conn = Connection::open(path)?;
        let pool = Self { conn };
        pool.init()?;
        info!(path = %path.display(), "SQLite initialized");
        Ok(pool)
    }

    /// Open an in-memory `SQLite` database (useful for testing).
    ///
    /// # Errors
    ///
    /// Returns [`TableroError::Sqlite`] on failure.
    pub fn open_in_memory() -> Result<Self, TableroError> {
        let conn = Connection::open_in_memory()?;
        let pool = Self { conn };
        pool.init()?;
        Ok(pool)
    }

    /// Run schema migrations.
    ///
    /// Migrations are embedded at compile time from `migrations/sqlite/`.
    /// Each migration is applied once and tracked in the `_migrations` table.
    fn init(&self) -> Result<(), TableroError> {
        // Embedded migrations (compile-time)
        const MIGRATION_001: &str = include_str!("../../../migrations/sqlite/001_initial.sql");

        let migrations: &[(&str, &str)] = &[("001_initial", MIGRATION_001)];

        // Ensure migration tracking table exists
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS _migrations (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL UNIQUE,
                applied_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
            );",
        )?;

        for (name, sql) in migrations {
            let already_applied: bool = self
                .conn
                .query_row(
                    "SELECT COUNT(*) FROM _migrations WHERE name = ?1",
                    rusqlite::params![name],
                    |row| row.get::<_, i64>(0),
                )
                .unwrap_or(0)
                > 0;

            if !already_applied {
                self.conn.execute_batch(sql)?;
                self.conn.execute(
                    "INSERT INTO _migrations (name) VALUES (?1)",
                    rusqlite::params![name],
                )?;
                tracing::info!(migration = name, "applied SQLite migration");
            }
        }

        Ok(())
    }

    // --- Account CRUD ---

    /// Create a new account and return its ID.
    ///
    /// # Errors
    ///
    /// Returns [`TableroError::Sqlite`] on constraint violation or DB error.
    pub fn create_account(&self, email: &str, password_hash: &str) -> Result<i64, TableroError> {
        self.conn.execute(
            "INSERT INTO accounts (email, password_hash) VALUES (?1, ?2)",
            rusqlite::params![email, password_hash],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Find an account by email.
    ///
    /// # Errors
    ///
    /// Returns [`TableroError::Sqlite`] on DB error.
    pub fn get_account_by_email(&self, email: &str) -> Result<Option<Account>, TableroError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, email, password_hash, created_at FROM accounts WHERE email = ?1",
        )?;

        let result = stmt.query_row(rusqlite::params![email], |row| {
            Ok(Account {
                id: row.get(0)?,
                email: row.get(1)?,
                password_hash: row.get(2)?,
                created_at: row.get::<_, String>(3)?.parse().map_err(|e| {
                    rusqlite::Error::FromSqlConversionFailure(
                        3,
                        rusqlite::types::Type::Text,
                        Box::new(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            format!("{e}"),
                        )),
                    )
                })?,
            })
        });

        match result {
            Ok(account) => Ok(Some(account)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    // --- Site CRUD ---

    /// Find a site by ID.
    ///
    /// # Errors
    ///
    /// Returns [`TableroError::Sqlite`] on DB error.
    pub fn get_site_by_id(&self, site_id: i64) -> Result<Option<Site>, TableroError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, account_id, domain, timezone, public, created_at
             FROM sites WHERE id = ?1",
        )?;

        let result = stmt.query_row(rusqlite::params![site_id], |row| {
            Ok(Site {
                id: row.get(0)?,
                account_id: row.get(1)?,
                domain: row.get(2)?,
                timezone: row.get(3)?,
                public: row.get::<_, i32>(4)? != 0,
                created_at: row.get::<_, String>(5)?.parse().map_err(|e| {
                    rusqlite::Error::FromSqlConversionFailure(
                        5,
                        rusqlite::types::Type::Text,
                        Box::new(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            format!("{e}"),
                        )),
                    )
                })?,
            })
        });

        match result {
            Ok(site) => Ok(Some(site)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Create a new site for an account and return its ID.
    ///
    /// # Errors
    ///
    /// Returns [`TableroError::Sqlite`] on constraint violation or DB error.
    pub fn create_site(
        &self,
        account_id: i64,
        domain: &str,
        timezone: &str,
    ) -> Result<i64, TableroError> {
        self.conn.execute(
            "INSERT INTO sites (account_id, domain, timezone) VALUES (?1, ?2, ?3)",
            rusqlite::params![account_id, domain, timezone],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// List all sites belonging to an account.
    ///
    /// # Errors
    ///
    /// Returns [`TableroError::Sqlite`] on DB error.
    pub fn list_sites_for_account(&self, account_id: i64) -> Result<Vec<Site>, TableroError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, account_id, domain, timezone, public, created_at
             FROM sites WHERE account_id = ?1",
        )?;

        let sites = stmt
            .query_map(rusqlite::params![account_id], |row| {
                Ok(Site {
                    id: row.get(0)?,
                    account_id: row.get(1)?,
                    domain: row.get(2)?,
                    timezone: row.get(3)?,
                    public: row.get::<_, i32>(4)? != 0,
                    created_at: row.get::<_, String>(5)?.parse().map_err(|e| {
                        rusqlite::Error::FromSqlConversionFailure(
                            5,
                            rusqlite::types::Type::Text,
                            Box::new(std::io::Error::new(
                                std::io::ErrorKind::InvalidData,
                                format!("{e}"),
                            )),
                        )
                    })?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        Ok(sites)
    }

    /// Get all registered domains with their site IDs.
    ///
    /// # Errors
    ///
    /// Returns [`TableroError::Sqlite`] on DB error.
    pub fn get_all_domains(&self) -> Result<std::collections::HashMap<String, i64>, TableroError> {
        let mut stmt = self.conn.prepare("SELECT domain, id FROM sites")?;

        let mut domains = std::collections::HashMap::new();
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })?;

        for row in rows {
            let (domain, id) = row?;
            domains.insert(domain, id);
        }

        Ok(domains)
    }

    // --- Daily salt CRUD ---

    /// Store a new daily salt.
    ///
    /// # Errors
    ///
    /// Returns [`TableroError::Sqlite`] on DB error.
    pub fn create_salt(&self, salt: &str, expires_at: &str) -> Result<i64, TableroError> {
        self.conn.execute(
            "INSERT INTO daily_salts (salt, expires_at) VALUES (?1, ?2)",
            rusqlite::params![salt, expires_at],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Get the current (most recent non-expired) salt.
    ///
    /// # Errors
    ///
    /// Returns [`TableroError::Sqlite`] on DB error.
    pub fn get_current_salt(&self) -> Result<Option<DailySalt>, TableroError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, salt, created_at, expires_at FROM daily_salts
             WHERE expires_at > strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
             ORDER BY created_at DESC LIMIT 1",
        )?;

        let result = stmt.query_row([], |row| {
            Ok(DailySalt {
                id: row.get(0)?,
                salt: row.get(1)?,
                created_at: row.get::<_, String>(2)?.parse().map_err(|e| {
                    rusqlite::Error::FromSqlConversionFailure(
                        2,
                        rusqlite::types::Type::Text,
                        Box::new(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            format!("{e}"),
                        )),
                    )
                })?,
                expires_at: row.get::<_, String>(3)?.parse().map_err(|e| {
                    rusqlite::Error::FromSqlConversionFailure(
                        3,
                        rusqlite::types::Type::Text,
                        Box::new(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            format!("{e}"),
                        )),
                    )
                })?,
            })
        });

        match result {
            Ok(salt) => Ok(Some(salt)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Get the current salt, or create one if none exists or the current
    /// one has expired.  Returns the salt string.
    ///
    /// # Errors
    ///
    /// Returns [`TableroError::Sqlite`] on DB error.
    pub fn get_or_create_today_salt(
        &self,
        salt_rotation_hours: u32,
    ) -> Result<String, TableroError> {
        if let Some(existing) = self.get_current_salt()? {
            return Ok(existing.salt);
        }

        // Generate a new random 32-byte hex salt
        let salt_bytes: [u8; 32] = rand::rng().random();
        let salt_hex = hex::encode(salt_bytes);

        let expires_at =
            chrono::Utc::now() + chrono::Duration::hours(i64::from(salt_rotation_hours));
        let expires_str = expires_at.format("%Y-%m-%dT%H:%M:%SZ").to_string();

        self.create_salt(&salt_hex, &expires_str)?;
        tracing::info!("daily_salt_created");
        Ok(salt_hex)
    }

    // --- Goal definitions ---

    /// Create a goal definition for a site.
    ///
    /// # Errors
    ///
    /// Returns [`TableroError::Sqlite`] on constraint violation or DB error.
    pub fn create_goal(
        &self,
        site_id: i64,
        name: &str,
        goal_type: GoalType,
    ) -> Result<i64, TableroError> {
        let gt = match goal_type {
            GoalType::Event => "event",
            GoalType::PagePath => "page_path",
        };
        self.conn.execute(
            "INSERT INTO goal_definitions (site_id, name, goal_type) VALUES (?1, ?2, ?3)",
            rusqlite::params![site_id, name, gt],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// List goal definitions for a site.
    ///
    /// # Errors
    ///
    /// Returns [`TableroError::Sqlite`] on DB error.
    pub fn list_goals_for_site(&self, site_id: i64) -> Result<Vec<GoalDefinition>, TableroError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, site_id, name, goal_type, created_at FROM goal_definitions WHERE site_id = ?1",
        )?;

        let goals = stmt
            .query_map(rusqlite::params![site_id], |row| {
                let gt: String = row.get(3)?;
                let goal_type = match gt.as_str() {
                    "page_path" => GoalType::PagePath,
                    _ => GoalType::Event,
                };
                Ok(GoalDefinition {
                    id: row.get(0)?,
                    site_id: row.get(1)?,
                    name: row.get(2)?,
                    goal_type,
                    created_at: row.get::<_, String>(4)?.parse().map_err(|e| {
                        rusqlite::Error::FromSqlConversionFailure(
                            4,
                            rusqlite::types::Type::Text,
                            Box::new(std::io::Error::new(
                                std::io::ErrorKind::InvalidData,
                                format!("{e}"),
                            )),
                        )
                    })?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        Ok(goals)
    }
}
