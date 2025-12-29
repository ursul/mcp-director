use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use mcp_director_backends::pool::BackendPool;
use mcp_director_config::schema::Config;
use mcp_director_core::profiles::ProfileManager;
use mcp_director_core::projects::ProjectManager;
use mcp_director_core::registry::Registry;
use mcp_director_core::router::Router;
use mcp_director_transport::http::HttpTransport;
use serde_json::{json, Value};

fn temp_config_path() -> PathBuf {
    let mut path = std::env::temp_dir();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    path.push(format!("mcp-director-http-api-e2e-{}.yaml", stamp));
    path
}

#[tokio::test]
async fn test_http_api_auth_and_projects() {
    let config_path = temp_config_path();
    let mut config = Config::default();
    config.settings.auth.enabled = true;
    config.settings.auth.username = "admin".to_string();
    config.settings.auth.password_hash = bcrypt::hash("secret", bcrypt::DEFAULT_COST).unwrap();
    config.settings.http.enabled = true;

    mcp_director_config::loader::save_config(&config_path, &config).unwrap();

    let registry = Arc::new(Registry::new(config.settings.namespace_strategy));
    let pool = Arc::new(BackendPool::new());
    let profile_manager = Arc::new(ProfileManager::new(config.profiles.clone()));
    let project_manager = Arc::new(ProjectManager::new(config.projects.clone()));

    let router = Router::new(registry, pool)
        .with_profiles(profile_manager)
        .with_projects(project_manager)
        .with_config_path(config_path.clone());
    router.reload_config(config.clone()).await.unwrap();
    let router = Arc::new(router);

    let listener = match tokio::net::TcpListener::bind("127.0.0.1:0").await {
        Ok(listener) => listener,
        Err(err) => {
            eprintln!("Skipping HTTP API e2e test: {}", err);
            let _ = std::fs::remove_file(&config_path);
            return;
        }
    };
    let addr = match listener.local_addr() {
        Ok(addr) => addr,
        Err(err) => {
            eprintln!("Skipping HTTP API e2e test: {}", err);
            let _ = std::fs::remove_file(&config_path);
            return;
        }
    };
    drop(listener);

    let transport = HttpTransport::new(&addr.to_string());
    let router_clone = router.clone();
    tokio::spawn(async move {
        transport.run(router_clone, None).await.unwrap();
    });

    tokio::time::sleep(Duration::from_millis(150)).await;

    let client = reqwest::Client::new();
    let base_url = format!("http://{}", addr);

    let unauth = client
        .get(format!("{}/api/config", base_url))
        .send()
        .await
        .unwrap();
    assert_eq!(unauth.status(), reqwest::StatusCode::UNAUTHORIZED);

    let auth_header = format!("Basic {}", STANDARD.encode("admin:secret"));
    let config_resp: Value = client
        .get(format!("{}/api/config", base_url))
        .header(reqwest::header::AUTHORIZATION, auth_header.clone())
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(config_resp["status"], "ok");

    let project_payload = json!({
        "name": "alpha",
        "config": {
            "servers": [],
            "overrides": {}
        }
    });
    let add_project_resp: Value = client
        .post(format!("{}/api/projects", base_url))
        .header(reqwest::header::AUTHORIZATION, auth_header.clone())
        .json(&project_payload)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(add_project_resp["status"], "ok");

    let projects_resp: Value = client
        .get(format!("{}/api/projects", base_url))
        .header(reqwest::header::AUTHORIZATION, auth_header)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(projects_resp["projects"]
        .as_array()
        .unwrap()
        .contains(&Value::String("alpha".to_string())));

    let _ = std::fs::remove_file(&config_path);
}
