//! Sends a configuration reload request to a running server.

use anyhow::Context;
use colored::Colorize;
use crate::command_options::CommandOptions;
use crate::command_output::{emit_json, emit_text};
use mcp_director_config::loader::load_config;
use reqwest::Client;
use serde_json::json;
use std::path::PathBuf;

const API_CONFIG_RELOAD_PATH: &str = "/api/config/reload";
const API_TIMEOUT_SECS: u64 = 5;

/// Executes the reload command against the configured HTTP endpoint.
///
/// # Errors
///
/// Returns an error if the reload request fails or the server returns a non-OK status.
pub async fn execute(
    config_path: PathBuf,
    options: CommandOptions,
) -> anyhow::Result<()> {
    let config = load_config(&config_path)?;
    let port = config.settings.http.port;
    let host = config.settings.http.host;

    if options.dry_run {
        emit_text(options, "Would send reload signal".yellow());
        emit_json(options, json!({ "status": "dry_run", "action": "reload" }));
        return Ok(());
    }

    let client = Client::builder()
        .timeout(std::time::Duration::from_secs(API_TIMEOUT_SECS))
        .build()?;
    let url = format!("http://{}:{}{}", host, port, API_CONFIG_RELOAD_PATH);

    let response = client
        .post(url)
        .send()
        .await
        .context("Could not connect to running MCP Director (check if it's running and HTTP is enabled)")?;
    if response.status().is_success() {
        emit_text(options, "Reload signal sent successfully".green());
        emit_json(options, json!({ "status": "ok", "action": "reload" }));
    } else {
        anyhow::bail!("Failed to send reload signal: HTTP {}", response.status());
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{routing::post, Router as AxumRouter};
    use crate::commands::test_helpers::write_temp_config;
    use mcp_director_config::schema::Config;
    use tokio::net::TcpListener;
    use tokio::sync::oneshot;

    async fn spawn_reload_server(status: axum::http::StatusCode) -> (u16, oneshot::Sender<()>) {
        let app = AxumRouter::new().route(
            "/api/config/reload",
            post(move || async move { status }),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = oneshot::channel();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async {
                    let _ = rx.await;
                })
                .await;
        });
        (port, tx)
    }

    fn write_config(port: u16) -> PathBuf {
        let mut config = Config::default();
        config.settings.http.port = port;
        write_temp_config(config)
    }

    #[tokio::test]
    async fn test_reload_success() {
        let (port, shutdown) = spawn_reload_server(axum::http::StatusCode::OK).await;
        let config_path = write_config(port);
        let options = CommandOptions {
            json: false,
            dry_run: false,
            assume_yes: true,
        };

        execute(config_path.clone(), options).await.unwrap();

        let _ = shutdown.send(());
        let _ = std::fs::remove_file(&config_path);
    }

    #[tokio::test]
    async fn test_reload_http_failure() {
        let (port, shutdown) = spawn_reload_server(axum::http::StatusCode::INTERNAL_SERVER_ERROR).await;
        let config_path = write_config(port);
        let options = CommandOptions {
            json: false,
            dry_run: false,
            assume_yes: true,
        };

        assert!(execute(config_path.clone(), options).await.is_err());

        let _ = shutdown.send(());
        let _ = std::fs::remove_file(&config_path);
    }

    #[tokio::test]
    async fn test_reload_connection_error() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);

        let config_path = write_config(port);
        let options = CommandOptions {
            json: false,
            dry_run: false,
            assume_yes: true,
        };
        assert!(execute(config_path.clone(), options).await.is_err());
        let _ = std::fs::remove_file(&config_path);
    }
}
