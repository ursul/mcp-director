use crate::traits::{Backend, BackendEventHandler};
use async_trait::async_trait;
use eventsource_stream::Eventsource;
use futures::StreamExt;
use mcp_director_shared::error::{DirectorError, Result};
use reqwest::Client;
use serde_json::{json, Value};
use parking_lot::RwLock;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Mutex, Notify};
use tokio::time::timeout;
use tracing::{info, warn};

const HTTP_BACKEND_CONNECT_TIMEOUT_SECS: u64 = 5;
const HTTP_BACKEND_REQUEST_TIMEOUT_SECS: u64 = 15;
const HTTP_BACKEND_POST_URL_WAIT_SECS: u64 = 5;

pub struct HttpBackend {
    name: String,
    sse_url: String,
    client: Client,
    post_url: Mutex<Option<String>>,
    post_url_notify: Notify,
    request_id: AtomicU64,
    headers: HashMap<String, String>,
    event_handler: Arc<RwLock<Option<Arc<dyn BackendEventHandler>>>>,
}

impl HttpBackend {
    pub fn new(name: &str, sse_url: &str, headers: HashMap<String, String>) -> Self {
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(HTTP_BACKEND_CONNECT_TIMEOUT_SECS))
            .build()
            .unwrap_or_else(|err| {
                warn!("Failed to build HTTP backend client with timeout: {}", err);
                Client::new()
            });
        Self {
            name: name.to_string(),
            sse_url: sse_url.to_string(),
            client,
            post_url: Mutex::new(None),
            post_url_notify: Notify::new(),
            request_id: AtomicU64::new(1),
            headers,
            event_handler: Arc::new(RwLock::new(None)),
        }
    }

    fn next_request_id(&self) -> u64 {
        self.request_id.fetch_add(1, Ordering::SeqCst)
    }

    async fn wait_for_post_url(&self) -> Result<String> {
        loop {
            if let Some(url) = self.post_url.lock().await.clone() {
                return Ok(url);
            }
            if timeout(
                Duration::from_secs(HTTP_BACKEND_POST_URL_WAIT_SECS),
                self.post_url_notify.notified(),
            )
            .await
            .is_err()
            {
                return Err(DirectorError::Backend(
                    "Not connected (no post endpoint)".into(),
                ));
            }
        }
    }

    pub async fn connect(&self) -> Result<()> {
        let mut request = self
            .client
            .get(&self.sse_url)
            .header("Accept", "text/event-stream");

        for (key, value) in &self.headers {
            request = request.header(key, value);
        }

        let mut response = request
            .send()
            .await?
            .bytes_stream()
            .eventsource();

        let mut post_endpoint: Option<String> = None;
        while let Some(event) = response.next().await {
            let event = event.map_err(|e| DirectorError::Backend(format!("SSE error: {}", e)))?;
            if event.event == "endpoint" {
                let mut url = event.data;
                if !url.starts_with("http") {
                    let base = reqwest::Url::parse(&self.sse_url)?;
                    let full_url = base
                        .join(&url)
                        .map_err(|e| DirectorError::Backend(format!("URL join error: {}", e)))?;
                    url = full_url.to_string();
                }
                info!("Backend {} post endpoint: {}", self.name, url);
                post_endpoint = Some(url.clone());
                *self.post_url.lock().await = Some(url);
                self.post_url_notify.notify_waiters();
                break;
            }
        }

        let post_endpoint = post_endpoint.ok_or_else(|| {
            DirectorError::Backend("Missing endpoint event from backend".into())
        })?;

        let name = self.name.clone();
        let handler = self.event_handler.read().clone();
        let client = self.client.clone();
        let headers = self.headers.clone();

        tokio::spawn(async move {
            let mut stream = response;
            while let Some(event) = stream.next().await {
                let event = match event {
                    Ok(evt) => evt,
                    Err(err) => {
                        warn!("SSE error from {}: {}", name, err);
                        continue;
                    }
                };
                if event.event == "endpoint" {
                    continue;
                }
                let message: Value = match serde_json::from_str(&event.data) {
                    Ok(value) => value,
                    Err(err) => {
                        warn!("Invalid SSE payload from {}: {}", name, err);
                        continue;
                    }
                };

                if let Some(id) = message.get("id").cloned() {
                    if message.get("result").is_some() || message.get("error").is_some() {
                        continue;
                    }

                    if let Some(method) = message.get("method").and_then(|v| v.as_str()) {
                        let params = message.get("params").cloned().unwrap_or(json!({}));
                        let response = if let Some(ref h) = handler {
                            match h
                                .handle_request(&name, id.clone(), method, params)
                                .await
                            {
                                Ok(result) => json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": result
                                }),
                                Err(err) => json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "error": {"code": -32603, "message": err.to_string()}
                                }),
                            }
                        } else {
                            json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "error": {"code": -32601, "message": "No client available"}
                            })
                        };

                        let mut request = client
                            .post(&post_endpoint)
                            .timeout(Duration::from_secs(HTTP_BACKEND_REQUEST_TIMEOUT_SECS))
                            .json(&response);
                        for (key, value) in &headers {
                            request = request.header(key, value);
                        }
                        if let Err(err) = request.send().await {
                            warn!("Failed to respond to backend request {}: {}", name, err);
                        }
                    }
                    continue;
                }

                if let Some(method) = message.get("method").and_then(|v| v.as_str()) {
                    let params = message.get("params").cloned().unwrap_or(json!({}));
                    if let Some(ref h) = handler {
                        h.handle_notification(&name, method, params).await;
                    }
                }
            }
        });

        Ok(())
    }

    async fn send_post(&self, payload: Value) -> Result<()> {
        let url = self.wait_for_post_url().await?;
        let mut request = self
            .client
            .post(&url)
            .timeout(Duration::from_secs(HTTP_BACKEND_REQUEST_TIMEOUT_SECS))
            .json(&payload);

        for (key, value) in &self.headers {
            request = request.header(key, value);
        }

        request.send().await?.error_for_status()?;
        Ok(())
    }
}

#[async_trait]
impl Backend for HttpBackend {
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

        let response = self.send_request("initialize", params).await?;
        self.send_notification("notifications/initialized", json!({}))
            .await?;
        Ok(response)
    }

    async fn send_request(&self, method: &str, params: Value) -> Result<Value> {
        let request_body = json!({
            "jsonrpc": "2.0",
            "id": self.next_request_id(),
            "method": method,
            "params": params
        });

        let url = self.wait_for_post_url().await?;
        let mut request = self
            .client
            .post(&url)
            .timeout(Duration::from_secs(HTTP_BACKEND_REQUEST_TIMEOUT_SECS))
            .json(&request_body);

        for (key, value) in &self.headers {
            request = request.header(key, value);
        }

        let response = request.send().await?;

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
        self.send_post(notification).await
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
        self.send_post(payload).await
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
        let post_url_guard = self.post_url.lock().await;
        post_url_guard.is_some()
    }

    fn set_event_handler(&self, handler: Option<Arc<dyn BackendEventHandler>>) {
        let mut guard = self.event_handler.write();
        *guard = handler;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        extract::State,
        http::StatusCode,
        response::{sse::Event, Sse},
        routing::{get, post},
        Json, Router,
    };
    use futures::stream;
    use std::convert::Infallible;
    use std::sync::atomic::AtomicUsize;
    use tokio::net::TcpListener;

    // ===================
    // Basic Constructor Tests
    // ===================

    #[test]
    fn test_new_creates_backend() {
        let backend = HttpBackend::new("test-backend", "http://localhost:8080/sse", HashMap::new());
        assert_eq!(backend.name, "test-backend");
        assert_eq!(backend.sse_url, "http://localhost:8080/sse");
    }

    #[test]
    fn test_new_with_headers() {
        let mut headers = HashMap::new();
        headers.insert("Authorization".to_string(), "Bearer token123".to_string());
        headers.insert("X-Custom".to_string(), "value".to_string());

        let backend = HttpBackend::new("test", "http://localhost/sse", headers);

        assert_eq!(backend.headers.len(), 2);
        assert_eq!(
            backend.headers.get("Authorization"),
            Some(&"Bearer token123".to_string())
        );
    }

    #[test]
    fn test_new_empty_headers() {
        let backend = HttpBackend::new("test", "http://localhost/sse", HashMap::new());
        assert!(backend.headers.is_empty());
    }

    // ===================
    // Name Tests
    // ===================

    #[test]
    fn test_name_returns_correct_value() {
        let backend = HttpBackend::new("my-backend", "http://localhost/sse", HashMap::new());
        assert_eq!(backend.name(), "my-backend");
    }

    #[test]
    fn test_name_with_special_characters() {
        let backend = HttpBackend::new("backend-with-dashes_and_underscores", "http://localhost/sse", HashMap::new());
        assert_eq!(backend.name(), "backend-with-dashes_and_underscores");
    }

    // ===================
    // Request ID Tests
    // ===================

    #[test]
    fn test_request_id_starts_at_one() {
        let backend = HttpBackend::new("test", "http://localhost/sse", HashMap::new());
        assert_eq!(backend.next_request_id(), 1);
    }

    #[test]
    fn test_request_id_increments() {
        let backend = HttpBackend::new("test", "http://localhost/sse", HashMap::new());

        assert_eq!(backend.next_request_id(), 1);
        assert_eq!(backend.next_request_id(), 2);
        assert_eq!(backend.next_request_id(), 3);
    }

    #[test]
    fn test_request_id_concurrent() {
        use std::thread;

        let backend = Arc::new(HttpBackend::new("test", "http://localhost/sse", HashMap::new()));
        let mut handles = vec![];

        for _ in 0..10 {
            let backend_clone = backend.clone();
            handles.push(thread::spawn(move || {
                backend_clone.next_request_id()
            }));
        }

        let mut ids: Vec<u64> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        ids.sort();

        // All IDs should be unique and in range 1-10
        ids.dedup();
        assert_eq!(ids.len(), 10);
    }

    // ===================
    // Health Check Tests
    // ===================

    #[tokio::test]
    async fn test_is_healthy_false_initially() {
        let backend = HttpBackend::new("test", "http://localhost/sse", HashMap::new());
        assert!(!backend.is_healthy().await);
    }

    #[tokio::test]
    async fn test_is_healthy_true_after_post_url_set() {
        let backend = HttpBackend::new("test", "http://localhost/sse", HashMap::new());

        // Manually set post_url
        *backend.post_url.lock().await = Some("http://localhost/post".to_string());

        assert!(backend.is_healthy().await);
    }

    // ===================
    // Shutdown Tests
    // ===================

    #[tokio::test]
    async fn test_shutdown_returns_ok() {
        let backend = HttpBackend::new("test", "http://localhost/sse", HashMap::new());
        let result = backend.shutdown().await;
        assert!(result.is_ok());
    }

    // ===================
    // Event Handler Tests
    // ===================

    struct MockEventHandler;

    #[async_trait]
    impl BackendEventHandler for MockEventHandler {
        async fn handle_notification(&self, _backend: &str, _method: &str, _params: Value) {}
        async fn handle_request(
            &self,
            _backend: &str,
            _id: Value,
            _method: &str,
            _params: Value,
        ) -> Result<Value> {
            Ok(json!({"handled": true}))
        }
    }

    #[test]
    fn test_set_event_handler() {
        let backend = HttpBackend::new("test", "http://localhost/sse", HashMap::new());

        let handler: Arc<dyn BackendEventHandler> = Arc::new(MockEventHandler);
        backend.set_event_handler(Some(handler));

        let guard = backend.event_handler.read();
        assert!(guard.is_some());
    }

    #[test]
    fn test_set_event_handler_none() {
        let backend = HttpBackend::new("test", "http://localhost/sse", HashMap::new());

        // Set handler
        let handler: Arc<dyn BackendEventHandler> = Arc::new(MockEventHandler);
        backend.set_event_handler(Some(handler));

        // Clear handler
        backend.set_event_handler(None);

        let guard = backend.event_handler.read();
        assert!(guard.is_none());
    }

    // ===================
    // Wait for Post URL Tests
    // ===================

    #[tokio::test]
    async fn test_wait_for_post_url_returns_immediately_if_set() {
        let backend = HttpBackend::new("test", "http://localhost/sse", HashMap::new());
        *backend.post_url.lock().await = Some("http://localhost/post".to_string());

        let result = backend.wait_for_post_url().await;
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), "http://localhost/post");
    }

    #[tokio::test]
    async fn test_wait_for_post_url_times_out() {
        let backend = HttpBackend::new("test", "http://localhost/sse", HashMap::new());

        // Should timeout after HTTP_BACKEND_POST_URL_WAIT_SECS
        let start = std::time::Instant::now();
        let result = backend.wait_for_post_url().await;
        let elapsed = start.elapsed();

        assert!(result.is_err());
        assert!(elapsed.as_secs() >= HTTP_BACKEND_POST_URL_WAIT_SECS - 1);

        if let Err(DirectorError::Backend(msg)) = result {
            assert!(msg.contains("Not connected"));
        } else {
            panic!("Expected Backend error");
        }
    }

    #[tokio::test]
    async fn test_wait_for_post_url_notified() {
        let backend = Arc::new(HttpBackend::new("test", "http://localhost/sse", HashMap::new()));
        let backend_clone = backend.clone();

        // Spawn task to set post_url after delay
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(100)).await;
            *backend_clone.post_url.lock().await = Some("http://localhost/post".to_string());
            backend_clone.post_url_notify.notify_waiters();
        });

        let result = backend.wait_for_post_url().await;
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), "http://localhost/post");
    }

    // ===================
    // Integration Tests with Mock Server
    // ===================

    #[derive(Clone)]
    struct MockServerState {
        request_count: Arc<AtomicUsize>,
        last_request: Arc<Mutex<Option<Value>>>,
    }

    async fn create_mock_sse_server() -> (String, MockServerState) {
        let state = MockServerState {
            request_count: Arc::new(AtomicUsize::new(0)),
            last_request: Arc::new(Mutex::new(None)),
        };

        let state_clone = state.clone();

        let app = Router::new()
            .route("/sse", get(sse_handler))
            .route("/mcp", post(mcp_handler))
            .with_state(state_clone);

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        // Give server time to start
        tokio::time::sleep(Duration::from_millis(50)).await;

        (format!("http://{}", addr), state)
    }

    async fn sse_handler() -> Sse<impl futures::Stream<Item = std::result::Result<Event, Infallible>>> {
        let stream = stream::once(async {
            Ok(Event::default().event("endpoint").data("/mcp"))
        });
        Sse::new(stream)
    }

    async fn mcp_handler(
        State(state): State<MockServerState>,
        Json(body): Json<Value>,
    ) -> (StatusCode, Json<Value>) {
        state.request_count.fetch_add(1, Ordering::SeqCst);
        *state.last_request.lock().await = Some(body.clone());

        // Echo back a proper JSON-RPC response
        let id = body.get("id").cloned().unwrap_or(json!(null));
        let response = json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {"status": "ok"}
        });

        (StatusCode::OK, Json(response))
    }

    #[tokio::test]
    async fn test_connect_to_sse_server() {
        let (base_url, _state) = create_mock_sse_server().await;
        let backend = HttpBackend::new("test", &format!("{}/sse", base_url), HashMap::new());

        let result = backend.connect().await;
        assert!(result.is_ok());

        // After connect, should be healthy
        assert!(backend.is_healthy().await);
    }

    #[tokio::test]
    async fn test_connect_sets_post_url() {
        let (base_url, _state) = create_mock_sse_server().await;
        let backend = HttpBackend::new("test", &format!("{}/sse", base_url), HashMap::new());

        backend.connect().await.unwrap();

        let post_url = backend.post_url.lock().await.clone();
        assert!(post_url.is_some());
        assert!(post_url.unwrap().contains("/mcp"));
    }

    #[tokio::test]
    async fn test_send_request_after_connect() {
        let (base_url, state) = create_mock_sse_server().await;
        let backend = HttpBackend::new("test", &format!("{}/sse", base_url), HashMap::new());

        backend.connect().await.unwrap();

        let result = backend.send_request("test/method", json!({"param": "value"})).await;
        assert!(result.is_ok());

        // Verify server received request
        assert!(state.request_count.load(Ordering::SeqCst) >= 1);
    }

    #[tokio::test]
    async fn test_send_request_returns_result() {
        let (base_url, _state) = create_mock_sse_server().await;
        let backend = HttpBackend::new("test", &format!("{}/sse", base_url), HashMap::new());

        backend.connect().await.unwrap();

        let result = backend.send_request("test/method", json!({})).await.unwrap();
        assert_eq!(result.get("status"), Some(&json!("ok")));
    }

    #[tokio::test]
    async fn test_send_notification_after_connect() {
        let (base_url, state) = create_mock_sse_server().await;
        let backend = HttpBackend::new("test", &format!("{}/sse", base_url), HashMap::new());

        backend.connect().await.unwrap();

        let result = backend.send_notification("notifications/test", json!({"data": 123})).await;
        assert!(result.is_ok());

        // Verify server received notification
        let last_req = state.last_request.lock().await.clone();
        assert!(last_req.is_some());
        assert_eq!(last_req.as_ref().unwrap().get("method"), Some(&json!("notifications/test")));
    }

    #[tokio::test]
    async fn test_send_response_success() {
        let (base_url, state) = create_mock_sse_server().await;
        let backend = HttpBackend::new("test", &format!("{}/sse", base_url), HashMap::new());

        backend.connect().await.unwrap();

        let result = backend.send_response(json!(1), json!({"data": "test"}), None).await;
        assert!(result.is_ok());

        let last_req = state.last_request.lock().await.clone().unwrap();
        assert_eq!(last_req.get("id"), Some(&json!(1)));
        assert!(last_req.get("result").is_some());
    }

    #[tokio::test]
    async fn test_send_response_error() {
        let (base_url, state) = create_mock_sse_server().await;
        let backend = HttpBackend::new("test", &format!("{}/sse", base_url), HashMap::new());

        backend.connect().await.unwrap();

        let error = json!({"code": -32600, "message": "Invalid request"});
        let result = backend.send_response(json!(2), json!(null), Some(error.clone())).await;
        assert!(result.is_ok());

        let last_req = state.last_request.lock().await.clone().unwrap();
        assert_eq!(last_req.get("id"), Some(&json!(2)));
        assert_eq!(last_req.get("error"), Some(&error));
    }

    #[tokio::test]
    async fn test_cancel_request() {
        let (base_url, state) = create_mock_sse_server().await;
        let backend = HttpBackend::new("test", &format!("{}/sse", base_url), HashMap::new());

        backend.connect().await.unwrap();

        let result = backend.cancel_request("req-123", Some("user cancelled")).await;
        assert!(result.is_ok());

        let last_req = state.last_request.lock().await.clone().unwrap();
        assert_eq!(last_req.get("method"), Some(&json!("notifications/cancelled")));
        let params = last_req.get("params").unwrap();
        assert_eq!(params.get("requestId"), Some(&json!("req-123")));
        assert_eq!(params.get("reason"), Some(&json!("user cancelled")));
    }

    #[tokio::test]
    async fn test_headers_sent_with_requests() {
        // Create server that checks headers
        let header_received = Arc::new(Mutex::new(false));
        let header_received_clone = header_received.clone();

        let app = Router::new()
            .route("/sse", get(sse_handler))
            .route("/mcp", post(move |headers: axum::http::HeaderMap, Json(body): Json<Value>| {
                let hr = header_received_clone.clone();
                async move {
                    if headers.get("X-Custom-Header").map(|v| v.to_str().ok()) == Some(Some("custom-value")) {
                        *hr.lock().await = true;
                    }
                    let id = body.get("id").cloned().unwrap_or(json!(null));
                    Json(json!({"jsonrpc": "2.0", "id": id, "result": {}}))
                }
            }));

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        tokio::time::sleep(Duration::from_millis(50)).await;

        let mut headers = HashMap::new();
        headers.insert("X-Custom-Header".to_string(), "custom-value".to_string());

        let backend = HttpBackend::new("test", &format!("http://{}/sse", addr), headers);
        backend.connect().await.unwrap();
        backend.send_request("test", json!({})).await.unwrap();

        assert!(*header_received.lock().await);
    }

    #[tokio::test]
    async fn test_connect_fails_on_invalid_url() {
        let backend = HttpBackend::new("test", "http://127.0.0.1:1/invalid", HashMap::new());

        let result = backend.connect().await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_send_request_without_connect_times_out() {
        let backend = HttpBackend::new("test", "http://localhost/sse", HashMap::new());

        let start = std::time::Instant::now();
        let result = backend.send_request("test", json!({})).await;
        let elapsed = start.elapsed();

        assert!(result.is_err());
        // Should timeout waiting for post_url
        assert!(elapsed.as_secs() >= HTTP_BACKEND_POST_URL_WAIT_SECS - 1);
    }

    // ===================
    // Initialize Tests
    // ===================

    #[tokio::test]
    async fn test_initialize_sends_correct_payload() {
        let (base_url, state) = create_mock_sse_server().await;
        let backend = HttpBackend::new("test", &format!("{}/sse", base_url), HashMap::new());

        backend.connect().await.unwrap();
        backend.initialize().await.unwrap();

        // Should have received at least 2 requests (initialize + notifications/initialized)
        assert!(state.request_count.load(Ordering::SeqCst) >= 2);
    }

    // ===================
    // Error Response Tests
    // ===================

    async fn create_error_mock_server() -> String {
        let app = Router::new()
            .route("/sse", get(sse_handler))
            .route("/mcp", post(|| async {
                Json(json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "error": {"code": -32600, "message": "Test error"}
                }))
            }));

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        tokio::time::sleep(Duration::from_millis(50)).await;

        format!("http://{}", addr)
    }

    #[tokio::test]
    async fn test_send_request_returns_error_from_server() {
        let base_url = create_error_mock_server().await;
        let backend = HttpBackend::new("test", &format!("{}/sse", base_url), HashMap::new());

        backend.connect().await.unwrap();

        let result = backend.send_request("test", json!({})).await;
        assert!(result.is_err());

        if let Err(DirectorError::Backend(msg)) = result {
            assert!(msg.contains("Test error") || msg.contains("-32600"));
        } else {
            panic!("Expected Backend error");
        }
    }
}
