use mcp_director_backends::pool::BackendPool;
use mcp_director_backends::subprocess::SubprocessBackend;
use mcp_director_backends::traits::Backend;
use mcp_director_config::loader::load_config;
use mcp_director_core::registry::Registry;
use mcp_director_core::router::Router;
use mcp_director_protocol::aggregated::{AggregatedPrompt, AggregatedResource, AggregatedTool};
use serde_json::json;
use std::sync::Arc;

#[tokio::test]
async fn test_full_stdio_flow() {
    let mut root_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if root_path.ends_with("crates/mcp-director-core") {
        root_path.pop(); // crates
        root_path.pop(); // root
    }

    let mut config_path = root_path.clone();
    config_path.push("tests/fixtures/integration_config.yaml");

    let config = load_config(&config_path).unwrap();

    let registry = Arc::new(Registry::new(config.settings.namespace_strategy));
    let pool = Arc::new(BackendPool::new());

    let mut mock_server_path = root_path.clone();
    mock_server_path.push("tests/fixtures/mock_server.js");

    for (name, server_config) in &config.servers {
        let command = server_config.command.as_ref().unwrap();
        // Use absolute path to mock server
        let args = vec![mock_server_path.to_str().unwrap().to_string()];

        let backend = Arc::new(SubprocessBackend::new(name, command, &args));
        backend.spawn().await.unwrap();
        backend.initialize().await.unwrap();
        pool.add_backend(backend.clone());

        // Manual tool registration for test (in real app it's in a loop)
        let tools_val = backend.send_request("tools/list", json!({})).await.unwrap();
        let tools_list = tools_val.get("tools").and_then(|v| v.as_array()).unwrap();
        let tools: Vec<AggregatedTool> = tools_list
            .iter()
            .map(|t| AggregatedTool {
                server_name: name.clone(),
                original_name: t.get("name").unwrap().as_str().unwrap().to_string(),
                name: "".to_string(),
                title: None,
                description: None,
                input_schema: json!({}),
                icons: None,
            })
            .collect();
        registry.register_tools(name, tools);

        // Manual resource registration
        let resources_val = backend
            .send_request("resources/list", json!({}))
            .await
            .unwrap();
        let resources_list = resources_val
            .get("resources")
            .and_then(|v| v.as_array())
            .unwrap();
        let resources: Vec<AggregatedResource> = resources_list
            .iter()
            .map(|r| AggregatedResource {
                server_name: name.clone(),
                original_uri: r.get("uri").unwrap().as_str().unwrap().to_string(),
                uri: "".to_string(),
                name: r.get("name").unwrap().as_str().unwrap().to_string(),
                title: None,
                description: None,
                mime_type: None,
                icons: None,
            })
            .collect();
        registry.register_resources(name, resources);

        // Manual prompt registration
        let prompts_val = backend
            .send_request("prompts/list", json!({}))
            .await
            .unwrap();
        let prompts_list = prompts_val
            .get("prompts")
            .and_then(|v| v.as_array())
            .unwrap();
        let prompts: Vec<AggregatedPrompt> = prompts_list
            .iter()
            .map(|p| AggregatedPrompt {
                server_name: name.clone(),
                original_name: p.get("name").unwrap().as_str().unwrap().to_string(),
                name: "".to_string(),
                title: None,
                description: None,
                arguments: None,
                icons: None,
            })
            .collect();
        registry.register_prompts(name, prompts);
    }

    let router = Arc::new(Router::new(registry, pool));

    // Simulate tools/list
    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/list"
    });
    let resp = router
        .handle_request(req, None, None)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(resp["result"]["tools"][0]["name"], "mock__hello");

    // Simulate tools/call
    let req = json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {
            "name": "mock__hello",
            "arguments": {}
        }
    });
    let resp = router
        .handle_request(req, None, None)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        resp["result"]["content"][0]["text"],
        "Hello from mock server!"
    );

    // Simulate resources/list
    let req = json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "resources/list"
    });
    let resp = router
        .handle_request(req, None, None)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        resp["result"]["resources"][0]["uri"],
        "mock__test:_resource"
    );

    // Simulate prompts/list
    let req = json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "prompts/list"
    });
    let resp = router
        .handle_request(req, None, None)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(resp["result"]["prompts"][0]["name"], "mock__test_prompt");
}
