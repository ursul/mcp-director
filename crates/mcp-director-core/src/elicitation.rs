use std::time::Duration;
use tokio::sync::oneshot;
use tokio::time::timeout;

#[derive(Debug, Clone)]
pub struct ElicitationManager {
    timeout: Duration,
}

impl ElicitationManager {
    pub fn new(timeout: Duration) -> Self {
        Self { timeout }
    }

    pub async fn wait_for_response(
        &self,
        rx: oneshot::Receiver<serde_json::Value>,
    ) -> Result<serde_json::Value, String> {
        match timeout(self.timeout, rx).await {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(_)) => Err("elicitation response channel closed".to_string()),
            Err(_) => Err("elicitation timed out".to_string()),
        }
    }
}

impl Default for ElicitationManager {
    fn default() -> Self {
        Self::new(Duration::from_secs(120))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // ===================
    // Constructor Tests
    // ===================

    #[test]
    fn test_new_with_custom_timeout() {
        let manager = ElicitationManager::new(Duration::from_secs(30));
        assert_eq!(manager.timeout, Duration::from_secs(30));
    }

    #[test]
    fn test_new_with_zero_timeout() {
        let manager = ElicitationManager::new(Duration::ZERO);
        assert_eq!(manager.timeout, Duration::ZERO);
    }

    #[test]
    fn test_new_with_large_timeout() {
        let manager = ElicitationManager::new(Duration::from_secs(3600));
        assert_eq!(manager.timeout, Duration::from_secs(3600));
    }

    // ===================
    // Default Tests
    // ===================

    #[test]
    fn test_default_timeout() {
        let manager = ElicitationManager::default();
        assert_eq!(manager.timeout, Duration::from_secs(120));
    }

    // ===================
    // Clone Tests
    // ===================

    #[test]
    fn test_clone() {
        let manager = ElicitationManager::new(Duration::from_secs(60));
        let cloned = manager.clone();
        assert_eq!(cloned.timeout, Duration::from_secs(60));
    }

    // ===================
    // wait_for_response Tests
    // ===================

    #[tokio::test]
    async fn test_wait_for_response_success() {
        let manager = ElicitationManager::new(Duration::from_secs(5));
        let (tx, rx) = oneshot::channel();

        // Send response immediately
        tx.send(json!({"result": "ok"})).unwrap();

        let result = manager.wait_for_response(rx).await;
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), json!({"result": "ok"}));
    }

    #[tokio::test]
    async fn test_wait_for_response_with_different_values() {
        let manager = ElicitationManager::new(Duration::from_secs(5));

        // Test with string value
        let (tx, rx) = oneshot::channel();
        tx.send(json!("simple string")).unwrap();
        let result = manager.wait_for_response(rx).await;
        assert_eq!(result.unwrap(), json!("simple string"));

        // Test with number
        let (tx, rx) = oneshot::channel();
        tx.send(json!(42)).unwrap();
        let result = manager.wait_for_response(rx).await;
        assert_eq!(result.unwrap(), json!(42));

        // Test with array
        let (tx, rx) = oneshot::channel();
        tx.send(json!([1, 2, 3])).unwrap();
        let result = manager.wait_for_response(rx).await;
        assert_eq!(result.unwrap(), json!([1, 2, 3]));

        // Test with null
        let (tx, rx) = oneshot::channel();
        tx.send(json!(null)).unwrap();
        let result = manager.wait_for_response(rx).await;
        assert_eq!(result.unwrap(), json!(null));
    }

    #[tokio::test]
    async fn test_wait_for_response_channel_closed() {
        let manager = ElicitationManager::new(Duration::from_secs(5));
        let (tx, rx) = oneshot::channel::<serde_json::Value>();

        // Drop sender without sending
        drop(tx);

        let result = manager.wait_for_response(rx).await;
        assert!(result.is_err());
        assert_eq!(result.unwrap_err(), "elicitation response channel closed");
    }

    #[tokio::test]
    async fn test_wait_for_response_timeout() {
        let manager = ElicitationManager::new(Duration::from_millis(50));
        let (_tx, rx) = oneshot::channel::<serde_json::Value>();

        // Don't send anything, let it timeout
        let result = manager.wait_for_response(rx).await;
        assert!(result.is_err());
        assert_eq!(result.unwrap_err(), "elicitation timed out");
    }

    #[tokio::test]
    async fn test_wait_for_response_delayed_success() {
        let manager = ElicitationManager::new(Duration::from_secs(5));
        let (tx, rx) = oneshot::channel();

        // Spawn task to send response after delay
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            let _ = tx.send(json!({"delayed": true}));
        });

        let result = manager.wait_for_response(rx).await;
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), json!({"delayed": true}));
    }

    #[tokio::test]
    async fn test_wait_for_response_complex_object() {
        let manager = ElicitationManager::new(Duration::from_secs(5));
        let (tx, rx) = oneshot::channel();

        let complex = json!({
            "user": {
                "name": "John",
                "age": 30,
                "tags": ["admin", "user"],
                "metadata": {
                    "created": "2024-01-01",
                    "active": true
                }
            }
        });

        tx.send(complex.clone()).unwrap();

        let result = manager.wait_for_response(rx).await;
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), complex);
    }

    // ===================
    // Edge Cases
    // ===================

    #[tokio::test]
    async fn test_zero_timeout_causes_immediate_timeout() {
        let manager = ElicitationManager::new(Duration::ZERO);
        let (_tx, rx) = oneshot::channel::<serde_json::Value>();

        let result = manager.wait_for_response(rx).await;
        assert!(result.is_err());
        assert_eq!(result.unwrap_err(), "elicitation timed out");
    }

    #[tokio::test]
    async fn test_multiple_managers_independent() {
        let manager1 = ElicitationManager::new(Duration::from_secs(1));
        let manager2 = ElicitationManager::new(Duration::from_secs(2));

        let (tx1, rx1) = oneshot::channel();
        let (tx2, rx2) = oneshot::channel();

        tx1.send(json!("from manager1")).unwrap();
        tx2.send(json!("from manager2")).unwrap();

        let result1 = manager1.wait_for_response(rx1).await;
        let result2 = manager2.wait_for_response(rx2).await;

        assert_eq!(result1.unwrap(), json!("from manager1"));
        assert_eq!(result2.unwrap(), json!("from manager2"));
    }
}
