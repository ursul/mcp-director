use mcp_director_backends::pool::BackendPool;
use mcp_director_config::loader::load_config;
use mcp_director_core::projects::ProjectManager;
use mcp_director_core::registry::Registry;
use mcp_director_core::router::Router;
use std::sync::Arc;

#[tokio::test]
async fn test_hot_reload() {
    let mut root_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if root_path.ends_with("crates/mcp-director-core") {
        root_path.pop(); // crates
        root_path.pop(); // root
    }

    let mut config_path = root_path.clone();
    config_path.push("tests/fixtures/integration_config.yaml");

    let mut config = load_config(&config_path).unwrap();

    // Fix paths for mock server
    let mut mock_server_path = root_path.clone();
    mock_server_path.push("tests/fixtures/mock_server.js");
    let mock_server_path_str = mock_server_path.to_str().unwrap().to_string();

    for server in config.servers.values_mut() {
        if server.transport == "subprocess" {
            server.args = Some(vec![mock_server_path_str.clone()]);
        }
    }

    let registry = Arc::new(Registry::new(config.settings.namespace_strategy));
    let pool = Arc::new(BackendPool::new());
    let pm = Arc::new(ProjectManager::new(config.projects.clone()));

    let router = Router::new(registry.clone(), pool.clone()).with_projects(pm.clone());

    router.reload_config(config.clone()).await.unwrap();

    assert_eq!(pm.list_projects().len(), config.projects.len());

    // Check backends are loaded
    let backends = router.list_backends();
    assert!(!backends.is_empty(), "Backends should be loaded");

    // Check tools are registered (give some time for discovery)
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let tools = router.list_tools();
    assert!(!tools.is_empty(), "Tools should be registered");

    // Test hot removal
    let mut new_config = config.clone();
    if let Some(server_name) = new_config.servers.keys().next().cloned() {
        new_config.servers.remove(&server_name);
        router.reload_config(new_config).await.unwrap();

        let backends = router.list_backends();
        assert!(
            !backends.contains(&server_name),
            "Backend {} should be removed",
            server_name
        );

        let tools = router.list_tools();
        assert!(
            tools.iter().all(|t| t.server_name != server_name),
            "Tools for {} should be removed",
            server_name
        );
    }
}
