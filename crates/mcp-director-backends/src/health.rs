use crate::pool::BackendPool;
use mcp_director_shared::events::{DirectorEvent, EventBus};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::Mutex;
use tokio::time::{sleep, Duration};
use tracing::{error, info, warn};

pub struct HealthManager {
    pool: Arc<BackendPool>,
    retry_counts: Mutex<HashMap<String, u32>>,
    event_bus: Option<Arc<EventBus>>,
}

impl HealthManager {
    pub fn new(pool: Arc<BackendPool>) -> Self {
        Self {
            pool,
            retry_counts: Mutex::new(HashMap::new()),
            event_bus: None,
        }
    }

    pub fn with_event_bus(mut self, event_bus: Arc<EventBus>) -> Self {
        self.event_bus = Some(event_bus);
        self
    }

    pub async fn check_and_recover(&self) {
        let backends = self.pool.list_backends();
        for backend in backends {
            let name = backend.name().to_string();
            if !backend.is_healthy().await {
                warn!("Backend {} is unhealthy", name);

                if let Some(eb) = &self.event_bus {
                    eb.emit(DirectorEvent::BackendUnhealthy {
                        name: name.clone(),
                        error: "Health check failed".to_string(),
                    });
                }

                let mut counts = self.retry_counts.lock().await;
                let count = counts.entry(name.clone()).or_insert(0);
                *count += 1;

                let delay = Duration::from_secs(2u64.pow(*count).min(300)); // Max 5 min
                info!(
                    "Scheduling recovery for {} in {}s (attempt {})",
                    name,
                    delay.as_secs(),
                    *count
                );

                let backend_to_retry = backend.clone();
                let event_bus = self.event_bus.clone();
                tokio::spawn(async move {
                    sleep(delay).await;
                    info!("Attempting to recover backend: {}", name);
                    if let Err(e) = backend_to_retry.initialize().await {
                        error!("Recovery failed for {}: {}", name, e);
                    } else {
                        info!("Backend {} successfully recovered", name);
                        if let Some(eb) = event_bus {
                            eb.emit(DirectorEvent::BackendHealthy(name));
                        }
                    }
                });
            } else {
                // Reset counter on success
                let mut counts = self.retry_counts.lock().await;
                if counts.remove(&name).is_some() {
                    // If it was unhealthy before, emit healthy event
                    if let Some(eb) = &self.event_bus {
                        eb.emit(DirectorEvent::BackendHealthy(name));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::traits::Backend;
    use async_trait::async_trait;
    use mcp_director_shared::error::Result;
    use serde_json::{json, Value};
    use std::sync::atomic::{AtomicBool, Ordering};

    struct MockBackend {
        name: String,
        healthy: AtomicBool,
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

    #[tokio::test]
    async fn test_health_manager() {
        let event_bus = Arc::new(EventBus::new());
        let pool = Arc::new(BackendPool::new());

        let healthy_backend = Arc::new(MockBackend {
            name: "healthy".to_string(),
            healthy: AtomicBool::new(true),
        });
        let unhealthy_backend = Arc::new(MockBackend {
            name: "unhealthy".to_string(),
            healthy: AtomicBool::new(false),
        });

        pool.add_backend(healthy_backend);
        pool.add_backend(unhealthy_backend);

        let manager = HealthManager::new(pool.clone()).with_event_bus(event_bus.clone());
        let mut rx = event_bus.subscribe();

        manager.check_and_recover().await;

        // Should receive an event that the backend is unhealthy
        let event = rx.recv().await.unwrap();
        if let DirectorEvent::BackendUnhealthy { name, .. } = event {
            assert_eq!(name, "unhealthy");
        } else {
            panic!("Expected BackendUnhealthy event, got {:?}", event);
        }
    }

    #[tokio::test]
    async fn test_health_manager_recovery() {
        let event_bus = Arc::new(EventBus::new());
        let pool = Arc::new(BackendPool::new());

        let backend = Arc::new(MockBackend {
            name: "recovering".to_string(),
            healthy: AtomicBool::new(false),
        });
        pool.add_backend(backend.clone());

        let manager = HealthManager::new(pool.clone()).with_event_bus(event_bus.clone());
        let mut rx = event_bus.subscribe();

        manager.check_and_recover().await;
        let _ = rx.recv().await.unwrap(); // BackendUnhealthy

        // Make it healthy
        backend.healthy.store(true, Ordering::SeqCst);
        manager.check_and_recover().await;

        let event = rx.recv().await.unwrap();
        if let DirectorEvent::BackendHealthy(name) = event {
            assert_eq!(name, "recovering");
        } else {
            panic!("Expected BackendHealthy event, got {:?}", event);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn test_health_manager_scheduled_recovery() {
        let event_bus = Arc::new(EventBus::new());
        let pool = Arc::new(BackendPool::new());

        let backend = Arc::new(MockBackend {
            name: "scheduled".to_string(),
            healthy: AtomicBool::new(false),
        });
        pool.add_backend(backend);

        let manager = HealthManager::new(pool).with_event_bus(event_bus.clone());
        let mut rx = event_bus.subscribe();

        manager.check_and_recover().await;
        let event = rx.recv().await.unwrap();
        if let DirectorEvent::BackendUnhealthy { name, .. } = event {
            assert_eq!(name, "scheduled");
        } else {
            panic!("Expected BackendUnhealthy event, got {:?}", event);
        }

        tokio::time::advance(Duration::from_secs(2)).await;
        let event = rx.recv().await.unwrap();
        if let DirectorEvent::BackendHealthy(name) = event {
            assert_eq!(name, "scheduled");
        } else {
            panic!("Expected BackendHealthy event, got {:?}", event);
        }
    }
}
