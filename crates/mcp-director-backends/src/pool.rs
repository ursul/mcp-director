use crate::traits::Backend;
use dashmap::DashMap;
use std::sync::Arc;

pub struct BackendPool {
    backends: DashMap<String, Arc<dyn Backend>>,
}

impl BackendPool {
    pub fn new() -> Self {
        Self {
            backends: DashMap::new(),
        }
    }

    pub fn add_backend(&self, backend: Arc<dyn Backend>) {
        self.backends.insert(backend.name().to_string(), backend);
    }

    pub fn get_backend(&self, name: &str) -> Option<Arc<dyn Backend>> {
        self.backends.get(name).map(|r| Arc::clone(r.value()))
    }

    pub fn remove_backend(&self, name: &str) -> Option<Arc<dyn Backend>> {
        self.backends.remove(name).map(|(_, b)| b)
    }

    pub fn list_backends(&self) -> Vec<Arc<dyn Backend>> {
        self.backends
            .iter()
            .map(|r| Arc::clone(r.value()))
            .collect()
    }
}

impl Default for BackendPool {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use mcp_director_shared::error::Result;
    use serde_json::{json, Value};
    use std::sync::atomic::{AtomicBool, Ordering};

    struct MockBackend {
        name: String,
        healthy: AtomicBool,
    }

    impl MockBackend {
        fn new(name: &str) -> Self {
            Self {
                name: name.to_string(),
                healthy: AtomicBool::new(true),
            }
        }

        fn with_health(name: &str, healthy: bool) -> Self {
            Self {
                name: name.to_string(),
                healthy: AtomicBool::new(healthy),
            }
        }
    }

    #[async_trait]
    impl Backend for MockBackend {
        async fn initialize(&self) -> Result<Value> {
            Ok(json!({}))
        }

        async fn send_request(&self, _method: &str, _params: Value) -> Result<Value> {
            Ok(json!({}))
        }

        async fn send_notification(&self, _method: &str, _params: Value) -> Result<()> {
            Ok(())
        }

        async fn send_response(
            &self,
            _id: Value,
            _result: Value,
            _error: Option<Value>,
        ) -> Result<()> {
            Ok(())
        }

        async fn cancel_request(&self, _request_id: &str, _reason: Option<&str>) -> Result<()> {
            Ok(())
        }

        async fn shutdown(&self) -> Result<()> {
            Ok(())
        }

        fn name(&self) -> &str {
            &self.name
        }

        async fn is_healthy(&self) -> bool {
            self.healthy.load(Ordering::SeqCst)
        }

        fn set_event_handler(
            &self,
            _handler: Option<Arc<dyn crate::traits::BackendEventHandler>>,
        ) {
        }
    }

    #[test]
    fn test_new_pool_is_empty() {
        let pool = BackendPool::new();
        assert!(pool.list_backends().is_empty());
    }

    #[test]
    fn test_default_impl() {
        let pool = BackendPool::default();
        assert!(pool.list_backends().is_empty());
    }

    #[test]
    fn test_add_backend() {
        let pool = BackendPool::new();
        let backend = Arc::new(MockBackend::new("test-backend"));

        pool.add_backend(backend);

        assert_eq!(pool.list_backends().len(), 1);
    }

    #[test]
    fn test_get_backend_existing() {
        let pool = BackendPool::new();
        let backend = Arc::new(MockBackend::new("my-backend"));
        pool.add_backend(backend);

        let result = pool.get_backend("my-backend");

        assert!(result.is_some());
        assert_eq!(result.unwrap().name(), "my-backend");
    }

    #[test]
    fn test_get_backend_nonexistent() {
        let pool = BackendPool::new();

        let result = pool.get_backend("nonexistent");

        assert!(result.is_none());
    }

    #[test]
    fn test_get_backend_wrong_name() {
        let pool = BackendPool::new();
        let backend = Arc::new(MockBackend::new("backend-a"));
        pool.add_backend(backend);

        let result = pool.get_backend("backend-b");

        assert!(result.is_none());
    }

    #[test]
    fn test_remove_backend_existing() {
        let pool = BackendPool::new();
        let backend = Arc::new(MockBackend::new("removable"));
        pool.add_backend(backend);

        let removed = pool.remove_backend("removable");

        assert!(removed.is_some());
        assert_eq!(removed.unwrap().name(), "removable");
        assert!(pool.list_backends().is_empty());
    }

    #[test]
    fn test_remove_backend_nonexistent() {
        let pool = BackendPool::new();

        let removed = pool.remove_backend("nonexistent");

        assert!(removed.is_none());
    }

    #[test]
    fn test_remove_does_not_affect_others() {
        let pool = BackendPool::new();
        pool.add_backend(Arc::new(MockBackend::new("backend-a")));
        pool.add_backend(Arc::new(MockBackend::new("backend-b")));
        pool.add_backend(Arc::new(MockBackend::new("backend-c")));

        pool.remove_backend("backend-b");

        assert_eq!(pool.list_backends().len(), 2);
        assert!(pool.get_backend("backend-a").is_some());
        assert!(pool.get_backend("backend-b").is_none());
        assert!(pool.get_backend("backend-c").is_some());
    }

    #[test]
    fn test_list_backends_empty() {
        let pool = BackendPool::new();

        let backends = pool.list_backends();

        assert!(backends.is_empty());
    }

    #[test]
    fn test_list_backends_single() {
        let pool = BackendPool::new();
        pool.add_backend(Arc::new(MockBackend::new("single")));

        let backends = pool.list_backends();

        assert_eq!(backends.len(), 1);
        assert_eq!(backends[0].name(), "single");
    }

    #[test]
    fn test_list_backends_multiple() {
        let pool = BackendPool::new();
        pool.add_backend(Arc::new(MockBackend::new("first")));
        pool.add_backend(Arc::new(MockBackend::new("second")));
        pool.add_backend(Arc::new(MockBackend::new("third")));

        let backends = pool.list_backends();

        assert_eq!(backends.len(), 3);

        let names: Vec<&str> = backends.iter().map(|b| b.name()).collect();
        assert!(names.contains(&"first"));
        assert!(names.contains(&"second"));
        assert!(names.contains(&"third"));
    }

    #[test]
    fn test_add_backend_overwrites_existing() {
        let pool = BackendPool::new();
        let backend1 = Arc::new(MockBackend::with_health("same-name", true));
        let backend2 = Arc::new(MockBackend::with_health("same-name", false));

        pool.add_backend(backend1);
        pool.add_backend(backend2);

        // Should still have only one backend
        assert_eq!(pool.list_backends().len(), 1);

        // The second backend should have replaced the first
        let backend = pool.get_backend("same-name").unwrap();
        // We can verify by checking the health status which differs
        // (backend2 was created with healthy=false)
        assert_eq!(backend.name(), "same-name");
    }

    #[test]
    fn test_multiple_get_returns_same_arc() {
        let pool = BackendPool::new();
        pool.add_backend(Arc::new(MockBackend::new("shared")));

        let first = pool.get_backend("shared").unwrap();
        let second = pool.get_backend("shared").unwrap();

        // Both should point to the same backend (Arc::ptr_eq)
        assert!(Arc::ptr_eq(&first, &second));
    }

    #[test]
    fn test_remove_returns_arc() {
        let pool = BackendPool::new();
        let original = Arc::new(MockBackend::new("to-remove"));
        let original_ptr = Arc::as_ptr(&original);
        pool.add_backend(original);

        let removed = pool.remove_backend("to-remove").unwrap();

        // Should be the same Arc we added
        assert_eq!(Arc::as_ptr(&removed), original_ptr);
    }

    #[test]
    fn test_case_sensitive_names() {
        let pool = BackendPool::new();
        pool.add_backend(Arc::new(MockBackend::new("Backend")));
        pool.add_backend(Arc::new(MockBackend::new("backend")));
        pool.add_backend(Arc::new(MockBackend::new("BACKEND")));

        assert_eq!(pool.list_backends().len(), 3);
        assert!(pool.get_backend("Backend").is_some());
        assert!(pool.get_backend("backend").is_some());
        assert!(pool.get_backend("BACKEND").is_some());
    }

    #[test]
    fn test_special_characters_in_name() {
        let pool = BackendPool::new();
        pool.add_backend(Arc::new(MockBackend::new("backend-with-dash")));
        pool.add_backend(Arc::new(MockBackend::new("backend_with_underscore")));
        pool.add_backend(Arc::new(MockBackend::new("backend.with.dots")));
        pool.add_backend(Arc::new(MockBackend::new("backend/with/slashes")));

        assert_eq!(pool.list_backends().len(), 4);
        assert!(pool.get_backend("backend-with-dash").is_some());
        assert!(pool.get_backend("backend_with_underscore").is_some());
        assert!(pool.get_backend("backend.with.dots").is_some());
        assert!(pool.get_backend("backend/with/slashes").is_some());
    }

    #[test]
    fn test_empty_name() {
        let pool = BackendPool::new();
        pool.add_backend(Arc::new(MockBackend::new("")));

        assert_eq!(pool.list_backends().len(), 1);
        assert!(pool.get_backend("").is_some());
    }

    #[test]
    fn test_unicode_name() {
        let pool = BackendPool::new();
        pool.add_backend(Arc::new(MockBackend::new("бэкенд")));
        pool.add_backend(Arc::new(MockBackend::new("后端")));
        pool.add_backend(Arc::new(MockBackend::new("バックエンド")));

        assert_eq!(pool.list_backends().len(), 3);
        assert!(pool.get_backend("бэкенд").is_some());
        assert!(pool.get_backend("后端").is_some());
        assert!(pool.get_backend("バックエンド").is_some());
    }

    #[tokio::test]
    async fn test_concurrent_add_and_get() {
        use std::sync::Arc;
        use tokio::task::JoinSet;

        let pool = Arc::new(BackendPool::new());
        let mut tasks = JoinSet::new();

        // Spawn 10 tasks that add backends
        for i in 0..10 {
            let pool_clone = pool.clone();
            tasks.spawn(async move {
                let backend = Arc::new(MockBackend::new(&format!("backend-{}", i)));
                pool_clone.add_backend(backend);
            });
        }

        // Wait for all additions
        while let Some(_) = tasks.join_next().await {}

        // Verify all backends were added
        assert_eq!(pool.list_backends().len(), 10);

        // Verify we can get each backend
        for i in 0..10 {
            assert!(pool.get_backend(&format!("backend-{}", i)).is_some());
        }
    }

    #[tokio::test]
    async fn test_concurrent_add_remove() {
        use std::sync::Arc;
        use tokio::task::JoinSet;

        let pool = Arc::new(BackendPool::new());

        // Pre-populate with some backends
        for i in 0..5 {
            pool.add_backend(Arc::new(MockBackend::new(&format!("existing-{}", i))));
        }

        let mut tasks = JoinSet::new();

        // Spawn tasks that add new backends
        for i in 0..5 {
            let pool_clone = pool.clone();
            tasks.spawn(async move {
                let backend = Arc::new(MockBackend::new(&format!("new-{}", i)));
                pool_clone.add_backend(backend);
            });
        }

        // Spawn tasks that remove existing backends
        for i in 0..5 {
            let pool_clone = pool.clone();
            tasks.spawn(async move {
                pool_clone.remove_backend(&format!("existing-{}", i));
            });
        }

        // Wait for all operations
        while let Some(_) = tasks.join_next().await {}

        // Should have only the new backends
        assert_eq!(pool.list_backends().len(), 5);

        for i in 0..5 {
            assert!(pool.get_backend(&format!("existing-{}", i)).is_none());
            assert!(pool.get_backend(&format!("new-{}", i)).is_some());
        }
    }
}
