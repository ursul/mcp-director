use crate::traits::{Backend, BackendEventHandler};
use async_trait::async_trait;
use dashmap::DashMap;
use mcp_director_shared::error::{DirectorError, Result};
use parking_lot::RwLock;
use serde_json::{json, Value};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{oneshot, Mutex};
use tokio::time::{timeout, Duration};
use tracing::{debug, info, warn};

pub struct SubprocessBackend {
    name: String,
    command: String,
    args: Vec<String>,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    child: Mutex<Option<Child>>,
    request_id: AtomicU64,
    pending: Arc<DashMap<u64, oneshot::Sender<Result<Value>>>>,
    event_handler: Arc<RwLock<Option<Arc<dyn BackendEventHandler>>>>,
}

const REQUEST_TIMEOUT_SECS: u64 = 30;
const SHUTDOWN_TIMEOUT_SECS: u64 = 5;

impl SubprocessBackend {
    fn next_request_id(&self) -> u64 {
        self.request_id.fetch_add(1, Ordering::SeqCst)
    }

    pub fn new(name: &str, command: &str, args: &[String]) -> Self {
        Self {
            name: name.to_string(),
            command: command.to_string(),
            args: args.to_vec(),
            stdin: Arc::new(Mutex::new(None)),
            child: Mutex::new(None),
            request_id: AtomicU64::new(1),
            pending: Arc::new(DashMap::new()),
            event_handler: Arc::new(RwLock::new(None)),
        }
    }

    pub async fn spawn(&self) -> Result<()> {
        let mut child = Command::new(&self.command)
            .args(&self.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| DirectorError::Backend("Failed to open stdin".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| DirectorError::Backend("Failed to open stdout".into()))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| DirectorError::Backend("Failed to open stderr".into()))?;

        let stdin_handle = self.stdin.clone();
        *stdin_handle.lock().await = Some(stdin);

        let name = self.name.clone();
        let pending = self.pending.clone();
        let handler = self.event_handler.read().clone();
        let stdin_for_reader = stdin_handle.clone();

        let name_for_stderr = name.clone();
        tokio::spawn(async move {
            let mut stderr_reader = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = stderr_reader.next_line().await {
                debug!("[{} stderr] {}", name_for_stderr, line);
            }
        });

        tokio::spawn(async move {
            let mut reader = BufReader::new(stdout).lines();
            loop {
                let line = match reader.next_line().await {
                    Ok(Some(line)) => line,
                    Ok(None) => {
                        warn!("Backend {} closed stdout", name);
                        let keys: Vec<u64> = pending.iter().map(|entry| *entry.key()).collect();
                        for key in keys {
                            if let Some((_, sender)) = pending.remove(&key) {
                                let _ = sender.send(Err(DirectorError::Backend(
                                    "Backend process closed".into(),
                                )));
                            }
                        }
                        break;
                    }
                    Err(err) => {
                        warn!("Failed to read backend output from {}: {}", name, err);
                        break;
                    }
                };
                debug!("<- [{}]: {}", name, line);
                let message: Value = match serde_json::from_str(&line) {
                    Ok(value) => value,
                    Err(err) => {
                        warn!("Failed to parse backend message from {}: {}", name, err);
                        continue;
                    }
                };

                if let Some(id) = message.get("id").cloned() {
                    if message.get("result").is_some() || message.get("error").is_some() {
                        if let Some(id_num) = id.as_u64() {
                            if let Some((_, sender)) = pending.remove(&id_num) {
                                if let Some(error) = message.get("error") {
                                    let err_msg = error.to_string();
                                    let _ = sender
                                        .send(Err(DirectorError::Backend(err_msg)));
                                } else if let Some(result) = message.get("result") {
                                    let _ = sender.send(Ok(result.clone()));
                                } else {
                                    let _ = sender.send(Ok(message.clone()));
                                }
                            }
                        }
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

                        if let Err(err) = send_raw(stdin_for_reader.clone(), response).await {
                            warn!("Failed to send backend response: {}", err);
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

        *self.child.lock().await = Some(child);

        info!("Spawned backend: {}", self.name);
        Ok(())
    }

    async fn send_raw(&self, payload: Value) -> Result<()> {
        send_raw(self.stdin.clone(), payload).await
    }
}

async fn send_raw(stdin: Arc<Mutex<Option<ChildStdin>>>, payload: Value) -> Result<()> {
    let mut stdin_guard = stdin.lock().await;
    let stdin = stdin_guard
        .as_mut()
        .ok_or_else(|| DirectorError::Backend("Not connected".into()))?;

    let payload_str = serde_json::to_string(&payload)?;
    stdin.write_all(payload_str.as_bytes()).await?;
    stdin.write_all(b"\n").await?;
    stdin.flush().await?;

    Ok(())
}

#[async_trait]
impl Backend for SubprocessBackend {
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
        debug!("Initialize response from {}: {}", self.name, response);

        self.send_notification("notifications/initialized", json!({}))
            .await?;
        Ok(response)
    }

    async fn send_request(&self, method: &str, params: Value) -> Result<Value> {
        let id = self.next_request_id();
        let (tx, rx) = oneshot::channel();
        self.pending.insert(id, tx);

        let request = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        });

        if let Err(err) = self.send_raw(request).await {
            self.pending.remove(&id);
            return Err(err);
        }

        match timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS), rx).await {
            Ok(Ok(Ok(result))) => Ok(result),
            Ok(Ok(Err(err))) => Err(err),
            Ok(Err(_)) => {
                self.pending.remove(&id);
                Err(DirectorError::Backend("Response channel closed".into()))
            }
            Err(_) => {
                self.pending.remove(&id);
                Err(DirectorError::Backend("Request timed out".into()))
            }
        }
    }

    async fn send_notification(&self, method: &str, params: Value) -> Result<()> {
        let notification = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params
        });

        self.send_raw(notification).await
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

        self.send_raw(payload).await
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
        let mut child_guard = self.child.lock().await;
        if let Some(mut child) = child_guard.take() {
            #[cfg(unix)]
            {
                if let Some(pid) = child.id() {
                    // Try SIGTERM first to allow graceful shutdown.
                    unsafe {
                        libc::kill(pid as i32, libc::SIGTERM);
                    }
                }
                match timeout(Duration::from_secs(SHUTDOWN_TIMEOUT_SECS), child.wait()).await {
                    Ok(Ok(_)) => {}
                    Ok(Err(err)) => {
                        return Err(DirectorError::Backend(format!(
                            "Failed to wait for subprocess shutdown: {}",
                            err
                        )));
                    }
                    Err(_) => {
                        child.kill().await?;
                        let _ = child.wait().await;
                    }
                }
            }
            #[cfg(not(unix))]
            {
                child.kill().await?;
            }
        }
        Ok(())
    }

    async fn is_healthy(&self) -> bool {
        let mut child_guard = self.child.lock().await;
        if let Some(child) = child_guard.as_mut() {
            matches!(child.try_wait(), Ok(None))
        } else {
            false
        }
    }

    fn set_event_handler(&self, handler: Option<Arc<dyn BackendEventHandler>>) {
        let mut guard = self.event_handler.write();
        *guard = handler;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use tokio::time::{advance, sleep};

    // ===================
    // Constructor Tests
    // ===================

    #[test]
    fn test_new_creates_backend() {
        let backend = SubprocessBackend::new("my-server", "node", &["script.js".to_string()]);
        assert_eq!(backend.name(), "my-server");
    }

    #[test]
    fn test_new_with_empty_args() {
        let backend = SubprocessBackend::new("server", "cat", &[]);
        assert_eq!(backend.name(), "server");
    }

    #[test]
    fn test_new_with_multiple_args() {
        let args = vec![
            "--flag1".to_string(),
            "--flag2=value".to_string(),
            "positional".to_string(),
        ];
        let backend = SubprocessBackend::new("test", "program", &args);
        assert_eq!(backend.name(), "test");
    }

    // ===================
    // Name Tests
    // ===================

    #[test]
    fn test_name_returns_correct_value() {
        let backend = SubprocessBackend::new("unique-name", "cmd", &[]);
        assert_eq!(backend.name(), "unique-name");
    }

    #[test]
    fn test_name_with_special_chars() {
        let backend = SubprocessBackend::new("name-with_special.chars", "cmd", &[]);
        assert_eq!(backend.name(), "name-with_special.chars");
    }

    // ===================
    // Request ID Tests
    // ===================

    #[test]
    fn test_request_id_starts_at_one() {
        let backend = SubprocessBackend::new("test", "cmd", &[]);
        assert_eq!(backend.next_request_id(), 1);
    }

    #[test]
    fn test_request_id_increments() {
        let backend = SubprocessBackend::new("test", "cmd", &[]);
        assert_eq!(backend.next_request_id(), 1);
        assert_eq!(backend.next_request_id(), 2);
        assert_eq!(backend.next_request_id(), 3);
    }

    #[test]
    fn test_request_id_concurrent() {
        use std::sync::Arc;
        use std::thread;

        let backend = Arc::new(SubprocessBackend::new("test", "cmd", &[]));
        let mut handles = vec![];

        for _ in 0..10 {
            let b = backend.clone();
            handles.push(thread::spawn(move || {
                b.next_request_id()
            }));
        }

        let mut ids: Vec<u64> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        ids.sort();

        // All IDs should be unique and in range 1-10
        for (i, id) in ids.iter().enumerate() {
            assert_eq!(*id, (i + 1) as u64);
        }
    }

    // ===================
    // Health Tests
    // ===================

    #[tokio::test]
    async fn test_is_healthy_before_spawn() {
        let backend = SubprocessBackend::new("test", "cat", &[]);
        assert!(!backend.is_healthy().await);
    }

    #[tokio::test]
    async fn test_subprocess_backend_healthy() {
        let backend = SubprocessBackend::new("test", "cat", &[]);
        assert!(!backend.is_healthy().await);

        backend.spawn().await.unwrap();
        assert!(backend.is_healthy().await);

        backend.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn test_subprocess_request_response() {
        let script_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/mock_server.js");
        let script = script_path.to_str().unwrap();
        let args = vec![script.to_string()];
        let backend = SubprocessBackend::new("test", "node", &args);
        backend.spawn().await.unwrap();

        let params = json!({
            "protocolVersion": "2025-11-25",
            "capabilities": {},
            "clientInfo": {
                "name": "mcp-director-test",
                "version": "0.0.0"
            }
        });
        let response = backend.send_request("initialize", params).await.unwrap();

        assert_eq!(response.get("protocolVersion").unwrap(), "2025-11-25");

        backend.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn test_subprocess_bad_json_from_child() {
        let script_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/mock_server_invalid.js");
        let args = vec![script_path.to_str().unwrap().to_string()];
        let backend = SubprocessBackend::new("test", "node", &args);
        backend.spawn().await.unwrap();

        let params = json!({
            "protocolVersion": "2025-11-25",
            "capabilities": {},
            "clientInfo": {
                "name": "mcp-director-test",
                "version": "0.0.0"
            }
        });
        let response = backend.send_request("initialize", params).await.unwrap();
        assert_eq!(response.get("protocolVersion").unwrap(), "2025-11-25");

        backend.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn test_subprocess_is_healthy_after_exit() {
        let args = vec!["-c".to_string(), "exit 0".to_string()];
        let backend = SubprocessBackend::new("test", "sh", &args);
        backend.spawn().await.unwrap();
        sleep(Duration::from_millis(10)).await;
        assert!(!backend.is_healthy().await);
    }

    #[tokio::test]
    async fn test_subprocess_shutdown_without_child() {
        let backend = SubprocessBackend::new("test", "cat", &[]);
        backend.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn test_subprocess_request_eof_error() {
        let script_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/mock_server_exit.js");
        let args = vec![script_path.to_str().unwrap().to_string()];
        let backend = SubprocessBackend::new("test", "node", &args);
        backend.spawn().await.unwrap();

        let params = json!({
            "protocolVersion": "2025-11-25",
            "capabilities": {},
            "clientInfo": {
                "name": "mcp-director-test",
                "version": "0.0.0"
            }
        });
        let err = backend.send_request("initialize", params).await.unwrap_err();
        assert!(err.to_string().contains("Backend process closed"));
    }

    #[tokio::test(start_paused = true)]
    async fn test_subprocess_request_timeout() {
        let script_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/mock_server_no_response.js");
        let args = vec![script_path.to_str().unwrap().to_string()];
        let backend = SubprocessBackend::new("test", "node", &args);
        backend.spawn().await.unwrap();

        let params = json!({
            "protocolVersion": "2025-11-25",
            "capabilities": {},
            "clientInfo": {
                "name": "mcp-director-test",
                "version": "0.0.0"
            }
        });
        let request_fut = backend.send_request("initialize", params);
        tokio::pin!(request_fut);

        advance(Duration::from_secs(REQUEST_TIMEOUT_SECS + 1)).await;
        let err = request_fut.await.unwrap_err();
        assert!(err.to_string().contains("Request timed out"));
        backend.shutdown().await.unwrap();
    }

    // ===================
    // Event Handler Tests
    // ===================

    #[test]
    fn test_set_event_handler() {
        let backend = SubprocessBackend::new("test", "cat", &[]);

        // Initially None
        let guard = backend.event_handler.read();
        assert!(guard.is_none());
        drop(guard);

        // Can set to None explicitly
        backend.set_event_handler(None);

        let guard = backend.event_handler.read();
        assert!(guard.is_none());
    }

    // ===================
    // Spawn Error Tests
    // ===================

    #[tokio::test]
    async fn test_spawn_invalid_command() {
        let backend = SubprocessBackend::new("test", "nonexistent_command_12345", &[]);
        let result = backend.spawn().await;
        assert!(result.is_err());
    }

    // ===================
    // Notification Tests
    // ===================

    #[tokio::test]
    async fn test_send_notification_without_spawn() {
        let backend = SubprocessBackend::new("test", "cat", &[]);
        let result = backend.send_notification("test/method", json!({})).await;
        assert!(result.is_err());
    }

    // ===================
    // Cancel Request Tests
    // ===================

    #[tokio::test]
    async fn test_cancel_request_format() {
        let backend = SubprocessBackend::new("test", "cat", &[]);
        backend.spawn().await.unwrap();

        // cancel_request sends a notification, should not error
        let result = backend.cancel_request("req-123", Some("user cancelled")).await;
        assert!(result.is_ok());

        backend.shutdown().await.unwrap();
    }

    // ===================
    // Multiple Shutdown Tests
    // ===================

    #[tokio::test]
    async fn test_shutdown_multiple_times() {
        let backend = SubprocessBackend::new("test", "cat", &[]);
        backend.spawn().await.unwrap();

        backend.shutdown().await.unwrap();
        // Second shutdown should also succeed
        backend.shutdown().await.unwrap();
    }
}
