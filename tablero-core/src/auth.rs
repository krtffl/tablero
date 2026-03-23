use argon2::password_hash::SaltString;
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};

use crate::account::Account;
use crate::db::sqlite::SqlitePool;
use crate::error::TableroError;

/// Adapter that wraps `rand` 0.9 to satisfy `password-hash`'s
/// `rand_core` 0.6 trait bounds (different major version in the dep graph).
struct CryptoRng06;

impl argon2::password_hash::rand_core::RngCore for CryptoRng06 {
    fn next_u32(&mut self) -> u32 {
        rand::random()
    }

    fn next_u64(&mut self) -> u64 {
        rand::random()
    }

    fn fill_bytes(&mut self, dest: &mut [u8]) {
        rand::fill(dest);
    }

    fn try_fill_bytes(
        &mut self,
        dest: &mut [u8],
    ) -> Result<(), argon2::password_hash::rand_core::Error> {
        rand::fill(dest);
        Ok(())
    }
}

impl argon2::password_hash::rand_core::CryptoRng for CryptoRng06 {}

/// Hash a password using Argon2id with a random salt.
///
/// # Errors
///
/// Returns [`TableroError::Internal`] if hashing fails.
pub fn hash_password(password: &str) -> Result<String, TableroError> {
    let salt = SaltString::generate(&mut CryptoRng06);
    let argon2 = Argon2::default();
    let hash = argon2
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| TableroError::Internal(format!("password hash error: {e}")))?;
    Ok(hash.to_string())
}

/// Verify a password against a stored Argon2id hash.
///
/// # Errors
///
/// Returns [`TableroError::Internal`] if the stored hash is malformed.
pub fn verify_password(password: &str, hash: &str) -> Result<bool, TableroError> {
    let parsed = PasswordHash::new(hash)
        .map_err(|e| TableroError::Internal(format!("invalid password hash: {e}")))?;
    Ok(Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok())
}

/// Generate a cryptographically random 128-character hex session token.
#[must_use]
pub fn generate_session_token() -> String {
    let mut bytes = [0u8; 64];
    rand::fill(&mut bytes);
    hex::encode(bytes)
}

/// Register a new account. Returns the created [`Account`].
///
/// # Errors
///
/// Returns [`TableroError::Sqlite`] on constraint violations (e.g. duplicate
/// email) or [`TableroError::Internal`] if password hashing fails.
pub fn register(
    sqlite: &SqlitePool,
    email: &str,
    password: &str,
) -> Result<Account, TableroError> {
    let password_hash = hash_password(password)?;
    let id = sqlite.create_account(email, &password_hash)?;

    let account = sqlite
        .get_account_by_email(email)?
        .ok_or_else(|| TableroError::Internal(format!("account {id} not found after creation")))?;

    Ok(account)
}

/// Authenticate with email and password. Returns the [`Account`] and a
/// session token on success.
///
/// # Errors
///
/// Returns [`TableroError::InvalidCredentials`] if the email does not exist
/// or the password is wrong.
pub fn login(
    sqlite: &SqlitePool,
    email: &str,
    password: &str,
) -> Result<(Account, String), TableroError> {
    let account = sqlite
        .get_account_by_email(email)?
        .ok_or(TableroError::InvalidCredentials)?;

    if !verify_password(password, &account.password_hash)? {
        return Err(TableroError::InvalidCredentials);
    }

    let token = generate_session_token();

    // Session expires in 14 days
    sqlite.conn.execute(
        "INSERT INTO sessions (account_id, token, expires_at)
         VALUES (?1, ?2, strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '+14 days'))",
        rusqlite::params![account.id, token],
    )?;

    Ok((account, token))
}

/// Validate a session token and return the associated [`Account`].
///
/// # Errors
///
/// Returns [`TableroError::SessionExpired`] if the token is invalid or expired.
pub fn validate_session(sqlite: &SqlitePool, token: &str) -> Result<Account, TableroError> {
    let account_id: i64 = sqlite
        .conn
        .query_row(
            "SELECT account_id FROM sessions
             WHERE token = ?1
               AND expires_at > strftime('%Y-%m-%dT%H:%M:%SZ', 'now')",
            rusqlite::params![token],
            |row| row.get(0),
        )
        .map_err(|_| TableroError::SessionExpired)?;

    let account = sqlite
        .conn
        .query_row(
            "SELECT id, email, password_hash, created_at FROM accounts WHERE id = ?1",
            rusqlite::params![account_id],
            |row| {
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
            },
        )
        .map_err(|_| TableroError::SessionExpired)?;

    Ok(account)
}

/// Invalidate a session token (log out).
///
/// # Errors
///
/// Returns [`TableroError::Sqlite`] on database errors.
pub fn logout(sqlite: &SqlitePool, token: &str) -> Result<(), TableroError> {
    sqlite.conn.execute(
        "DELETE FROM sessions WHERE token = ?1",
        rusqlite::params![token],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup_test_db() -> SqlitePool {
        SqlitePool::open_in_memory().unwrap()
    }

    #[test]
    fn hash_and_verify_password() {
        let hash = hash_password("my-secret-password").unwrap();
        assert!(hash.starts_with("$argon2"));
        assert!(verify_password("my-secret-password", &hash).unwrap());
        assert!(!verify_password("wrong-password", &hash).unwrap());
    }

    #[test]
    fn generate_session_token_length() {
        let token = generate_session_token();
        // 64 bytes hex-encoded = 128 chars
        assert_eq!(token.len(), 128);
    }

    #[test]
    fn generate_session_token_uniqueness() {
        let t1 = generate_session_token();
        let t2 = generate_session_token();
        assert_ne!(t1, t2);
    }

    #[test]
    fn register_creates_account() {
        let db = setup_test_db();
        let account = register(&db, "test@example.com", "password123").unwrap();
        assert_eq!(account.email, "test@example.com");
        assert!(account.password_hash.starts_with("$argon2"));
    }

    #[test]
    fn register_duplicate_email_fails() {
        let db = setup_test_db();
        register(&db, "test@example.com", "password123").unwrap();
        let result = register(&db, "test@example.com", "other-password");
        assert!(result.is_err());
    }

    #[test]
    fn login_success() {
        let db = setup_test_db();
        register(&db, "user@example.com", "correct-password").unwrap();

        let (account, token) = login(&db, "user@example.com", "correct-password").unwrap();
        assert_eq!(account.email, "user@example.com");
        assert_eq!(token.len(), 128);
    }

    #[test]
    fn login_wrong_password() {
        let db = setup_test_db();
        register(&db, "user@example.com", "correct-password").unwrap();

        let result = login(&db, "user@example.com", "wrong-password");
        assert!(matches!(result, Err(TableroError::InvalidCredentials)));
    }

    #[test]
    fn login_nonexistent_email() {
        let db = setup_test_db();
        let result = login(&db, "nobody@example.com", "password");
        assert!(matches!(result, Err(TableroError::InvalidCredentials)));
    }

    #[test]
    fn validate_session_success() {
        let db = setup_test_db();
        register(&db, "user@example.com", "password").unwrap();
        let (_, token) = login(&db, "user@example.com", "password").unwrap();

        let account = validate_session(&db, &token).unwrap();
        assert_eq!(account.email, "user@example.com");
    }

    #[test]
    fn validate_session_invalid_token() {
        let db = setup_test_db();
        let result = validate_session(&db, "nonexistent-token");
        assert!(matches!(result, Err(TableroError::SessionExpired)));
    }

    #[test]
    fn logout_invalidates_session() {
        let db = setup_test_db();
        register(&db, "user@example.com", "password").unwrap();
        let (_, token) = login(&db, "user@example.com", "password").unwrap();

        logout(&db, &token).unwrap();

        let result = validate_session(&db, &token);
        assert!(matches!(result, Err(TableroError::SessionExpired)));
    }

    #[test]
    fn logout_nonexistent_token_is_ok() {
        let db = setup_test_db();
        // Should not error, just a no-op
        logout(&db, "nonexistent-token").unwrap();
    }

    #[test]
    fn full_auth_flow() {
        let db = setup_test_db();

        // Register
        let account = register(&db, "didac@example.com", "super-secure").unwrap();
        assert_eq!(account.email, "didac@example.com");

        // Login
        let (logged_in, token) = login(&db, "didac@example.com", "super-secure").unwrap();
        assert_eq!(logged_in.id, account.id);

        // Validate session
        let validated = validate_session(&db, &token).unwrap();
        assert_eq!(validated.id, account.id);

        // Logout
        logout(&db, &token).unwrap();

        // Session no longer valid
        assert!(validate_session(&db, &token).is_err());
    }
}
