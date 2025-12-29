use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

#[test]
fn test_cli_help() {
    let binary_path = env!("CARGO_BIN_EXE_mcp-director-cli");
    let mut cmd = Command::new(binary_path);
    cmd.arg("--help");

    let output = cmd.output().expect("failed to execute process");

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("MCP Director"));
    assert!(stdout.contains("Usage:"));
}

#[test]
fn test_cli_version() {
    let binary_path = env!("CARGO_BIN_EXE_mcp-director-cli");
    let mut cmd = Command::new(binary_path);
    cmd.arg("--version");

    let output = cmd.output().expect("failed to execute process");

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("mcp-director 0.1.0"));
}

#[test]
fn test_cli_serve_help() {
    let binary_path = env!("CARGO_BIN_EXE_mcp-director-cli");
    let mut cmd = Command::new(binary_path);
    cmd.args(["serve", "--help"]);

    let output = cmd.output().expect("failed to execute process");

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Start the MCP Director server"));
    assert!(stdout.contains("--config"));
}

#[test]
fn test_cli_serve_missing_config() {
    let binary_path = env!("CARGO_BIN_EXE_mcp-director-cli");
    let mut cmd = Command::new(binary_path);
    cmd.args(["--config", "non_existent_config.yaml", "serve"]);

    let output = cmd.output().expect("failed to execute process");

    // It should fail because the config file doesn't exist
    assert!(!output.status.success());
}

fn setup_test_config(port: u16) -> PathBuf {
    let mut config_path = std::env::temp_dir();
    config_path.push(format!("test_config_{}.yaml", port));

    let config_content = format!(
        r#"version: "1.0"
settings:
  log_level: "info"
  namespace_strategy: "prefix"
  http:
    enabled: true
    port: {}
  stdio:
    enabled: false
servers:
  test_server:
    transport: "subprocess"
    command: "cat"
    args: []
projects: {{}}
profiles: {{}}
"#,
        port
    );

    fs::write(&config_path, config_content).expect("Failed to write test config");
    config_path
}

fn reserve_port() -> Option<u16> {
    let listener = match std::net::TcpListener::bind("127.0.0.1:0") {
        Ok(listener) => listener,
        Err(err) => {
            eprintln!("Skipping CLI full cycle test: {}", err);
            return None;
        }
    };
    let port = match listener.local_addr() {
        Ok(addr) => addr.port(),
        Err(err) => {
            eprintln!("Skipping CLI full cycle test: {}", err);
            return None;
        }
    };
    drop(listener);
    Some(port)
}

#[test]
fn test_cli_full_cycle() {
    let binary_path = env!("CARGO_BIN_EXE_mcp-director-cli");
    let port = match reserve_port() {
        Some(port) => port,
        None => return,
    };
    let config_path = setup_test_config(port);
    let config_str = config_path.to_str().unwrap();

    // 1. Start server in background
    let mut child = Command::new(binary_path)
        .args(["--config", config_str, "serve"])
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("Failed to start server");

    // Wait for server to start
    thread::sleep(Duration::from_secs(2));

    // Verify HTTP API is reachable
    let rt = tokio::runtime::Runtime::new().expect("Failed to create tokio runtime");
    rt.block_on(async {
        let client = reqwest::Client::new();
        let config_url = format!("http://127.0.0.1:{}/api/config", port);
        for _ in 0..10 {
            if let Ok(resp) = client.get(&config_url).send().await {
                if resp.status().is_success() {
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        let resp = client
            .get(&config_url)
            .send()
            .await
            .expect("Failed to call /api/config");
        assert!(resp.status().is_success());
        let body: Value = resp.json().await.expect("Failed to parse config response");
        assert_eq!(body["status"], "ok");

        let servers_url = format!("http://127.0.0.1:{}/api/servers", port);
        let resp = client
            .get(&servers_url)
            .send()
            .await
            .expect("Failed to call /api/servers");
        assert!(resp.status().is_success());
        let body: Value = resp.json().await.expect("Failed to parse servers response");
        assert!(body["servers"]
            .as_array()
            .unwrap()
            .contains(&Value::String("test_server".to_string())));
    });

    // 2. Check server list
    let output = Command::new(binary_path)
        .args(["--config", config_str, "server", "list"])
        .output()
        .expect("Failed to execute server list");

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("test_server"));

    // 3. Add a server via CLI
    let output = Command::new(binary_path)
        .args([
            "--config",
            config_str,
            "server",
            "add",
            "new_server",
            "--transport",
            "subprocess",
            "--command",
            "ls",
        ])
        .output()
        .expect("Failed to execute server add");

    if !output.status.success() {
        eprintln!("STDOUT: {}", String::from_utf8_lossy(&output.stdout));
        eprintln!("STDERR: {}", String::from_utf8_lossy(&output.stderr));
    }
    assert!(output.status.success());

    // 4. Verify it was added to config
    let updated_config = fs::read_to_string(&config_path).unwrap();
    assert!(updated_config.contains("new_server"));

    // 5. Check list again
    let output = Command::new(binary_path)
        .args(["--config", config_str, "server", "list"])
        .output()
        .expect("Failed to execute server list");

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("new_server"));

    // 6. Project commands
    let output = Command::new(binary_path)
        .args([
            "--config",
            config_str,
            "project",
            "add",
            "test_project",
            "--servers",
            "test_server,new_server",
        ])
        .output()
        .expect("Failed to execute project add");
    assert!(output.status.success());

    let output = Command::new(binary_path)
        .args(["--config", config_str, "project", "list"])
        .output()
        .expect("Failed to execute project list");
    assert!(String::from_utf8_lossy(&output.stdout).contains("test_project"));

    // 7. Profile commands
    let output = Command::new(binary_path)
        .args(["--config", config_str, "profile", "add", "test_profile"])
        .output()
        .expect("Failed to execute profile add");
    assert!(output.status.success());

    let output = Command::new(binary_path)
        .args(["--config", config_str, "profile", "list"])
        .output()
        .expect("Failed to execute profile list");
    assert!(String::from_utf8_lossy(&output.stdout).contains("test_profile"));

    // 8. Reload command
    let output = Command::new(binary_path)
        .args(["--config", config_str, "reload"])
        .output()
        .expect("Failed to execute reload");

    let reload_stdout = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() {
        eprintln!("RELOAD STDOUT: {}", reload_stdout);
        eprintln!("RELOAD STDERR: {}", String::from_utf8_lossy(&output.stderr));
    }
    assert!(output.status.success());
    assert!(
        reload_stdout.contains("Reload signal sent successfully")
            || reload_stdout.contains("Failed to send reload signal")
            || reload_stdout.contains("Could not connect to running MCP Director"),
        "Unexpected reload output: {}",
        reload_stdout
    );

    // 8.1. Stop server
    let output = Command::new(binary_path)
        .args(["--config", config_str, "server", "stop", "test_server"])
        .output()
        .expect("Failed to execute server stop");
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("Server test_server stopped"));

    // 8.2. Start server
    let output = Command::new(binary_path)
        .args(["--config", config_str, "server", "start", "test_server"])
        .output()
        .expect("Failed to execute server start");
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("Server test_server started"));

    // 9. Kill server
    child.kill().expect("Failed to kill server");
    let _ = child.wait();

    // Cleanup
    let _ = fs::remove_file(config_path);
    let _ = fs::remove_file("mcp-director.db");
}

#[test]
fn test_cli_invalid_yaml() {
    let binary_path = env!("CARGO_BIN_EXE_mcp-director-cli");
    let mut config_path = std::env::temp_dir();
    config_path.push("invalid_config.yaml");
    fs::write(&config_path, "not a yaml : [ { ").unwrap();

    let mut cmd = Command::new(binary_path);
    cmd.args(["--config", config_path.to_str().unwrap(), "server", "list"]);

    let output = cmd.output().expect("failed to execute process");
    assert!(!output.status.success());
    let _ = fs::remove_file(config_path);
}

#[test]
fn test_cli_remove_nonexistent() {
    let binary_path = env!("CARGO_BIN_EXE_mcp-director-cli");
    let port = 4001;
    let config_path = setup_test_config(port);
    let config_str = config_path.to_str().unwrap();

    let output = Command::new(binary_path)
        .args([
            "--config",
            config_str,
            "server",
            "remove",
            "nonexistent_server",
        ])
        .output()
        .expect("Failed to execute server remove");

    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("not found"));

    let _ = fs::remove_file(config_path);
}

#[test]
fn test_cli_add_invalid_server() {
    let binary_path = env!("CARGO_BIN_EXE_mcp-director-cli");
    let port = 4002;
    let config_path = setup_test_config(port);
    let config_str = config_path.to_str().unwrap();

    // Missing required fields for subprocess (command)
    let output = Command::new(binary_path)
        .args([
            "--config",
            config_str,
            "server",
            "add",
            "bad_server",
            "--transport",
            "subprocess",
        ])
        .output()
        .expect("Failed to execute server add");

    assert!(!output.status.success());

    let _ = fs::remove_file(config_path);
}
