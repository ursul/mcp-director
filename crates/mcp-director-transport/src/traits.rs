use async_trait::async_trait;
use mcp_director_shared::error::Result;

#[async_trait]
pub trait Transport: Send + Sync {
    async fn start(&self) -> Result<()>;
    async fn stop(&self) -> Result<()>;
}
