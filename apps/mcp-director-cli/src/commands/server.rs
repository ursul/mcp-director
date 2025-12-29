//! Server management commands.

use clap::Subcommand;
use colored::Colorize;
use crate::command_options::CommandOptions;
use crate::command_output::{emit_json, emit_text};
use crate::commands::confirm::confirm_action;
use mcp_director_config::loader::{load_config, save_config};
use mcp_director_config::schema::ServerConfig;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;

const API_BASE_PATH: &str = "/api";
const API_SERVERS_PATH: &str = "/servers";
const API_SERVERS_PERSIST_QUERY: &str = "persist=false";
const API_TIMEOUT_SECS: u64 = 5;
const SERVER_TABLE_SEPARATOR_WIDTH: usize = 65;

#[derive(Subcommand)]
pub enum ServerCommands {
    /// List all configured servers
    List,
    /// Add a new server
    Add {
        name: String,
        #[arg(short, long)]
        transport: String,
        #[arg(long)]
        command: Option<String>,
        #[arg(short, long)]
        args: Option<Vec<String>>,
        #[arg(short, long)]
        url: Option<String>,
    },
    /// Edit an existing server (JSON payload)
    Edit { name: String, #[arg(long, value_name = "JSON")] config: String },
    /// Remove a server
    Remove { name: String },
    /// Start a server
    Start { name: String },
    /// Stop a server
    Stop { name: String },
    /// Get server status
    Status { name: String },
}

/// Executes server management commands against the configuration file.
///
/// # Errors
///
/// Returns an error if the config cannot be loaded or an operation fails.
pub async fn execute(
    command: ServerCommands,
    config_path: PathBuf,
    options: CommandOptions,
) -> anyhow::Result<()> {
    let mut config = load_config(&config_path)?;
    let api_port = config.settings.http.port;
    let api_host = config.settings.http.host.clone();

    match command {
        ServerCommands::List => {
            // Trying to get live status if server is running
            let mut live_servers = HashMap::new();
            if let Ok(resp) =
                api_request(reqwest::Method::GET, API_SERVERS_PATH, None, &api_host, api_port).await
            {
                if let Some(servers) = resp.get("servers").and_then(|v| v.as_array()) {
                    for s in servers {
                        if let Some(name) = s.as_str() {
                            live_servers.insert(name.to_string(), true);
                        }
                    }
                }
            }

            if options.json {
                let servers = config
                    .servers
                    .iter()
                    .map(|(name, server)| {
                        let details = if server.transport == "subprocess" {
                            server.command.as_deref().unwrap_or_default()
                        } else {
                            server.url.as_deref().unwrap_or_default()
                        };
                        let status = if live_servers.contains_key(name) {
                            "running"
                        } else {
                            "stopped"
                        };
                        json!({
                            "name": name,
                            "transport": server.transport.as_str(),
                            "status": status,
                            "details": details
                        })
                    })
                    .collect::<Vec<_>>();
                emit_json(options, json!({ "status": "ok", "servers": servers }));
            } else {
                emit_text(
                    options,
                    format!(
                        "{:<20} {:<10} {:<10} {:<20}",
                        "NAME".bright_cyan(),
                        "TRANSPORT".bright_cyan(),
                        "STATUS".bright_cyan(),
                        "DETAILS".bright_cyan()
                    ),
                );
                emit_text(
                    options,
                    "-".repeat(SERVER_TABLE_SEPARATOR_WIDTH).bright_black(),
                );
                for (name, server) in &config.servers {
                    let details = if server.transport == "subprocess" {
                        server.command.as_deref().unwrap_or_default()
                    } else {
                        server.url.as_deref().unwrap_or_default()
                    };
                    let status = if live_servers.contains_key(name) {
                        "running".green()
                    } else {
                        "stopped".yellow()
                    };
                    emit_text(
                        options,
                        format!(
                            "{:<20} {:<10} {:<10} {:<20}",
                            name, server.transport, status, details
                        ),
                    );
                }
            }
        }
        ServerCommands::Add {
            name,
            transport,
            command,
            args,
            url,
        } => {
            if options.dry_run {
                emit_text(options, format!("Would add server {}", name).yellow());
                emit_json(
                    options,
                    json!({ "status": "dry_run", "action": "add", "server": name }),
                );
                return Ok(());
            }
            if transport == "subprocess" && command.is_none() {
                anyhow::bail!("Command is required for subprocess transport");
            }
            if transport == "http" && url.is_none() {
                anyhow::bail!("URL is required for http transport");
            }

            let server_config = ServerConfig {
                transport,
                command,
                args,
                url,
                env: HashMap::new(),
                headers: HashMap::new(),
            };
            config.servers.insert(name.clone(), server_config.clone());
            save_config(&config_path, &config)?;
            emit_text(options, format!("Server {} added to config", name).green());
            emit_json(
                options,
                json!({ "status": "ok", "action": "add", "server": name }),
            );

            // Optionally try to notify running server
            if api_request(
                reqwest::Method::POST,
                &format!("{API_SERVERS_PATH}?{API_SERVERS_PERSIST_QUERY}"),
                Some(json!({"name": name, "config": server_config})),
                &api_host,
                api_port,
            )
            .await
            .is_ok()
            {
                emit_text(
                    options,
                    format!("Server {} started in running process", name).green(),
                );
            }
        }
        ServerCommands::Edit {
            name,
            config: config_json,
        } => {
            if !config.servers.contains_key(&name) {
                anyhow::bail!("Server {} not found", name);
            }
            let server_config: ServerConfig = serde_json::from_str(&config_json)
                .map_err(|e| anyhow::anyhow!("Invalid server JSON: {}", e))?;
            if server_config.transport == "subprocess" && server_config.command.is_none() {
                anyhow::bail!("Command is required for subprocess transport");
            }
            if server_config.transport == "http" && server_config.url.is_none() {
                anyhow::bail!("URL is required for http transport");
            }
            if options.dry_run {
                emit_text(options, format!("Would edit server {}", name).yellow());
                emit_json(
                    options,
                    json!({ "status": "dry_run", "action": "edit", "server": name }),
                );
                return Ok(());
            }
            config.servers.insert(name.clone(), server_config);
            save_config(&config_path, &config)?;
            emit_text(
                options,
                format!("Server {} updated successfully", name).green(),
            );
            emit_json(
                options,
                json!({ "status": "ok", "action": "edit", "server": name }),
            );
        }
        ServerCommands::Remove { name } => {
            if options.dry_run {
                if !config.servers.contains_key(&name) {
                    anyhow::bail!("Server {} not found", name);
                }
                emit_text(options, format!("Would remove server {}", name).yellow());
                emit_json(
                    options,
                    json!({ "status": "dry_run", "action": "remove", "server": name }),
                );
                return Ok(());
            }
            if !config.servers.contains_key(&name) {
                anyhow::bail!("Server {} not found", name);
            }
            if !confirm_action(&format!("Remove server {}?", name), options.assume_yes)? {
                emit_text(
                    options,
                    format!("Server {} removal cancelled", name).yellow(),
                );
                emit_json(
                    options,
                    json!({ "status": "cancelled", "action": "remove", "server": name }),
                );
                return Ok(());
            }
            if config.servers.remove(&name).is_some() {
                save_config(&config_path, &config)?;
                emit_text(
                    options,
                    format!("Server {} removed from config", name).green(),
                );
                emit_json(
                    options,
                    json!({ "status": "ok", "action": "remove", "server": name }),
                );

                // Optionally try to notify running server
                if api_request(
                    reqwest::Method::DELETE,
                    &format!("{API_SERVERS_PATH}/{name}?{API_SERVERS_PERSIST_QUERY}"),
                    None,
                    &api_host,
                    api_port,
                )
                .await
                .is_ok()
                {
                    emit_text(
                        options,
                        format!("Server {} stopped in running process", name).green(),
                    );
                }
            } else {
                anyhow::bail!("Server {} not found", name);
            }
        }
        ServerCommands::Status { name } => {
            match api_request(
                reqwest::Method::GET,
                &format!("{API_SERVERS_PATH}/{name}/status"),
                None,
                &api_host,
                api_port,
            )
            .await
            {
                Ok(resp) => {
                    let status = resp
                        .get("status")
                        .and_then(|v| v.as_str())
                        .unwrap_or("unknown");
                    if options.json {
                        emit_json(
                            options,
                            json!({
                                "status": "ok",
                                "server": name,
                                "state": status,
                                "tools": resp.get("tools_count"),
                            }),
                        );
                    } else {
                        emit_text(options, format!("Server {}: {}", name, status));
                        if let Some(tools) = resp.get("tools_count") {
                            emit_text(options, format!("Tools: {}", tools));
                        }
                    }
                }
                Err(_) => {
                    if config.servers.contains_key(&name) {
                        emit_text(
                            options,
                            format!(
                                "Server {} is configured but director is not running",
                                name
                            )
                            .yellow(),
                        );
                        emit_json(
                            options,
                            json!({
                                "status": "error",
                                "message": "director not running",
                                "server": name
                            }),
                        );
                    } else {
                        emit_text(options, format!("Server {} not found", name).red());
                        emit_json(
                            options,
                            json!({
                                "status": "error",
                                "message": "not found",
                                "server": name
                            }),
                        );
                    }
                }
            }
        }
        ServerCommands::Start { name } => {
            if !config.servers.contains_key(&name) {
                anyhow::bail!("Server {} not found in config", name);
            }
            if options.dry_run {
                emit_text(options, format!("Would start server {}", name).yellow());
                emit_json(
                    options,
                    json!({ "status": "dry_run", "action": "start", "server": name }),
                );
                return Ok(());
            }
            let server_config = config.servers.get(&name).unwrap();
            match api_request(
                reqwest::Method::POST,
                &format!("{API_SERVERS_PATH}?{API_SERVERS_PERSIST_QUERY}"),
                Some(json!({"name": name, "config": server_config})),
                &api_host,
                api_port,
            )
            .await
            {
                Ok(_) => {
                    emit_text(options, format!("Server {} started", name).green());
                    emit_json(
                        options,
                        json!({ "status": "ok", "action": "start", "server": name }),
                    );
                }
                Err(e) => anyhow::bail!(
                    "Failed to start server {}: {} (Is director running?)",
                    name,
                    e
                ),
            }
        }
        ServerCommands::Stop { name } => {
            if options.dry_run {
                emit_text(options, format!("Would stop server {}", name).yellow());
                emit_json(
                    options,
                    json!({ "status": "dry_run", "action": "stop", "server": name }),
                );
                return Ok(());
            }
            match api_request(
                reqwest::Method::DELETE,
                &format!("{API_SERVERS_PATH}/{name}?{API_SERVERS_PERSIST_QUERY}"),
                None,
                &api_host,
                api_port,
            )
            .await
            {
                Ok(_) => {
                    emit_text(options, format!("Server {} stopped", name).green());
                    emit_json(
                        options,
                        json!({ "status": "ok", "action": "stop", "server": name }),
                    );
                }
                Err(e) => anyhow::bail!(
                    "Failed to stop server {}: {} (Is director running?)",
                    name,
                    e
                ),
            }
        }
    }

    Ok(())
}

async fn api_request(
    method: reqwest::Method,
    path: &str,
    body: Option<Value>,
    host: &str,
    port: u16,
) -> anyhow::Result<Value> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(API_TIMEOUT_SECS))
        .build()?;
    let url = format!("http://{}:{}{}{}", host, port, API_BASE_PATH, path);
    let mut builder = client.request(method, url);
    if let Some(body) = body {
        builder = builder.json(&body);
    }
    let resp = builder.send().await?;
    let json = resp.json().await?;
    Ok(json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::test_helpers::write_temp_config;
    use axum::{routing::{delete, get, post}, Json, Router as AxumRouter};
    use serde_json::json;
    use tokio::net::TcpListener;
    use tokio::sync::oneshot;

    async fn spawn_api_server() -> (u16, oneshot::Sender<()>) {
        async fn list_servers() -> Json<Value> {
            Json(json!({ "servers": ["test"] }))
        }
        async fn add_server() -> Json<Value> {
            Json(json!({ "status": "ok" }))
        }
        async fn remove_server() -> Json<Value> {
            Json(json!({ "status": "ok" }))
        }
        async fn server_status() -> Json<Value> {
            Json(json!({ "status": "healthy", "tools_count": 2 }))
        }

        let app = AxumRouter::new()
            .route("/api/servers", get(list_servers).post(add_server))
            .route("/api/servers/{name}", delete(remove_server))
            .route("/api/servers/{name}/status", get(server_status));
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

    async fn spawn_api_request_server() -> (u16, oneshot::Sender<()>) {
        async fn test_get() -> Json<Value> {
            Json(json!({ "ok": true }))
        }
        async fn test_post(Json(payload): Json<Value>) -> Json<Value> {
            Json(json!({ "received": payload }))
        }

        let app = AxumRouter::new()
            .route("/api/test", get(test_get))
            .route("/api/echo", post(test_post));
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

    #[tokio::test]
    async fn test_api_request_get() {
        let (port, shutdown) = spawn_api_request_server().await;
        let response =
            api_request(reqwest::Method::GET, "/test", None, "127.0.0.1", port)
                .await
                .unwrap();
        assert_eq!(response.get("ok").and_then(|v| v.as_bool()), Some(true));
        let _ = shutdown.send(());
    }

    #[tokio::test]
    async fn test_api_request_post_body() {
        let (port, shutdown) = spawn_api_request_server().await;
        let payload = json!({ "name": "test" });
        let response =
            api_request(reqwest::Method::POST, "/echo", Some(payload.clone()), "127.0.0.1", port)
                .await
                .unwrap();
        assert_eq!(response.get("received"), Some(&payload));
        let _ = shutdown.send(());
    }

    #[tokio::test]
    async fn test_server_commands() {
        let options = CommandOptions {
            json: false,
            dry_run: false,
            assume_yes: true,
        };
        let mut config = mcp_director_config::schema::Config::default();
        config.settings.http.port = 59999; // Use a non-standard port for testing
        let config_path = write_temp_config(config);

        execute(ServerCommands::List, config_path.clone(), options)
            .await
            .unwrap();

        execute(
            ServerCommands::Add {
                name: "test".to_string(),
                transport: "http".to_string(),
                command: None,
                args: None,
                url: Some("http://localhost:8080".to_string()),
            },
            config_path.clone(),
            options,
        )
        .await
        .unwrap();

        let updated_config = ServerConfig {
            transport: "http".to_string(),
            url: Some("http://localhost:9090".to_string()),
            ..Default::default()
        };
        let updated_json = serde_json::to_string(&updated_config).unwrap();
        execute(
            ServerCommands::Edit {
                name: "test".to_string(),
                config: updated_json,
            },
            config_path.clone(),
            options,
        )
        .await
        .unwrap();

        execute(
            ServerCommands::Status {
                name: "test".to_string(),
            },
            config_path.clone(),
            options,
        )
        .await
        .unwrap();
        // These will fail because the API server is not running, which is expected now
        assert!(execute(
            ServerCommands::Start {
                name: "test".to_string()
            },
            config_path.clone(),
            options
        )
        .await
        .is_err());
        assert!(execute(
            ServerCommands::Stop {
                name: "test".to_string()
            },
            config_path.clone(),
            options
        )
        .await
        .is_err());
        execute(
            ServerCommands::Remove {
                name: "test".to_string(),
            },
            config_path.clone(),
            options,
        )
        .await
        .unwrap();

        let _ = std::fs::remove_file(&config_path);
    }

    #[tokio::test]
    async fn test_server_commands_success_paths() {
        let options = CommandOptions {
            json: false,
            dry_run: false,
            assume_yes: true,
        };
        let (port, shutdown) = spawn_api_server().await;
        let mut config = mcp_director_config::schema::Config::default();
        config.settings.http.port = port;
        config.servers.insert(
            "test".to_string(),
            ServerConfig {
                transport: "http".to_string(),
                url: Some("http://localhost:8080".to_string()),
                ..Default::default()
            },
        );
        let config_path = write_temp_config(config);

        execute(ServerCommands::List, config_path.clone(), options)
            .await
            .unwrap();

        execute(
            ServerCommands::Add {
                name: "test".to_string(),
                transport: "http".to_string(),
                command: None,
                args: None,
                url: Some("http://localhost:8080".to_string()),
            },
            config_path.clone(),
            options,
        )
        .await
        .unwrap();

        execute(
            ServerCommands::Status {
                name: "test".to_string(),
            },
            config_path.clone(),
            options,
        )
        .await
        .unwrap();

        execute(
            ServerCommands::Start {
                name: "test".to_string(),
            },
            config_path.clone(),
            options,
        )
        .await
        .unwrap();

        execute(
            ServerCommands::Stop {
                name: "test".to_string(),
            },
            config_path.clone(),
            options,
        )
        .await
        .unwrap();

        execute(
            ServerCommands::Remove {
                name: "test".to_string(),
            },
            config_path.clone(),
            options,
        )
        .await
        .unwrap();

        let _ = shutdown.send(());
        let _ = std::fs::remove_file(&config_path);
    }

    #[tokio::test]
    async fn test_server_command_validation_errors() {
        let options = CommandOptions {
            json: false,
            dry_run: false,
            assume_yes: true,
        };
        let mut config = mcp_director_config::schema::Config::default();
        config.settings.http.port = 59999;
        let config_path = write_temp_config(config);

        assert!(execute(
            ServerCommands::Add {
                name: "bad".to_string(),
                transport: "subprocess".to_string(),
                command: None,
                args: None,
                url: None,
            },
            config_path.clone(),
            options,
        )
        .await
        .is_err());

        assert!(execute(
            ServerCommands::Add {
                name: "bad".to_string(),
                transport: "http".to_string(),
                command: None,
                args: None,
                url: None,
            },
            config_path.clone(),
            options,
        )
        .await
        .is_err());

        assert!(execute(
            ServerCommands::Remove {
                name: "missing".to_string(),
            },
            config_path.clone(),
            options,
        )
        .await
        .is_err());

        assert!(execute(
            ServerCommands::Start {
                name: "missing".to_string(),
            },
            config_path.clone(),
            options,
        )
        .await
        .is_err());

        let _ = std::fs::remove_file(&config_path);
    }
}
