use dashmap::DashMap;

#[derive(Debug, Clone)]
pub struct ProgressInfo {
    pub session_id: String,
}

#[derive(Default)]
pub struct ProgressTracker {
    active: DashMap<String, ProgressInfo>,
}

impl ProgressTracker {
    pub fn new() -> Self {
        Self {
            active: DashMap::new(),
        }
    }

    pub fn register(&self, progress_token: String, session_id: String) {
        self.active.insert(progress_token, ProgressInfo { session_id });
    }

    pub fn unregister(&self, progress_token: &str) {
        self.active.remove(progress_token);
    }

    pub fn session_for(&self, progress_token: &str) -> Option<String> {
        self.active
            .get(progress_token)
            .map(|entry| entry.session_id.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ===================
    // Constructor Tests
    // ===================

    #[test]
    fn test_new_creates_empty_tracker() {
        let tracker = ProgressTracker::new();
        assert!(tracker.session_for("any-token").is_none());
    }

    #[test]
    fn test_default_creates_empty_tracker() {
        let tracker = ProgressTracker::default();
        assert!(tracker.session_for("any-token").is_none());
    }

    // ===================
    // Register Tests
    // ===================

    #[test]
    fn test_register_single_token() {
        let tracker = ProgressTracker::new();
        tracker.register("token1".to_string(), "session1".to_string());

        assert_eq!(tracker.session_for("token1"), Some("session1".to_string()));
    }

    #[test]
    fn test_register_multiple_tokens() {
        let tracker = ProgressTracker::new();

        tracker.register("token1".to_string(), "session1".to_string());
        tracker.register("token2".to_string(), "session2".to_string());
        tracker.register("token3".to_string(), "session3".to_string());

        assert_eq!(tracker.session_for("token1"), Some("session1".to_string()));
        assert_eq!(tracker.session_for("token2"), Some("session2".to_string()));
        assert_eq!(tracker.session_for("token3"), Some("session3".to_string()));
    }

    #[test]
    fn test_register_same_session_multiple_tokens() {
        let tracker = ProgressTracker::new();

        tracker.register("token-a".to_string(), "shared-session".to_string());
        tracker.register("token-b".to_string(), "shared-session".to_string());

        assert_eq!(tracker.session_for("token-a"), Some("shared-session".to_string()));
        assert_eq!(tracker.session_for("token-b"), Some("shared-session".to_string()));
    }

    #[test]
    fn test_register_overwrites_existing_token() {
        let tracker = ProgressTracker::new();

        tracker.register("token".to_string(), "session1".to_string());
        assert_eq!(tracker.session_for("token"), Some("session1".to_string()));

        tracker.register("token".to_string(), "session2".to_string());
        assert_eq!(tracker.session_for("token"), Some("session2".to_string()));
    }

    // ===================
    // Unregister Tests
    // ===================

    #[test]
    fn test_unregister_existing_token() {
        let tracker = ProgressTracker::new();
        tracker.register("token".to_string(), "session".to_string());

        tracker.unregister("token");

        assert!(tracker.session_for("token").is_none());
    }

    #[test]
    fn test_unregister_nonexistent_token() {
        let tracker = ProgressTracker::new();

        // Should not panic
        tracker.unregister("nonexistent");
    }

    #[test]
    fn test_unregister_only_removes_target() {
        let tracker = ProgressTracker::new();

        tracker.register("token1".to_string(), "session1".to_string());
        tracker.register("token2".to_string(), "session2".to_string());

        tracker.unregister("token1");

        assert!(tracker.session_for("token1").is_none());
        assert_eq!(tracker.session_for("token2"), Some("session2".to_string()));
    }

    #[test]
    fn test_unregister_multiple_times() {
        let tracker = ProgressTracker::new();
        tracker.register("token".to_string(), "session".to_string());

        tracker.unregister("token");
        tracker.unregister("token"); // Second unregister should not panic

        assert!(tracker.session_for("token").is_none());
    }

    // ===================
    // session_for Tests
    // ===================

    #[test]
    fn test_session_for_nonexistent() {
        let tracker = ProgressTracker::new();
        assert!(tracker.session_for("unknown").is_none());
    }

    #[test]
    fn test_session_for_returns_clone() {
        let tracker = ProgressTracker::new();
        tracker.register("token".to_string(), "session".to_string());

        let session1 = tracker.session_for("token");
        let session2 = tracker.session_for("token");

        assert_eq!(session1, session2);
    }

    // ===================
    // Full Lifecycle Tests
    // ===================

    #[test]
    fn test_register_unregister_reregister() {
        let tracker = ProgressTracker::new();

        tracker.register("token".to_string(), "session1".to_string());
        assert_eq!(tracker.session_for("token"), Some("session1".to_string()));

        tracker.unregister("token");
        assert!(tracker.session_for("token").is_none());

        tracker.register("token".to_string(), "session2".to_string());
        assert_eq!(tracker.session_for("token"), Some("session2".to_string()));
    }

    // ===================
    // Concurrent Access Tests
    // ===================

    #[test]
    fn test_concurrent_register() {
        use std::sync::Arc;
        use std::thread;

        let tracker = Arc::new(ProgressTracker::new());
        let mut handles = vec![];

        for i in 0..10 {
            let tracker_clone = tracker.clone();
            handles.push(thread::spawn(move || {
                tracker_clone.register(
                    format!("token-{}", i),
                    format!("session-{}", i),
                );
            }));
        }

        for h in handles {
            h.join().unwrap();
        }

        // Verify all tokens were registered
        for i in 0..10 {
            assert_eq!(
                tracker.session_for(&format!("token-{}", i)),
                Some(format!("session-{}", i))
            );
        }
    }

    #[test]
    fn test_concurrent_read_write() {
        use std::sync::Arc;
        use std::thread;

        let tracker = Arc::new(ProgressTracker::new());
        tracker.register("shared".to_string(), "session".to_string());

        let mut handles = vec![];

        // Readers
        for _ in 0..5 {
            let tracker_clone = tracker.clone();
            handles.push(thread::spawn(move || {
                for _ in 0..100 {
                    let _ = tracker_clone.session_for("shared");
                }
            }));
        }

        // Writers
        for i in 0..5 {
            let tracker_clone = tracker.clone();
            handles.push(thread::spawn(move || {
                tracker_clone.register(
                    format!("new-token-{}", i),
                    format!("new-session-{}", i),
                );
            }));
        }

        for h in handles {
            h.join().unwrap();
        }
    }

    // ===================
    // Special Characters Tests
    // ===================

    #[test]
    fn test_token_with_special_chars() {
        let tracker = ProgressTracker::new();

        tracker.register("token-with-dash".to_string(), "s1".to_string());
        tracker.register("token_with_underscore".to_string(), "s2".to_string());
        tracker.register("token.with.dots".to_string(), "s3".to_string());
        tracker.register("token/with/slashes".to_string(), "s4".to_string());

        assert_eq!(tracker.session_for("token-with-dash"), Some("s1".to_string()));
        assert_eq!(tracker.session_for("token_with_underscore"), Some("s2".to_string()));
        assert_eq!(tracker.session_for("token.with.dots"), Some("s3".to_string()));
        assert_eq!(tracker.session_for("token/with/slashes"), Some("s4".to_string()));
    }

    #[test]
    fn test_unicode_token() {
        let tracker = ProgressTracker::new();

        tracker.register("токен".to_string(), "сессия".to_string());

        assert_eq!(tracker.session_for("токен"), Some("сессия".to_string()));
    }

    #[test]
    fn test_empty_token() {
        let tracker = ProgressTracker::new();

        tracker.register(String::new(), "session".to_string());

        assert_eq!(tracker.session_for(""), Some("session".to_string()));
    }

    #[test]
    fn test_empty_session() {
        let tracker = ProgressTracker::new();

        tracker.register("token".to_string(), String::new());

        assert_eq!(tracker.session_for("token"), Some(String::new()));
    }

    // ===================
    // ProgressInfo Tests
    // ===================

    #[test]
    fn test_progress_info_clone() {
        let info = ProgressInfo {
            session_id: "my-session".to_string(),
        };
        let cloned = info.clone();

        assert_eq!(cloned.session_id, "my-session");
    }

    #[test]
    fn test_progress_info_debug() {
        let info = ProgressInfo {
            session_id: "test".to_string(),
        };
        let debug_str = format!("{:?}", info);

        assert!(debug_str.contains("ProgressInfo"));
        assert!(debug_str.contains("test"));
    }
}
