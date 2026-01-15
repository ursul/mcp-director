use mcp_director_backends::pool::BackendPool;
use mcp_director_backends::subprocess::SubprocessBackend;
use mcp_director_backends::traits::Backend;
use mcp_director_config::schema::ProfileConfig;
use mcp_director_config::sqlite::Database;
use mcp_director_core::analytics::Analytics;
use mcp_director_core::profiles::ProfileManager;
use mcp_director_core::registry::Registry;
use mcp_director_core::router::Router;
use mcp_director_protocol::aggregated::AggregatedTool;
use mcp_director_protocol::namespace::NamespaceStrategy;
use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;

#[tokio::test]
async fn test_advanced_integration() {
    let mut root_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if root_path.ends_with("crates/mcp-director-core") {
        root_path.pop(); // crates
        root_path.pop(); // root
    }

    // 1. Setup Analytics (SQLite in-memory)
    let db = Database::new("sqlite::memory:").await.unwrap();
    let analytics = Arc::new(Analytics::new(db.pool().clone()));

    // 2. Setup Registry and Pool
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());

    // 3. Setup Profile with ACL
    let mut profiles = HashMap::new();
    profiles.insert(
        "test-profile".to_string(),
        ProfileConfig {
            tools_whitelist: vec!["mock__hello".to_string()],
            tools_blacklist: vec!["mock__secret".to_string()],
            log_requests: true,
            rate_limit: None,
            time_restriction: None,
            auth: None,
            allowed_projects: vec![],
            allow_all_servers: true,
        },
    );
    let pm = Arc::new(ProfileManager::new(profiles));
    let profile = pm.get_profile("test-profile").unwrap();

    // 4. Setup Router
    let router = Router::new(registry.clone(), pool.clone())
        .with_analytics(analytics.clone())
        .with_profiles(pm.clone());

    // 5. Setup Mock Backend
    let mut mock_server_path = root_path.clone();
    mock_server_path.push("tests/fixtures/mock_server.js");
    let mock_server_path_str = mock_server_path.to_str().unwrap().to_string();

    let backend = Arc::new(SubprocessBackend::new(
        "mock",
        "node",
        &[mock_server_path_str],
    ));
    backend.spawn().await.unwrap();
    backend.initialize().await.unwrap();
    pool.add_backend(backend.clone());

    // Register tools manually for mock backend
    registry.register_tools(
        "mock",
        vec![
            AggregatedTool {
                server_name: "mock".to_string(),
                original_name: "hello".to_string(),
                name: "".to_string(),
                title: None,
                description: None,
                input_schema: json!({}),
                icons: None,
            },
            AggregatedTool {
                server_name: "mock".to_string(),
                original_name: "secret".to_string(),
                name: "".to_string(),
                title: None,
                description: None,
                input_schema: json!({}),
                icons: None,
            },
            AggregatedTool {
                server_name: "mock".to_string(),
                original_name: "error".to_string(),
                name: "".to_string(),
                title: None,
                description: None,
                input_schema: json!({}),
                icons: None,
            },
        ],
    );

    // 6. Test ACL: Allow "mock__hello"
    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": "mock__hello",
            "arguments": {}
        }
    });
    let resp = router
        .handle_request(req, Some(profile.clone()), None)
        .await
        .unwrap()
        .unwrap();
    assert!(
        resp.get("result").is_some(),
        "Expected success for allowed tool"
    );
    assert_eq!(
        resp["result"]["content"][0]["text"],
        "Hello from mock server!"
    );

    // 7. Test ACL: Block "mock__secret" (in blacklist)
    let req = json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {
            "name": "mock__secret",
            "arguments": {}
        }
    });
    let resp = router
        .handle_request(req, Some(profile.clone()), None)
        .await
        .unwrap()
        .unwrap();
    assert!(
        resp.get("error").is_some(),
        "Expected error for blacklisted tool"
    );
    assert_eq!(resp["error"]["code"], -32602);

    // 8. Test ACL: Block "mock/unknown" (not in whitelist)
    let req = json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": {
            "name": "mock__error",
            "arguments": {}
        }
    });
    let resp = router
        .handle_request(req, Some(profile.clone()), None)
        .await
        .unwrap()
        .unwrap();
    assert!(
        resp.get("error").is_some(),
        "Expected error for tool not in whitelist"
    );

    // 9. Test Backend Error Forwarding
    // We use a request WITHOUT profile to test error forwarding from backend
    let req = json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "tools/call",
        "params": {
            "name": "mock__error",
            "arguments": {}
        }
    });
    let resp = router.handle_request(req, None, None).await;
    // Current implementation of SubprocessBackend returns Err(DirectorError::Backend) on JSON-RPC error
    assert!(
        resp.is_err(),
        "Expected error from backend to be propagated"
    );

    // 10. Test Analytics: Check if requests were logged
    // Give some time for background logging
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;

    let logs: Vec<(String, Option<String>)> =
        sqlx::query_as::<sqlx::Sqlite, (String, Option<String>)>(
            "SELECT method, profile_name FROM request_logs ORDER BY id",
        )
        .fetch_all(db.pool())
        .await
        .unwrap();

    assert!(logs.len() >= 3);
    assert_eq!(logs[0].0, "tools/call");
    assert_eq!(logs[0].1, Some("test-profile".to_string()));
}
