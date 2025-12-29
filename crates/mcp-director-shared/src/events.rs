use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum DirectorEvent {
    BackendHealthy(String),
    BackendUnhealthy { name: String, error: String },
    ConfigReloaded,
}

#[derive(Clone)]
pub struct EventBus {
    tx: broadcast::Sender<DirectorEvent>,
}

impl EventBus {
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(100);
        Self { tx }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<DirectorEvent> {
        self.tx.subscribe()
    }

    pub fn emit(&self, event: DirectorEvent) {
        let _ = self.tx.send(event);
    }
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_event_bus() {
        let bus = EventBus::new();
        let mut rx = bus.subscribe();

        let event = DirectorEvent::BackendHealthy("test".to_string());
        bus.emit(event.clone());

        let received = rx.recv().await.unwrap();
        match (received, event) {
            (DirectorEvent::BackendHealthy(s1), DirectorEvent::BackendHealthy(s2)) => {
                assert_eq!(s1, s2)
            }
            _ => panic!("Events don't match"),
        }
    }

    #[test]
    fn test_event_bus_default() {
        let _bus = EventBus::default();
    }

    #[test]
    fn test_event_serialization() {
        let events = vec![
            DirectorEvent::BackendHealthy("test".to_string()),
            DirectorEvent::BackendUnhealthy {
                name: "test".to_string(),
                error: "error".to_string(),
            },
            DirectorEvent::ConfigReloaded,
        ];

        for event in events {
            let serialized = serde_json::to_string(&event).unwrap();
            let deserialized: DirectorEvent = serde_json::from_str(&serialized).unwrap();
            match (event, deserialized) {
                (DirectorEvent::BackendHealthy(a), DirectorEvent::BackendHealthy(b)) => {
                    assert_eq!(a, b)
                }
                (
                    DirectorEvent::BackendUnhealthy {
                        name: n1,
                        error: e1,
                    },
                    DirectorEvent::BackendUnhealthy {
                        name: n2,
                        error: e2,
                    },
                ) => {
                    assert_eq!(n1, n2);
                    assert_eq!(e1, e2);
                }
                (DirectorEvent::ConfigReloaded, DirectorEvent::ConfigReloaded) => (),
                _ => panic!("Deserialization failed"),
            }
        }
    }
}
