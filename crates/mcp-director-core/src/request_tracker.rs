use dashmap::DashMap;
use std::time::Instant;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone)]
pub struct ActiveRequest {
    pub request_id: String,
    pub backend_name: String,
    pub session_id: Option<String>,
    pub cancel_token: CancellationToken,
    pub started_at: Instant,
}

#[derive(Default)]
pub struct RequestTracker {
    active: DashMap<String, ActiveRequest>,
}

impl RequestTracker {
    pub fn new() -> Self {
        Self {
            active: DashMap::new(),
        }
    }

    pub fn register(
        &self,
        request_key: String,
        request_id: String,
        backend_name: String,
        session_id: Option<String>,
    ) -> CancellationToken {
        let token = CancellationToken::new();
        let request = ActiveRequest {
            request_id,
            backend_name,
            session_id,
            cancel_token: token.clone(),
            started_at: Instant::now(),
        };
        self.active.insert(request_key, request);
        token
    }

    pub fn cancel(&self, request_key: &str) -> Option<ActiveRequest> {
        if let Some(entry) = self.active.get(request_key) {
            entry.cancel_token.cancel();
            return Some(entry.clone());
        }
        None
    }

    pub fn complete(&self, request_key: &str) {
        self.active.remove(request_key);
    }

    pub fn list(&self) -> Vec<ActiveRequest> {
        self.active.iter().map(|entry| entry.clone()).collect()
    }

    pub fn list_keys(&self) -> Vec<String> {
        self.active.iter().map(|entry| entry.key().clone()).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.active.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::time::{timeout, Duration};

    #[tokio::test]
    async fn test_request_tracker_register_cancel_complete() {
        let tracker = RequestTracker::new();
        let token = tracker.register(
            "session:req1".to_string(),
            "req1".to_string(),
            "backend".to_string(),
            None,
        );
        assert!(!token.is_cancelled());

        let active = tracker
            .cancel("session:req1")
            .expect("request should exist");
        assert!(active.cancel_token.is_cancelled());
        timeout(Duration::from_millis(50), active.cancel_token.cancelled())
            .await
            .unwrap();

        tracker.complete("session:req1");
        assert!(tracker.is_empty());
    }

    #[test]
    fn test_request_tracker_duplicate_registration() {
        let tracker = RequestTracker::new();
        tracker.register(
            "session:req1".to_string(),
            "req1".to_string(),
            "backend-a".to_string(),
            None,
        );
        tracker.register(
            "session:req1".to_string(),
            "req1b".to_string(),
            "backend-b".to_string(),
            None,
        );
        let entries = tracker.list();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].backend_name, "backend-b");
        assert_eq!(entries[0].request_id, "req1b");
    }

    #[test]
    fn test_request_tracker_new_is_empty() {
        let tracker = RequestTracker::new();
        assert!(tracker.is_empty());
        assert!(tracker.list().is_empty());
        assert!(tracker.list_keys().is_empty());
    }

    #[test]
    fn test_request_tracker_default() {
        let tracker = RequestTracker::default();
        assert!(tracker.is_empty());
    }

    #[test]
    fn test_request_tracker_list_keys() {
        let tracker = RequestTracker::new();
        tracker.register(
            "key1".to_string(),
            "req1".to_string(),
            "backend".to_string(),
            None,
        );
        tracker.register(
            "key2".to_string(),
            "req2".to_string(),
            "backend".to_string(),
            Some("session".to_string()),
        );

        let keys = tracker.list_keys();
        assert_eq!(keys.len(), 2);
        assert!(keys.contains(&"key1".to_string()));
        assert!(keys.contains(&"key2".to_string()));
    }

    #[test]
    fn test_request_tracker_cancel_nonexistent() {
        let tracker = RequestTracker::new();
        let result = tracker.cancel("nonexistent");
        assert!(result.is_none());
    }

    #[test]
    fn test_request_tracker_complete_nonexistent() {
        let tracker = RequestTracker::new();
        // Should not panic
        tracker.complete("nonexistent");
        assert!(tracker.is_empty());
    }

    #[test]
    fn test_request_tracker_with_session_id() {
        let tracker = RequestTracker::new();
        tracker.register(
            "key".to_string(),
            "req".to_string(),
            "backend".to_string(),
            Some("session-123".to_string()),
        );

        let entries = tracker.list();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].session_id, Some("session-123".to_string()));
    }

    #[test]
    fn test_active_request_clone() {
        let token = CancellationToken::new();
        let request = ActiveRequest {
            request_id: "req".to_string(),
            backend_name: "backend".to_string(),
            session_id: Some("session".to_string()),
            cancel_token: token.clone(),
            started_at: Instant::now(),
        };

        let cloned = request.clone();
        assert_eq!(request.request_id, cloned.request_id);
        assert_eq!(request.backend_name, cloned.backend_name);
        assert_eq!(request.session_id, cloned.session_id);
    }

    #[test]
    fn test_active_request_debug() {
        let request = ActiveRequest {
            request_id: "req-123".to_string(),
            backend_name: "backend".to_string(),
            session_id: None,
            cancel_token: CancellationToken::new(),
            started_at: Instant::now(),
        };

        let debug = format!("{:?}", request);
        assert!(debug.contains("ActiveRequest"));
        assert!(debug.contains("req-123"));
    }

    #[test]
    fn test_request_tracker_multiple_requests() {
        let tracker = RequestTracker::new();

        for i in 0..10 {
            tracker.register(
                format!("key-{}", i),
                format!("req-{}", i),
                format!("backend-{}", i % 3),
                None,
            );
        }

        assert_eq!(tracker.list().len(), 10);
        assert!(!tracker.is_empty());

        // Complete half
        for i in 0..5 {
            tracker.complete(&format!("key-{}", i));
        }

        assert_eq!(tracker.list().len(), 5);
    }

    #[tokio::test]
    async fn test_cancellation_token_propagates() {
        let tracker = RequestTracker::new();
        let token = tracker.register(
            "key".to_string(),
            "req".to_string(),
            "backend".to_string(),
            None,
        );

        // Token should not be cancelled initially
        assert!(!token.is_cancelled());

        // Cancel via tracker
        tracker.cancel("key");

        // Token should now be cancelled
        assert!(token.is_cancelled());

        // The cancelled() future should complete immediately
        timeout(Duration::from_millis(10), token.cancelled())
            .await
            .expect("should not timeout");
    }
}
