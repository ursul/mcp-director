//! Connects stdio clients to a running MCP Director instance.

use anyhow::Context;
use clap::Args;
use colored::Colorize;
use reqwest::Client;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tracing::{debug, error};
use url::Url;

#[derive(Args)]
/// CLI arguments for the connect command.
pub struct ConnectArgs {
    /// URL of the MCP Director server
    #[arg(short, long, default_value = "http://127.0.0.1:3000")]
    pub url: String,

    #[arg(short, long)]
    pub project: Option<String>,

    #[arg(long)]
    pub profile: Option<String>,

    #[arg(long)]
    pub token: Option<String>,

    #[arg(short, long)]
    pub quiet: bool,
}

/// Executes the connect command, proxying JSON-RPC over HTTP.
///
/// # Errors
///
/// Returns an error if the MCP Director endpoint URL is invalid or if stdout writes fail.
pub async fn execute(args: ConnectArgs) -> anyhow::Result<()> {
    let stdin = tokio::io::stdin();
    let stdout = tokio::io::stdout();
    run_with_io(args, BufReader::new(stdin), stdout).await
}

async fn run_with_io<R, W>(args: ConnectArgs, reader: R, mut stdout: W) -> anyhow::Result<()>
where
    R: tokio::io::AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let client = Client::new();
    let base_url = args.url.trim_end_matches('/');
    let mcp_endpoint = format!("{}/mcp", base_url);

    let mut endpoint_url =
        Url::parse(&mcp_endpoint).context("Invalid MCP Director endpoint URL")?;
    {
        let mut pairs = endpoint_url.query_pairs_mut();
        if let Some(project) = &args.project {
            pairs.append_pair("project", project);
        }
        if let Some(profile) = &args.profile {
            pairs.append_pair("profile", profile);
        }
        if let Some(token) = &args.token {
            pairs.append_pair("token", token);
        }
    }

    if !args.quiet {
        eprintln!(
            "{} {}",
            "Connecting to MCP Director at".bright_black(),
            base_url.bright_white()
        );
        if let Some(project) = &args.project {
            eprintln!(
                "  {} {}",
                "Project:".bright_black(),
                project.bright_white()
            );
        }
        if let Some(profile) = &args.profile {
            eprintln!(
                "  {} {}",
                "Profile:".bright_black(),
                profile.bright_white()
            );
        }
    }

    // Session ID for stateful communication
    let mut session_id: Option<String> = None;
    let mut protocol_version: Option<String> = None;

    let mut reader = reader.lines();

    let shutdown = tokio::signal::ctrl_c();
    tokio::pin!(shutdown);

    loop {
        let line = tokio::select! {
            result = &mut shutdown => {
                if let Err(e) = result {
                    error!("Failed to listen for shutdown signal: {}", e);
                }
                if !args.quiet {
                    eprintln!("Received Ctrl+C, shutting down.");
                }
                break;
            }
            result = reader.next_line() => {
                match result {
                    Ok(Some(line)) => line,
                    Ok(None) => break,
                    Err(e) => {
                        error!("Failed to read stdin: {}", e);
                        break;
                    }
                }
            }
        };

        if line.trim().is_empty() {
            continue;
        }

        let request: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                error!("Failed to parse JSON: {}", e);
                continue;
            }
        };

        debug!("Sending request: {}", request);

        // Check if this is an initialize request to extract protocol version
        let method = request.get("method").and_then(|m| m.as_str());
        if method == Some("initialize") {
            if let Some(version) = request
                .get("params")
                .and_then(|p| p.get("protocolVersion"))
                .and_then(|v| v.as_str())
            {
                protocol_version = Some(version.to_string());
            }
        }

        // Build URL with session ID if we have one
        let mut request_url = endpoint_url.clone();
        if let Some(sid) = &session_id {
            request_url.query_pairs_mut().append_pair("sessionId", sid);
        }

        // Build request with headers
        let mut req = client
            .post(request_url.as_str())
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream");

        // Add protocol version header if known
        if let Some(version) = &protocol_version {
            req = req.header("MCP-Protocol-Version", version);
        }

        let response = match req.json(&request).send().await {
            Ok(resp) => resp,
            Err(e) => {
                error!("HTTP request failed: {}", e);
                // Return JSON-RPC error to client
                let request_id = request.get("id").cloned().unwrap_or(Value::Null);
                let error_response = serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": request_id,
                    "error": {
                        "code": -32603,
                        "message": format!("Connection error: {}", e)
                    }
                });
                stdout
                    .write_all(format!("{}\n", error_response).as_bytes())
                    .await?;
                stdout.flush().await?;
                continue;
            }
        };

        // Extract session ID from response headers
        if session_id.is_none() {
            if let Some(sid) = response.headers().get("MCP-Session-Id") {
                if let Ok(sid_str) = sid.to_str() {
                    session_id = Some(sid_str.to_string());
                    debug!("Got session ID: {}", sid_str);
                }
            }
        }

        let status = response.status();
        if !status.is_success() {
            error!("HTTP error: {}", status);
        }

        let body = match response.text().await {
            Ok(body) => body,
            Err(e) => {
                error!("Failed to read response: {}", e);
                continue;
            }
        };

        debug!("Received response: {}", body);

        // Write response to stdout
        if !body.is_empty() {
            stdout.write_all(body.as_bytes()).await?;
            stdout.write_all(b"\n").await?;
            stdout.flush().await?;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{extract::Query, response::IntoResponse, routing::post, Json, Router as AxumRouter};
    use serde_json::json;
    use std::collections::HashMap;
    use std::sync::Arc;
    use tokio::io::{self, AsyncReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;
    use tokio::sync::{Mutex, oneshot};

    #[test]
    fn test_connect_args_default() {
        let args = ConnectArgs {
            url: "http://127.0.0.1:3000".to_string(),
            project: None,
            profile: None,
            token: None,
            quiet: false,
        };
        assert_eq!(args.url, "http://127.0.0.1:3000");
    }

    async fn run_with_input(args: ConnectArgs, input: &str) -> (anyhow::Result<()>, String) {
        let (mut input_writer, input_reader) = io::duplex(4096);
        let (output_writer, mut output_reader) = io::duplex(4096);

        let handle = tokio::spawn(async move {
            run_with_io(args, BufReader::new(input_reader), output_writer).await
        });

        if !input.is_empty() {
            input_writer.write_all(input.as_bytes()).await.unwrap();
        }
        drop(input_writer);

        let result = handle.await.unwrap();
        let mut output = String::new();
        output_reader.read_to_string(&mut output).await.unwrap();
        (result, output)
    }

    async fn spawn_connect_server(
        capture: Arc<Mutex<Vec<HashMap<String, String>>>>,
        error_response: Option<Value>,
    ) -> (String, oneshot::Sender<()>) {
        let app = AxumRouter::new().route(
            "/mcp",
            post(
                move |Query(params): Query<HashMap<String, String>>, body: axum::body::Bytes| {
                    let capture = capture.clone();
                    async move {
                        capture.lock().await.push(params);
                        let request: Value = serde_json::from_slice(&body).unwrap();
                        if let Some(error_response) = error_response.clone() {
                            return Json(error_response).into_response();
                        }
                        let method = request.get("method").and_then(|value| value.as_str());
                        let mut response = Json(json!({
                            "jsonrpc": "2.0",
                            "id": request.get("id"),
                            "result": {"ok": true}
                        }))
                        .into_response();
                        if method == Some("initialize") {
                            response
                                .headers_mut()
                                .insert("MCP-Session-Id", "sess-1".parse().unwrap());
                        }
                        response
                    }
                },
            ),
        );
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
    async fn test_connect_invalid_url() {
        let args = ConnectArgs {
            url: "http://[::1".to_string(),
            project: None,
            profile: None,
            token: None,
            quiet: true,
        };
        let (result, _output) = run_with_input(args, "").await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_connect_connection_refused() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);

        let args = ConnectArgs {
            url: format!("http://127.0.0.1:{}", port),
            project: None,
            profile: None,
            token: None,
            quiet: true,
        };
        let request = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": "2025-11-25" }
        });
        let input = format!("{}\n", request);
        let (result, output) = run_with_input(args, &input).await;
        assert!(result.is_ok());
        let line = output.lines().next().unwrap();
        let response: Value = serde_json::from_str(line).unwrap();
        assert_eq!(response["error"]["code"], -32603);
    }

    #[tokio::test]
    async fn test_connect_handshake_error_response() {
        let capture = Arc::new(Mutex::new(Vec::new()));
        let error = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "error": { "code": -32000, "message": "handshake failed" }
        });
        let (base_url, shutdown) =
            spawn_connect_server(capture, Some(error.clone())).await;

        let args = ConnectArgs {
            url: base_url,
            project: None,
            profile: None,
            token: None,
            quiet: true,
        };
        let request = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": "2025-11-25" }
        });
        let input = format!("{}\n", request);
        let (_result, output) = run_with_input(args, &input).await;
        let line = output.lines().next().unwrap();
        let response: Value = serde_json::from_str(line).unwrap();
        assert_eq!(response["error"]["message"], "handshake failed");
        let _ = shutdown.send(());
    }

    #[tokio::test]
    async fn test_connect_success_with_session_id() {
        let capture = Arc::new(Mutex::new(Vec::new()));
        let (base_url, shutdown) = spawn_connect_server(capture.clone(), None).await;

        let args = ConnectArgs {
            url: base_url,
            project: None,
            profile: None,
            token: None,
            quiet: true,
        };
        let initialize = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": "2025-11-25" }
        });
        let tools_list = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list"
        });
        let input = format!("{}\n{}\n", initialize, tools_list);
        let (_result, output) = run_with_input(args, &input).await;
        let lines: Vec<&str> = output.lines().collect();
        assert_eq!(lines.len(), 2);

        let captured = capture.lock().await;
        assert_eq!(captured.len(), 2);
        assert!(captured[1].get("sessionId").is_some());
        let _ = shutdown.send(());
    }
}
