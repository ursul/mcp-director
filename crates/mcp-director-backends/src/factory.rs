use crate::http_client::HttpBackend;
use crate::http_post_backend::HttpPostBackend;
use crate::subprocess::SubprocessBackend;
use crate::traits::Backend;
use mcp_director_config::schema::ServerConfig;
use mcp_director_shared::error::{DirectorError, Result};
use std::sync::Arc;

pub async fn create_backend(name: &str, config: &ServerConfig) -> Result<Arc<dyn Backend>> {
    match config.transport.as_str() {
        "subprocess" => {
            let command = config.command.as_ref().ok_or_else(|| {
                DirectorError::Config(format!("Missing command for subprocess backend {}", name))
            })?;
            let args = config.args.clone().unwrap_or_default();

            let backend = Arc::new(SubprocessBackend::new(name, command, &args));
            backend.spawn().await?;
            Ok(backend)
        }
        "http" => {
            let url = config.url.as_ref().ok_or_else(|| {
                DirectorError::Config(format!("Missing url for http backend {}", name))
            })?;

            let headers = config.headers.clone();
            let backend = Arc::new(HttpPostBackend::new(name, url, headers));
            backend.initialize().await?;
            Ok(backend)
        }
        "http-sse" => {
            let url = config.url.as_ref().ok_or_else(|| {
                DirectorError::Config(format!("Missing url for http-sse backend {}", name))
            })?;

            let headers = config.headers.clone();
            let backend = Arc::new(HttpBackend::new(name, url, headers));
            backend.connect().await?;
            Ok(backend)
        }
        _ => Err(DirectorError::Config(format!(
            "Unknown transport {} for backend {}",
            config.transport, name
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_create_backend_errors() {
        // Unknown transport
        let config = ServerConfig {
            transport: "magic".to_string(),
            ..Default::default()
        };
        assert!(create_backend("test", &config).await.is_err());

        // Missing command for subprocess
        let config = ServerConfig {
            transport: "subprocess".to_string(),
            ..Default::default()
        };
        assert!(create_backend("test", &config).await.is_err());

        // Empty args are allowed for subprocess
        let config = ServerConfig {
            transport: "subprocess".to_string(),
            command: Some("cat".to_string()),
            ..Default::default()
        };
        let backend = create_backend("test", &config).await.unwrap();
        backend.shutdown().await.unwrap();

        // Missing url for http
        let config = ServerConfig {
            transport: "http".to_string(),
            ..Default::default()
        };
        assert!(create_backend("test", &config).await.is_err());
    }
}
