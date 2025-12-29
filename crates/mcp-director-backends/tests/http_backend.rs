use axum::{
    extract::State,
    response::sse::{Event, Sse},
    routing::{get, post},
    Json, Router,
};
use futures::StreamExt;
use mcp_director_backends::factory::create_backend;
use mcp_director_backends::http_client::HttpBackend;
use mcp_director_backends::traits::{Backend, BackendEventHandler};
use mcp_director_config::schema::ServerConfig;
use mcp_director_shared::error::{DirectorError, Result};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot, Mutex};
use tokio_stream::wrappers::UnboundedReceiverStream;

struct TestState {
    receiver: Mutex<Option<mpsc::UnboundedReceiver<Event>>>,
    requests: Arc<Mutex<Vec<Value>>>,
}

struct TestServer {
    addr: SocketAddr,
    sender: mpsc::UnboundedSender<Event>,
    requests: Arc<Mutex<Vec<Value>>>,
    shutdown: oneshot::Sender<()>,
}

async fn spawn_test_server() -> TestServer {
    let (tx, rx) = mpsc::unbounded_channel();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let state = Arc::new(TestState {
        receiver: Mutex::new(Some(rx)),
        requests: requests.clone(),
    });

    async fn sse_handler(
        State(state): State<Arc<TestState>>,
    ) -> Sse<impl futures::Stream<Item = std::result::Result<Event, Infallible>>> {
        let receiver = state.receiver.lock().await.take().expect("single client");
        let stream = UnboundedReceiverStream::new(receiver).map(Ok);
        Sse::new(stream)
    }

    async fn post_handler(
        State(state): State<Arc<TestState>>,
        Json(payload): Json<Value>,
    ) -> Json<Value> {
        state.requests.lock().await.push(payload.clone());
        if let Some(method) = payload.get("method").and_then(|v| v.as_str()) {
            if method == "fail" {
                return Json(json!({
                    "error": { "code": -32603, "message": "boom" }
                }));
            }
            return Json(json!({ "result": { "ok": true } }));
        }
        Json(json!({ "result": { "ok": true } }))
    }

    let app = Router::new()
        .route("/sse", get(sse_handler))
        .route("/mcp", post(post_handler))
        .with_state(state);

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (shutdown, rx) = oneshot::channel();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app)
            .with_graceful_shutdown(async {
                let _ = rx.await;
            })
            .await;
    });

    TestServer {
        addr,
        sender: tx,
        requests,
        shutdown,
    }
}

struct MockHandler {
    notifications: Arc<Mutex<Vec<String>>>,
}

#[async_trait::async_trait]
impl BackendEventHandler for MockHandler {
    async fn handle_notification(&self, _backend: &str, method: &str, _params: Value) {
        self.notifications.lock().await.push(method.to_string());
    }

    async fn handle_request(
        &self,
        _backend: &str,
        _id: Value,
        method: &str,
        _params: Value,
    ) -> Result<Value> {
        if method == "err" {
            Err(DirectorError::Backend("handler error".into()))
        } else {
            Ok(json!({ "handled": method }))
        }
    }
}

#[tokio::test]
async fn test_http_backend_connect_and_requests() {
    let server = spawn_test_server().await;
    let sse_url = format!("http://{}/sse", server.addr);
    let mut headers = HashMap::new();
    headers.insert("X-Test".to_string(), "1".to_string());

    let backend = HttpBackend::new("test", &sse_url, headers);
    assert!(!backend.is_healthy().await);

    let notifications = Arc::new(Mutex::new(Vec::new()));
    backend.set_event_handler(Some(Arc::new(MockHandler {
        notifications: notifications.clone(),
    })));

    let sender = server.sender.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        let _ = sender.send(Event::default().event("endpoint").data("/mcp"));
    });
    backend.connect().await.unwrap();

    server
        .sender
        .send(Event::default().event("endpoint").data("/mcp"))
        .unwrap();
    server
        .sender
        .send(Event::default().data("not json"))
        .unwrap();
    server
        .sender
        .send(Event::default().data("{\"id\":1,\"result\":{}}"))
        .unwrap();
    server
        .sender
        .send(Event::default().data("{\"id\":2,\"method\":\"ok\",\"params\":{}}"))
        .unwrap();
    server
        .sender
        .send(Event::default().data("{\"id\":3,\"method\":\"err\",\"params\":{}}"))
        .unwrap();
    server
        .sender
        .send(Event::default().data("{\"method\":\"notify\",\"params\":{}}"))
        .unwrap();

    backend.send_request("ping", json!({})).await.unwrap();
    assert!(backend.send_request("fail", json!({})).await.is_err());
    backend
        .send_notification("notify", json!({ "n": 1 }))
        .await
        .unwrap();
    backend
        .send_response(json!(1), json!({"ok": true}), None)
        .await
        .unwrap();
    backend.cancel_request("1", Some("reason")).await.unwrap();
    backend.initialize().await.unwrap();
    assert!(backend.is_healthy().await);

    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let received = server.requests.lock().await.clone();
    assert!(!received.is_empty());
    assert!(notifications.lock().await.contains(&"notify".to_string()));

    let _ = server.shutdown.send(());
}

#[tokio::test]
async fn test_http_backend_missing_endpoint() {
    let TestServer {
        addr,
        sender,
        shutdown,
        ..
    } = spawn_test_server().await;
    let sse_url = format!("http://{}/sse", addr);
    let backend = HttpBackend::new("test", &sse_url, HashMap::new());
    drop(sender);

    let result = backend.connect().await;
    assert!(result.is_err());

    let _ = shutdown.send(());
}

#[tokio::test]
async fn test_http_backend_no_handler() {
    let server = spawn_test_server().await;
    let sse_url = format!("http://{}/sse", server.addr);
    let backend = HttpBackend::new("test", &sse_url, HashMap::new());

    let sender = server.sender.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        let _ = sender.send(Event::default().event("endpoint").data("/mcp"));
    });
    backend.connect().await.unwrap();

    server
        .sender
        .send(Event::default().data("{\"id\":10,\"method\":\"ok\",\"params\":{}}"))
        .unwrap();

    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let received = server.requests.lock().await.clone();
    assert!(received.iter().any(|entry| {
        entry
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(|m| m.as_str())
            .unwrap_or_default()
            .contains("No client available")
    }));

    let _ = server.shutdown.send(());
}

#[tokio::test]
async fn test_factory_http_variants() {
    let server = spawn_test_server().await;
    let http_url = format!("http://{}/mcp", server.addr);
    let sse_url = format!("http://{}/sse", server.addr);

    let http_config = ServerConfig {
        transport: "http".to_string(),
        url: Some(http_url),
        ..Default::default()
    };
    let backend = create_backend("http", &http_config).await.unwrap();
    backend.shutdown().await.unwrap();

    let sender = server.sender.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        let _ = sender.send(Event::default().event("endpoint").data("/mcp"));
    });
    let sse_config = ServerConfig {
        transport: "http-sse".to_string(),
        url: Some(sse_url),
        ..Default::default()
    };
    let backend = create_backend("http-sse", &sse_config).await.unwrap();
    backend.shutdown().await.unwrap();

    let _ = server.shutdown.send(());
}

#[tokio::test]
async fn test_http_backend_not_connected_errors() {
    let backend = HttpBackend::new("test", "http://127.0.0.1:1/sse", HashMap::new());
    assert!(backend.send_request("ping", json!({})).await.is_err());
    assert!(backend.send_notification("notify", json!({})).await.is_err());
}
