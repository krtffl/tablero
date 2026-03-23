use sha2::{Digest, Sha256};

/// Compute a privacy-preserving visitor hash.
///
/// This is the core of GDPR compliance: we never store the raw IP or
/// user-agent.  Instead we combine them with a daily-rotating salt and
/// hash the result.  When the salt rotates, all previous visitor
/// identities become unlinkable.
#[must_use]
pub fn compute_visitor_hash(ip: &str, user_agent: &str, daily_salt: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(daily_salt.as_bytes());
    hasher.update(ip.as_bytes());
    hasher.update(user_agent.as_bytes());
    hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_hashing() {
        let h1 = compute_visitor_hash("192.168.1.1", "Mozilla/5.0", "salt-2026-03-23");
        let h2 = compute_visitor_hash("192.168.1.1", "Mozilla/5.0", "salt-2026-03-23");
        assert_eq!(h1, h2);
    }

    #[test]
    fn different_salt_different_hash() {
        let h1 = compute_visitor_hash("192.168.1.1", "Mozilla/5.0", "salt-day-1");
        let h2 = compute_visitor_hash("192.168.1.1", "Mozilla/5.0", "salt-day-2");
        assert_ne!(h1, h2);
    }

    #[test]
    fn different_ip_different_hash() {
        let h1 = compute_visitor_hash("192.168.1.1", "Mozilla/5.0", "salt");
        let h2 = compute_visitor_hash("10.0.0.1", "Mozilla/5.0", "salt");
        assert_ne!(h1, h2);
    }

    #[test]
    fn different_ua_different_hash() {
        let h1 = compute_visitor_hash("192.168.1.1", "Mozilla/5.0", "salt");
        let h2 = compute_visitor_hash("192.168.1.1", "Chrome/120", "salt");
        assert_ne!(h1, h2);
    }

    #[test]
    fn hash_is_hex_sha256() {
        let h = compute_visitor_hash("1.2.3.4", "ua", "s");
        assert_eq!(h.len(), 64); // SHA-256 = 32 bytes = 64 hex chars
        assert!(h.chars().all(|c| c.is_ascii_hexdigit()));
    }
}
