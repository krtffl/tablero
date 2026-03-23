use std::collections::HashMap;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

/// Per-visitor session state.
struct SessionEntry {
    last_seen: Instant,
    session_hash: String,
}

/// Tracks visitor sessions in memory by mapping visitor hashes to their
/// last-seen timestamp and current session hash.  A new session is created
/// when a visitor is first seen or when the gap since their last event
/// exceeds the configured timeout (default 30 minutes).
pub struct SessionTracker {
    sessions: HashMap<String, SessionEntry>,
    timeout: Duration,
    counter: u64,
}

impl SessionTracker {
    /// Create a new session tracker with the given inactivity timeout.
    #[must_use]
    pub fn new(timeout: Duration) -> Self {
        Self {
            sessions: HashMap::new(),
            timeout,
            counter: 0,
        }
    }

    /// Track a visitor and return their session hash.
    ///
    /// If the visitor was last seen within the timeout window, the
    /// existing session continues (same hash is returned).  Otherwise a
    /// new session is started with a fresh hash.
    pub fn track(&mut self, visitor_hash: &str) -> String {
        let now = Instant::now();

        let existing_hash = self.sessions.get(visitor_hash).and_then(|entry| {
            if now.duration_since(entry.last_seen) < self.timeout {
                Some(entry.session_hash.clone())
            } else {
                None
            }
        });

        let hash = existing_hash.unwrap_or_else(|| {
            // New session: use monotonic counter for uniqueness
            self.counter += 1;
            let input = format!("{visitor_hash}:session:{}", self.counter);
            compute_session_hash(&input)
        });

        self.sessions.insert(
            visitor_hash.to_owned(),
            SessionEntry {
                last_seen: now,
                session_hash: hash.clone(),
            },
        );

        hash
    }

    /// Remove expired entries to free memory.
    pub fn cleanup_expired(&mut self) {
        let now = Instant::now();
        self.sessions
            .retain(|_, entry| now.duration_since(entry.last_seen) < self.timeout);
    }

    /// Number of currently tracked sessions (for diagnostics).
    #[must_use]
    pub fn active_count(&self) -> usize {
        self.sessions.len()
    }
}

fn compute_session_hash(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_visitor_within_timeout_gets_same_session() {
        let mut tracker = SessionTracker::new(Duration::from_secs(1800));
        let s1 = tracker.track("visitor-abc");
        let s2 = tracker.track("visitor-abc");
        assert_eq!(s1, s2);
    }

    #[test]
    fn different_visitors_get_different_sessions() {
        let mut tracker = SessionTracker::new(Duration::from_secs(1800));
        let s1 = tracker.track("visitor-abc");
        let s2 = tracker.track("visitor-xyz");
        assert_ne!(s1, s2);
    }

    #[test]
    fn new_session_after_timeout() {
        let mut tracker = SessionTracker::new(Duration::from_millis(1));
        let s1 = tracker.track("visitor-abc");

        // Wait for the timeout to expire
        std::thread::sleep(Duration::from_millis(5));

        let s2 = tracker.track("visitor-abc");
        assert_ne!(s1, s2);
    }

    #[test]
    fn cleanup_removes_expired_entries() {
        let mut tracker = SessionTracker::new(Duration::from_millis(1));
        tracker.track("visitor-abc");
        tracker.track("visitor-xyz");
        assert_eq!(tracker.active_count(), 2);

        std::thread::sleep(Duration::from_millis(5));
        tracker.cleanup_expired();
        assert_eq!(tracker.active_count(), 0);
    }

    #[test]
    fn cleanup_keeps_active_entries() {
        let mut tracker = SessionTracker::new(Duration::from_secs(60));
        tracker.track("visitor-abc");
        tracker.cleanup_expired();
        assert_eq!(tracker.active_count(), 1);
    }
}
