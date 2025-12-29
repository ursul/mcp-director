use crate::traits::{Backend, BackendEventHandler};
use async_trait::async_trait;
use mcp_director_shared::error::{DirectorError, Result};
use reqwest::Client;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tracing::warn;

/// Timeout for HTTP POST requests (30 seconds)
const HTTP_POST_REQUEST_TIMEOUT_SECS: u64 = 30;
/// Timeout for establishing HTTP connections (5 seconds)
const HTTP_POST_CONNECT_TIMEOUT_SECS: u64 = 5;

pub struct HttpPostBackend {
    name: String,
    url: String,
    client: Client,
    request_id: AtomicU64,
    headers: HashMap<String, String>,
}

impl HttpPostBackend {
    pub fn new(name: &str, url: &str, headers: HashMap<String, String>) -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(HTTP_POST_REQUEST_TIMEOUT_SECS))
            .connect_timeout(Duration::from_secs(HTTP_POST_CONNECT_TIMEOUT_SECS))
            .build()
            .unwrap_or_else(|_| Client::new());

        Self {
            name: name.to_string(),
            url: url.to_string(),
            client,
            request_id: AtomicU64::new(1),
            headers,
        }
    }

    fn next_request_id(&self) -> u64 {
        self.request_id.fetch_add(1, Ordering::SeqCst)
    }
}

#[async_trait]
impl Backend for HttpPostBackend {
    fn name(&self) -> &str {
        &self.name
    }

    async fn initialize(&self) -> Result<Value> {
        let params = json!({
            "protocolVersion": "2025-11-25",
            "capabilities": {},
            "clientInfo": {
                "name": "mcp-director",
                "version": "0.1.0"
            }
        });

        self.send_request("initialize", params).await
    }

    async fn send_request(&self, method: &str, params: Value) -> Result<Value> {
        let request_body = json!({
            "jsonrpc": "2.0",
            "id": self.next_request_id(),
            "method": method,
            "params": params
        });

        let mut request = self.client
            .post(&self.url)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .json(&request_body);

        // Add custom headers
        for (key, value) in &self.headers {
            request = request.header(key, value);
        }

        let response = request.send().await?;

        if !response.status().is_success() {
            return Err(DirectorError::Backend(format!(
                "HTTP error: status {}",
                response.status()
            )));
        }

        let resp_val: Value = response.json().await?;

        if let Some(result) = resp_val.get("result") {
            return Ok(result.clone());
        }
        if let Some(error) = resp_val.get("error") {
            return Err(DirectorError::Backend(format!(
                "Error from backend: {}",
                error
            )));
        }

        Ok(resp_val)
    }

    async fn send_notification(&self, method: &str, params: Value) -> Result<()> {
        let notification = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params
        });

        let mut request = self
            .client
            .post(&self.url)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .json(&notification);

        for (key, value) in &self.headers {
            request = request.header(key, value);
        }

        request.send().await?.error_for_status()?;
        Ok(())
    }

    async fn send_response(
        &self,
        id: Value,
        result: Value,
        error: Option<Value>,
    ) -> Result<()> {
        let payload = if let Some(error) = error {
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": error
            })
        } else {
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": result
            })
        };

        let mut request = self
            .client
            .post(&self.url)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .json(&payload);

        for (key, value) in &self.headers {
            request = request.header(key, value);
        }

        request.send().await?.error_for_status()?;
        Ok(())
    }

    async fn cancel_request(&self, request_id: &str, reason: Option<&str>) -> Result<()> {
        let params = json!({
            "requestId": request_id,
            "reason": reason
        });
        self.send_notification("notifications/cancelled", params)
            .await
    }

    async fn shutdown(&self) -> Result<()> {
        Ok(())
    }

    async fn is_healthy(&self) -> bool {
        match self.send_request("tools/list", json!({})).await {
            Ok(_) => true,
            Err(err) => {
                warn!("Health check failed for {}: {}", self.name, err);
                false
            }
        }
    }

    fn set_event_handler(&self, _handler: Option<Arc<dyn BackendEventHandler>>) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::Bytes,
        extract::State,
        http::{HeaderMap, StatusCode},
        routing::post,
        Json, Router as AxumRouter,
    };
    use std::collections::HashMap;
    use std::sync::Arc;
    use tokio::net::TcpListener;
    use tokio::sync::{Mutex, oneshot};

    async fn spawn_test_server(
        app: AxumRouter,
    ) -> (String, oneshot::Sender<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = oneshot::channel();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async {
                    let _ = rx.await;
                })
                .await;
        });
        (format!("http://{}", addr), tx)
    }

    #[tokio::test]
    async fn test_send_request_success_with_headers() {
        let captured = Arc::new(Mutex::new(None));
        let captured_clone = captured.clone();
        let app = AxumRouter::new().route(
            "/",
            post(
                move |State(captured): State<Arc<Mutex<Option<(HeaderMap, Value)>>>>,
                      headers: HeaderMap,
                      body: Bytes| async move {
                    let value: Value = serde_json::from_slice(&body).unwrap();
                    *captured.lock().await = Some((headers, value));
                    Json(json!({ "result": { "ok": true } }))
                },
            ),
        )
        .with_state(captured_clone);
        let (base_url, shutdown) = spawn_test_server(app).await;

        let mut headers = HashMap::new();
        headers.insert("X-Test".to_string(), "value".to_string());
        let backend = HttpPostBackend::new("test", &base_url, headers);
        let result = backend.send_request("tools/list", json!({})).await.unwrap();
        assert_eq!(result["ok"], true);

        let captured = captured.lock().await.take().unwrap();
        assert_eq!(captured.1["method"], "tools/list");
        assert_eq!(
            captured
                .0
                .get("x-test")
                .and_then(|value| value.to_str().ok()),
            Some("value")
        );

        let _ = shutdown.send(());
    }

    #[tokio::test]
    async fn test_send_request_error_payload() {
        let app = AxumRouter::new().route(
            "/",
            post(|| async {
                Json(json!({
                    "error": { "code": -1, "message": "boom" }
                }))
            }),
        );
        let (base_url, shutdown) = spawn_test_server(app).await;

        let backend = HttpPostBackend::new("test", &base_url, HashMap::new());
        let err = backend
            .send_request("tools/list", json!({}))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("Error from backend"));

        let _ = shutdown.send(());
    }

    #[tokio::test]
    async fn test_send_request_non_success_status() {
        let app = AxumRouter::new().route(
            "/",
            post(|| async {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "status": "error" })),
                )
            }),
        );
        let (base_url, shutdown) = spawn_test_server(app).await;

        let backend = HttpPostBackend::new("test", &base_url, HashMap::new());
        let err = backend
            .send_request("tools/list", json!({}))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("HTTP error"));

        let _ = shutdown.send(());
    }

    #[tokio::test]
    async fn test_send_notification_payload() {
        let captured = Arc::new(Mutex::new(None));
        let captured_clone = captured.clone();
        let app = AxumRouter::new().route(
            "/",
            post(
                move |State(captured): State<Arc<Mutex<Option<Value>>>>,
                      body: Bytes| async move {
                    let value: Value = serde_json::from_slice(&body).unwrap();
                    *captured.lock().await = Some(value);
                    StatusCode::OK
                },
            ),
        )
        .with_state(captured_clone);
        let (base_url, shutdown) = spawn_test_server(app).await;

        let backend = HttpPostBackend::new("test", &base_url, HashMap::new());
        backend
            .send_notification("notifications/test", json!({"x": 1}))
            .await
            .unwrap();

        let payload = captured.lock().await.take().unwrap();
        assert_eq!(payload["method"], "notifications/test");
        assert!(payload.get("id").is_none());

        let _ = shutdown.send(());
    }
}
