use async_trait::async_trait;
use mcp_director_shared::error::Result;
use serde_json::Value;
use std::sync::Arc;

#[async_trait]
pub trait BackendEventHandler: Send + Sync {
    async fn handle_notification(&self, backend: &str, method: &str, params: Value);
    async fn handle_request(
        &self,
        backend: &str,
        id: Value,
        method: &str,
        params: Value,
    ) -> Result<Value>;
}

#[async_trait]
pub trait Backend: Send + Sync {
    async fn initialize(&self) -> Result<Value>;
    async fn send_request(&self, method: &str, params: Value) -> Result<Value>;
    async fn send_notification(&self, method: &str, params: Value) -> Result<()>;
    async fn send_response(&self, id: Value, result: Value, error: Option<Value>)
        -> Result<()>;
    async fn cancel_request(&self, request_id: &str, reason: Option<&str>) -> Result<()>;
    async fn shutdown(&self) -> Result<()>;
    fn name(&self) -> &str;
    async fn is_healthy(&self) -> bool;
    fn set_event_handler(&self, handler: Option<Arc<dyn BackendEventHandler>>);
}
