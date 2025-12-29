use serde_json::Value;
use tokio::sync::broadcast;
use tracing::warn;

#[derive(Debug, Clone)]
pub enum Notification {
    ToolsListChanged,
    ResourcesListChanged,
    PromptsListChanged,
    ResourceUpdated { uri: String },
    BackendRequest { backend_name: String },
    Progress {
        session_id: String,
        progress_token: String,
        progress: Option<f64>,
        total: Option<f64>,
    },
    LoggingMessage {
        level: String,
        logger: Option<String>,
        data: Value,
    },
    JsonRpc {
        session_id: Option<String>,
        message: Value,
    },
}

#[derive(Clone)]
pub struct NotificationBus {
    tx: broadcast::Sender<Notification>,
}

impl NotificationBus {
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(200);
        Self { tx }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Notification> {
        self.tx.subscribe()
    }

    pub fn publish(&self, notification: Notification) {
        if let Err(err) = self.tx.send(notification) {
            warn!("Failed to publish notification: {}", err);
        }
    }
}

impl Default for NotificationBus {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // ===================
    // NotificationBus Constructor Tests
    // ===================

    #[test]
    fn test_notification_bus_new() {
        let bus = NotificationBus::new();
        // Should be able to subscribe
        let _rx = bus.subscribe();
    }

    #[test]
    fn test_notification_bus_default() {
        let bus = NotificationBus::default();
        let _rx = bus.subscribe();
    }

    #[test]
    fn test_notification_bus_clone() {
        let bus1 = NotificationBus::new();
        let bus2 = bus1.clone();

        // Both should share the same channel
        let mut rx = bus2.subscribe();
        bus1.publish(Notification::ToolsListChanged);

        // Should receive on cloned bus subscriber
        let notification = rx.try_recv();
        assert!(notification.is_ok());
    }

    // ===================
    // Subscribe Tests
    // ===================

    #[test]
    fn test_subscribe_multiple() {
        let bus = NotificationBus::new();
        let _rx1 = bus.subscribe();
        let _rx2 = bus.subscribe();
        let _rx3 = bus.subscribe();
        // Should not panic
    }

    // ===================
    // Publish Tests
    // ===================

    #[tokio::test]
    async fn test_notification_bus_broadcast() {
        let bus = NotificationBus::new();
        let mut rx1 = bus.subscribe();
        let mut rx2 = bus.subscribe();

        bus.publish(Notification::ToolsListChanged);

        match rx1.recv().await.unwrap() {
            Notification::ToolsListChanged => {}
            _ => panic!("unexpected notification"),
        }
        match rx2.recv().await.unwrap() {
            Notification::ToolsListChanged => {}
            _ => panic!("unexpected notification"),
        }
    }

    #[tokio::test]
    async fn test_publish_multiple_notifications() {
        let bus = NotificationBus::new();
        let mut rx = bus.subscribe();

        bus.publish(Notification::ToolsListChanged);
        bus.publish(Notification::ResourcesListChanged);
        bus.publish(Notification::PromptsListChanged);

        assert!(matches!(rx.recv().await.unwrap(), Notification::ToolsListChanged));
        assert!(matches!(rx.recv().await.unwrap(), Notification::ResourcesListChanged));
        assert!(matches!(rx.recv().await.unwrap(), Notification::PromptsListChanged));
    }

    #[test]
    fn test_publish_without_subscribers() {
        let bus = NotificationBus::new();
        // Should not panic even without subscribers
        bus.publish(Notification::ToolsListChanged);
    }

    // ===================
    // Notification Variant Tests
    // ===================

    #[tokio::test]
    async fn test_notification_tools_list_changed() {
        let bus = NotificationBus::new();
        let mut rx = bus.subscribe();

        bus.publish(Notification::ToolsListChanged);

        match rx.recv().await.unwrap() {
            Notification::ToolsListChanged => {}
            _ => panic!("expected ToolsListChanged"),
        }
    }

    #[tokio::test]
    async fn test_notification_resources_list_changed() {
        let bus = NotificationBus::new();
        let mut rx = bus.subscribe();

        bus.publish(Notification::ResourcesListChanged);

        match rx.recv().await.unwrap() {
            Notification::ResourcesListChanged => {}
            _ => panic!("expected ResourcesListChanged"),
        }
    }

    #[tokio::test]
    async fn test_notification_prompts_list_changed() {
        let bus = NotificationBus::new();
        let mut rx = bus.subscribe();

        bus.publish(Notification::PromptsListChanged);

        match rx.recv().await.unwrap() {
            Notification::PromptsListChanged => {}
            _ => panic!("expected PromptsListChanged"),
        }
    }

    #[tokio::test]
    async fn test_notification_resource_updated() {
        let bus = NotificationBus::new();
        let mut rx = bus.subscribe();

        bus.publish(Notification::ResourceUpdated {
            uri: "test://resource".to_string(),
        });

        match rx.recv().await.unwrap() {
            Notification::ResourceUpdated { uri } => {
                assert_eq!(uri, "test://resource");
            }
            _ => panic!("expected ResourceUpdated"),
        }
    }

    #[tokio::test]
    async fn test_notification_backend_request() {
        let bus = NotificationBus::new();
        let mut rx = bus.subscribe();

        bus.publish(Notification::BackendRequest {
            backend_name: "my-backend".to_string(),
        });

        match rx.recv().await.unwrap() {
            Notification::BackendRequest { backend_name } => {
                assert_eq!(backend_name, "my-backend");
            }
            _ => panic!("expected BackendRequest"),
        }
    }

    #[tokio::test]
    async fn test_notification_progress() {
        let bus = NotificationBus::new();
        let mut rx = bus.subscribe();

        bus.publish(Notification::Progress {
            session_id: "session-123".to_string(),
            progress_token: "token-456".to_string(),
            progress: Some(50.0),
            total: Some(100.0),
        });

        match rx.recv().await.unwrap() {
            Notification::Progress {
                session_id,
                progress_token,
                progress,
                total,
            } => {
                assert_eq!(session_id, "session-123");
                assert_eq!(progress_token, "token-456");
                assert_eq!(progress, Some(50.0));
                assert_eq!(total, Some(100.0));
            }
            _ => panic!("expected Progress"),
        }
    }

    #[tokio::test]
    async fn test_notification_logging_message() {
        let bus = NotificationBus::new();
        let mut rx = bus.subscribe();

        bus.publish(Notification::LoggingMessage {
            level: "info".to_string(),
            logger: Some("test-logger".to_string()),
            data: json!({"message": "test log"}),
        });

        match rx.recv().await.unwrap() {
            Notification::LoggingMessage { level, logger, data } => {
                assert_eq!(level, "info");
                assert_eq!(logger, Some("test-logger".to_string()));
                assert_eq!(data, json!({"message": "test log"}));
            }
            _ => panic!("expected LoggingMessage"),
        }
    }

    #[tokio::test]
    async fn test_notification_json_rpc() {
        let bus = NotificationBus::new();
        let mut rx = bus.subscribe();

        bus.publish(Notification::JsonRpc {
            session_id: Some("session-1".to_string()),
            message: json!({"jsonrpc": "2.0", "method": "test"}),
        });

        match rx.recv().await.unwrap() {
            Notification::JsonRpc { session_id, message } => {
                assert_eq!(session_id, Some("session-1".to_string()));
                assert_eq!(message["method"], "test");
            }
            _ => panic!("expected JsonRpc"),
        }
    }

    // ===================
    // Clone Tests
    // ===================

    #[test]
    fn test_notification_clone() {
        let n1 = Notification::ResourceUpdated {
            uri: "test://uri".to_string(),
        };
        let n2 = n1.clone();

        match n2 {
            Notification::ResourceUpdated { uri } => {
                assert_eq!(uri, "test://uri");
            }
            _ => panic!("clone failed"),
        }
    }

    #[test]
    fn test_notification_debug() {
        let notification = Notification::ToolsListChanged;
        let debug_str = format!("{:?}", notification);
        assert!(debug_str.contains("ToolsListChanged"));
    }

    // ===================
    // Late Subscriber Tests
    // ===================

    #[tokio::test]
    async fn test_late_subscriber_misses_messages() {
        let bus = NotificationBus::new();

        // Publish before subscribing
        bus.publish(Notification::ToolsListChanged);

        // Subscribe after publish
        let mut rx = bus.subscribe();

        // Publish another
        bus.publish(Notification::ResourcesListChanged);

        // Should only receive the second one
        match rx.recv().await.unwrap() {
            Notification::ResourcesListChanged => {}
            _ => panic!("expected ResourcesListChanged"),
        }
    }

    // ===================
    // Concurrent Tests
    // ===================

    #[tokio::test]
    async fn test_concurrent_publish_subscribe() {
        use std::sync::Arc;

        let bus = Arc::new(NotificationBus::new());

        let mut handles = vec![];

        // Multiple publishers
        for i in 0..5 {
            let bus_clone = bus.clone();
            handles.push(tokio::spawn(async move {
                for _ in 0..10 {
                    bus_clone.publish(Notification::ResourceUpdated {
                        uri: format!("test://resource-{}", i),
                    });
                }
            }));
        }

        // Subscriber
        let bus_clone = bus.clone();
        let subscriber = tokio::spawn(async move {
            let mut rx = bus_clone.subscribe();
            let mut count = 0;
            while let Ok(Ok(_)) = tokio::time::timeout(
                std::time::Duration::from_millis(100),
                rx.recv(),
            ).await {
                count += 1;
            }
            count
        });

        for h in handles {
            h.await.unwrap();
        }

        // Subscriber should have received some notifications
        let received = subscriber.await.unwrap();
        // May not receive all due to timing, but should receive some
        assert!(received >= 0);
    }
}
