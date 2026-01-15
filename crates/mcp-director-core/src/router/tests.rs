use super::*;
use crate::profiles::ClientProfile;
use async_trait::async_trait;
use mcp_director_backends::traits::Backend;
use mcp_director_config::schema::ProfileConfig;
use mcp_director_protocol::aggregated::AggregatedTool;
use mcp_director_protocol::namespace::NamespaceStrategy;
use sqlx::SqlitePool;
use std::collections::{HashMap, HashSet};
use std::sync::Once;

struct MockBackend {
    name: String,
}

struct ErrorBackend {
    name: String,
}

#[async_trait]
impl Backend for MockBackend {
    fn name(&self) -> &str {
        &self.name
    }
    async fn initialize(&self) -> Result<Value> {
        Ok(json!({}))
    }
    async fn send_notification(&self, _method: &str, _params: Value) -> Result<()> {
        Ok(())
    }
    async fn send_response(
        &self,
        _id: Value,
        _result: Value,
        _error: Option<Value>,
    ) -> Result<()> {
        Ok(())
    }
    async fn cancel_request(&self, _request_id: &str, _reason: Option<&str>) -> Result<()> {
        Ok(())
    }
    async fn shutdown(&self) -> Result<()> {
        Ok(())
    }
    async fn is_healthy(&self) -> bool {
        true
    }
    async fn send_request(&self, method: &str, _params: Value) -> Result<Value> {
        if method == "tools/call" {
            Ok(json!({"content": [{"type": "text", "text": "hello"}]}))
        } else {
            Ok(json!({}))
        }
    }
    fn set_event_handler(
        &self,
        _handler: Option<Arc<dyn mcp_director_backends::traits::BackendEventHandler>>,
    ) {
    }
}

#[async_trait]
impl Backend for ErrorBackend {
    fn name(&self) -> &str {
        &self.name
    }
    async fn initialize(&self) -> Result<Value> {
        Ok(json!({}))
    }
    async fn send_notification(&self, _method: &str, _params: Value) -> Result<()> {
        Ok(())
    }
    async fn send_response(
        &self,
        _id: Value,
        _result: Value,
        _error: Option<Value>,
    ) -> Result<()> {
        Ok(())
    }
    async fn cancel_request(&self, _request_id: &str, _reason: Option<&str>) -> Result<()> {
        Ok(())
    }
    async fn shutdown(&self) -> Result<()> {
        Ok(())
    }
    async fn is_healthy(&self) -> bool {
        true
    }
    async fn send_request(&self, _method: &str, _params: Value) -> Result<Value> {
        Err(DirectorError::Protocol("backend failure".into()))
    }
    fn set_event_handler(
        &self,
        _handler: Option<Arc<dyn mcp_director_backends::traits::BackendEventHandler>>,
    ) {
    }
}

fn init_logging_once() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        mcp_director_shared::logging::init_logging("info");
    });
}

#[tokio::test]
async fn test_router_tools_list() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry.clone(), pool.clone());

    registry.register_tools(
        "s1",
        vec![AggregatedTool {
            server_name: "s1".to_string(),
            original_name: "t1".to_string(),
            name: "".to_string(),
            title: None,
            description: None,
            input_schema: json!({}),
            icons: None,
        }],
    );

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
    assert_eq!(resp["result"]["tools"][0]["name"], "s1__t1");
}

#[tokio::test]
async fn test_router_tools_call() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry.clone(), pool.clone());

    registry.register_tools(
        "s1",
        vec![AggregatedTool {
            server_name: "s1".to_string(),
            original_name: "t1".to_string(),
            name: "".to_string(),
            title: None,
            description: None,
            input_schema: json!({}),
            icons: None,
        }],
    );

    let backend = Arc::new(MockBackend {
        name: "s1".to_string(),
    });
    pool.add_backend(backend);

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": "s1__t1",
            "arguments": {}
        }
    });

    let resp = router
        .handle_request(req, None, None)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(resp["result"]["content"][0]["text"], "hello");
}

#[tokio::test]
async fn test_router_tools_call_disabled() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry.clone(), pool.clone());

    registry.register_tools(
        "s1",
        vec![AggregatedTool {
            server_name: "s1".to_string(),
            original_name: "t1".to_string(),
            name: "".to_string(),
            title: None,
            description: None,
            input_schema: json!({}),
            icons: None,
        }],
    );

    let backend = Arc::new(MockBackend {
        name: "s1".to_string(),
    });
    pool.add_backend(backend);

    let mut config = mcp_director_config::schema::Config::default();
    config.settings.disabled_tools = vec!["s1__t1".to_string()];
    router.reload_config(config).await.unwrap();

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": "s1__t1",
            "arguments": {}
        }
    });

    let resp = router
        .handle_request(req, None, None)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(resp["error"]["message"], "Tool disabled: s1__t1");
}

#[tokio::test]
async fn test_router_tools_call_profile_denied() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry.clone(), pool.clone());

    registry.register_tools(
        "s1",
        vec![AggregatedTool {
            server_name: "s1".to_string(),
            original_name: "t1".to_string(),
            name: "".to_string(),
            title: None,
            description: None,
            input_schema: json!({}),
            icons: None,
        }],
    );

    let backend = Arc::new(MockBackend {
        name: "s1".to_string(),
    });
    pool.add_backend(backend);

    let profile = Arc::new(ClientProfile::new(
        "restricted".to_string(),
        ProfileConfig {
            tools_whitelist: vec!["other/*".to_string()],
            tools_blacklist: vec![],
            log_requests: false,
            rate_limit: None,
            time_restriction: None,
            auth: None,
            allowed_projects: vec![],
            allow_all_servers: true,
        },
    ));

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": "s1__t1",
            "arguments": {}
        }
    });

    let resp = router
        .handle_request(req, Some(profile), None)
        .await
        .unwrap()
        .unwrap();
    assert!(resp["error"]["message"]
        .as_str()
        .unwrap_or_default()
        .contains("Access denied"));
}

#[tokio::test]
async fn test_router_unknown_method_resolves_client_request() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let id = Value::String("client-1".to_string());
    let rx = router.client_request_tracker.register(&id).unwrap();
    let response = json!({
        "jsonrpc": "2.0",
        "id": "client-1",
        "result": { "ok": true }
    });

    let handled = router
        .handle_request_with_session(response.clone(), None, None, Some("s1".to_string()))
        .await
        .unwrap();
    assert!(handled.is_none());
    let resolved = rx.await.unwrap();
    assert_eq!(resolved, response);
}

#[tokio::test]
async fn test_router_notification_paths() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let init_req = json!({
        "jsonrpc": "2.0",
        "method": "notifications/initialized"
    });
    let resp = router.handle_request(init_req, None, None).await.unwrap();
    assert!(resp.is_none());

    let cancel_req = json!({
        "jsonrpc": "2.0",
        "method": "notifications/cancelled",
        "params": { "requestId": "req-1" }
    });
    let resp = router
        .handle_request_with_session(cancel_req, None, None, Some("s1".to_string()))
        .await
        .unwrap();
    assert!(resp.is_none());
}

#[tokio::test]
async fn test_router_logging_set_level_success() {
    init_logging_once();
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "logging/setLevel",
        "params": { "level": "info" }
    });
    let resp = router
        .handle_request(req, None, None)
        .await
        .unwrap()
        .unwrap();
    assert!(resp.get("result").unwrap().is_object());
}

#[tokio::test]
async fn test_router_logging_set_level_missing_level() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "logging/setLevel",
        "params": {}
    });
    let err = router.handle_request(req, None, None).await.unwrap_err();
    assert!(err.to_string().contains("Missing level"));
}

#[tokio::test]
async fn test_router_resources_subscribe_requires_session() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "resources/subscribe",
        "params": { "uri": "res://1" }
    });
    let err = router.handle_request(req, None, None).await.unwrap_err();
    assert!(err.to_string().contains("requires a session"));
}

#[tokio::test]
async fn test_router_resources_subscribe_unsubscribe() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);
    router.register_session("session-1".to_string());

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "resources/subscribe",
        "params": { "uri": "res://1" }
    });
    let resp = router
        .handle_request_with_session(req, None, None, Some("session-1".to_string()))
        .await
        .unwrap()
        .unwrap();
    assert!(resp.get("result").unwrap().is_object());
    let subscribers = router.subscribers_for_resource("res://1");
    assert!(subscribers.contains(&"session-1".to_string()));

    router.unregister_session("session-1");
    let subscribers = router.subscribers_for_resource("res://1");
    assert!(subscribers.is_empty());
}

#[tokio::test]
async fn test_router_completion_complete_tool_not_allowed() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry.clone(), pool);

    registry.register_tools(
        "s1",
        vec![AggregatedTool {
            server_name: "s1".to_string(),
            original_name: "t1".to_string(),
            name: "".to_string(),
            title: None,
            description: None,
            input_schema: json!({}),
            icons: None,
        }],
    );

    let profile = Arc::new(ClientProfile::new(
        "restricted".to_string(),
        ProfileConfig {
            tools_whitelist: vec![],
            tools_blacklist: vec!["s1__t1".to_string()],
            log_requests: false,
            rate_limit: None,
            time_restriction: None,
            auth: None,
            allowed_projects: vec![],
            allow_all_servers: true,
        },
    ));

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "completion/complete",
        "params": { "ref": { "name": "s1__t1" } }
    });

    let resp = router
        .handle_request(req, Some(profile), None)
        .await
        .unwrap()
        .unwrap();
    assert!(resp["error"]["message"]
        .as_str()
        .unwrap_or_default()
        .contains("Access denied"));
}

#[tokio::test]
async fn test_router_completion_complete_template_not_found() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "completion/complete",
        "params": { "ref": { "uriTemplate": "unknown://t" } }
    });

    let err = router.handle_request(req, None, None).await.unwrap_err();
    assert!(err.to_string().contains("Template not found"));
}

#[tokio::test]
async fn test_router_completion_complete_tool_backend_failure() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry.clone(), pool.clone());

    registry.register_tools(
        "s1",
        vec![AggregatedTool {
            server_name: "s1".to_string(),
            original_name: "t1".to_string(),
            name: "".to_string(),
            title: None,
            description: None,
            input_schema: json!({}),
            icons: None,
        }],
    );

    pool.add_backend(Arc::new(ErrorBackend {
        name: "s1".to_string(),
    }));

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "completion/complete",
        "params": { "ref": { "name": "s1__t1" } }
    });

    let err = router.handle_request(req, None, None).await.unwrap_err();
    assert!(err.to_string().contains("backend failure"));
}

#[tokio::test]
async fn test_router_task_requests() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry.clone(), pool.clone());

    registry.register_tools(
        "s1",
        vec![AggregatedTool {
            server_name: "s1".to_string(),
            original_name: "t1".to_string(),
            name: "".to_string(),
            title: None,
            description: None,
            input_schema: json!({}),
            icons: None,
        }],
    );

    let backend = Arc::new(MockBackend {
        name: "s1".to_string(),
    });
    pool.add_backend(backend);

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": "s1__t1",
            "arguments": {},
            "task": { "name": "task-1" }
        }
    });

    let resp = router
        .handle_request(req, None, None)
        .await
        .unwrap()
        .unwrap();
    assert!(resp["result"]["taskId"].as_str().is_some());
}

#[tokio::test]
async fn test_router_request_tracker_cancelled() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry.clone(), pool.clone());

    registry.register_tools(
        "s1",
        vec![AggregatedTool {
            server_name: "s1".to_string(),
            original_name: "t1".to_string(),
            name: "".to_string(),
            title: None,
            description: None,
            input_schema: json!({}),
            icons: None,
        }],
    );

    let backend = Arc::new(MockBackend {
        name: "s1".to_string(),
    });
    pool.add_backend(backend);

    let session_id = "s1".to_string();
    router.register_session(session_id.clone());

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": "s1__t1",
            "arguments": {},
            "_meta": { "progressToken": "pt-1" }
        }
    });

    let response = router
        .handle_request_with_session(req, None, None, Some(session_id.clone()))
        .await
        .unwrap()
        .unwrap();
    assert!(response.get("result").unwrap().is_object());

    let req = json!({
        "jsonrpc": "2.0",
        "method": "notifications/cancelled",
        "params": { "requestId": 1 }
    });
    let resp = router
        .handle_request_with_session(req, None, None, Some(session_id))
        .await
        .unwrap();
    assert!(resp.is_none());
}

#[tokio::test]
async fn test_router_analytics_health_check() {
    let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
    sqlx::query(
        "CREATE TABLE request_logs (
            id INTEGER PRIMARY KEY,
            session_id TEXT,
            profile_name TEXT,
            method TEXT,
            params TEXT,
            response TEXT,
            error TEXT,
            latency_ms INTEGER
        )",
    )
    .execute(&pool)
    .await
    .unwrap();

    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool_backends = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool_backends).with_analytics(Arc::new(Analytics::new(pool)));
    assert_eq!(router.analytics_health().await, Some(true));
}

#[tokio::test]
async fn test_router_backend_status() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool.clone());

    pool.add_backend(Arc::new(MockBackend {
        name: "s1".to_string(),
    }));
    let status = router.get_backend_status("s1").await.unwrap();
    assert_eq!(status["status"], "healthy");

    let err = router.get_backend_status("missing").await.unwrap_err();
    assert!(err.to_string().contains("not found"));
}

#[tokio::test]
async fn test_router_add_and_remove_backend() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool.clone());

    router.add_backend(Arc::new(MockBackend {
        name: "s1".to_string(),
    }));
    assert_eq!(router.list_backends().len(), 1);

    router.remove_backend("s1").await.unwrap();
    assert_eq!(router.list_backends().len(), 0);
}

#[tokio::test]
async fn test_router_config_update_project_profile() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let profile_manager = Arc::new(ProfileManager::new(HashMap::new()));
    let project_manager = Arc::new(ProjectManager::new(HashMap::new()));
    let router = router
        .with_profiles(profile_manager)
        .with_projects(project_manager);

    let mut config = mcp_director_config::schema::Config::default();
    config
        .projects
        .insert("project-1".to_string(), Default::default());
    config
        .profiles
        .insert("profile-1".to_string(), ProfileConfig::default());

    router.reload_config(config).await.unwrap();
    assert!(router.list_projects().contains(&"project-1".to_string()));
    assert!(router.list_profiles().contains(&"profile-1".to_string()));
}

#[tokio::test]
async fn test_router_tools_list_respects_allowed_servers() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry.clone(), pool.clone());

    registry.register_tools(
        "s1",
        vec![AggregatedTool {
            server_name: "s1".to_string(),
            original_name: "t1".to_string(),
            name: "".to_string(),
            title: None,
            description: None,
            input_schema: json!({}),
            icons: None,
        }],
    );
    registry.register_tools(
        "s2",
        vec![AggregatedTool {
            server_name: "s2".to_string(),
            original_name: "t2".to_string(),
            name: "".to_string(),
            title: None,
            description: None,
            input_schema: json!({}),
            icons: None,
        }],
    );

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/list"
    });

    let allowed = HashSet::from(["s1".to_string()]);
    let resp = router
        .handle_request(req, None, Some(Arc::new(allowed)))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(resp["result"]["tools"].as_array().unwrap().len(), 1);
    assert_eq!(resp["result"]["tools"][0]["name"], "s1__t1");
}

// ===================
// Tasks Handler Tests
// ===================

use crate::tasks::TaskMetadata;

fn create_test_task(router: &Router, _label: &str) -> String {
    router.task_manager.create_task(
        "test/method".to_string(),
        json!({}),
        TaskMetadata::default(),
        None,
        None,
        None,
    )
}

#[tokio::test]
async fn test_handle_tasks_list_empty() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let resp = router
        .handle_tasks_list(Some(json!(1)), json!({}))
        .await
        .unwrap()
        .unwrap();

    assert_eq!(resp["result"]["tasks"].as_array().unwrap().len(), 0);
    assert_eq!(resp["result"]["total"], 0);
    assert_eq!(resp["result"]["page"], 1);
    assert_eq!(resp["result"]["pageSize"], 50);
}

#[tokio::test]
async fn test_handle_tasks_list_with_tasks() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    // Create some tasks
    create_test_task(&router, "task-1");
    create_test_task(&router, "task-2");

    let resp = router
        .handle_tasks_list(Some(json!(1)), json!({}))
        .await
        .unwrap()
        .unwrap();

    assert_eq!(resp["result"]["total"], 2);
}

#[tokio::test]
async fn test_handle_tasks_list_with_status_filter() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let _task1_id = create_test_task(&router, "task-1");
    let task2_id = create_test_task(&router, "task-2");
    router.task_manager.update_status(&task2_id, crate::tasks::TaskStatus::Running);

    let resp = router
        .handle_tasks_list(Some(json!(1)), json!({"status": "running"}))
        .await
        .unwrap()
        .unwrap();

    assert_eq!(resp["result"]["total"], 1);
}

#[tokio::test]
async fn test_handle_tasks_list_pagination() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    // Create 10 tasks
    for i in 0..10 {
        create_test_task(&router, &format!("task-{}", i));
    }

    let resp = router
        .handle_tasks_list(Some(json!(1)), json!({"page": 1, "pageSize": 3}))
        .await
        .unwrap()
        .unwrap();

    assert_eq!(resp["result"]["tasks"].as_array().unwrap().len(), 3);
    assert_eq!(resp["result"]["total"], 10);
    assert_eq!(resp["result"]["page"], 1);
    assert_eq!(resp["result"]["pageSize"], 3);
}

#[tokio::test]
async fn test_handle_tasks_list_page_beyond_total() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    create_test_task(&router, "task-1");

    let resp = router
        .handle_tasks_list(Some(json!(1)), json!({"page": 100, "pageSize": 10}))
        .await
        .unwrap()
        .unwrap();

    assert_eq!(resp["result"]["tasks"].as_array().unwrap().len(), 0);
    assert_eq!(resp["result"]["total"], 1);
}

#[tokio::test]
async fn test_handle_tasks_result_pending() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let task_id = create_test_task(&router, "task-1");

    let resp = router
        .handle_tasks_result(Some(json!(1)), json!({"taskId": task_id}))
        .await
        .unwrap()
        .unwrap();

    assert_eq!(resp["result"]["status"], "pending");
    assert_eq!(resp["result"]["message"], "Task is still running");
}

#[tokio::test]
async fn test_handle_tasks_result_running() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let task_id = create_test_task(&router, "task-1");
    router.task_manager.update_status(&task_id, crate::tasks::TaskStatus::Running);

    let resp = router
        .handle_tasks_result(Some(json!(1)), json!({"taskId": task_id}))
        .await
        .unwrap()
        .unwrap();

    assert_eq!(resp["result"]["status"], "running");
}

#[tokio::test]
async fn test_handle_tasks_result_completed() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let task_id = create_test_task(&router, "task-1");
    router.task_manager.update_status(&task_id, crate::tasks::TaskStatus::Completed);
    router.task_manager.set_result(&task_id, json!({"data": "result"}));

    let resp = router
        .handle_tasks_result(Some(json!(1)), json!({"taskId": task_id}))
        .await
        .unwrap()
        .unwrap();

    assert_eq!(resp["result"]["status"], "completed");
    assert_eq!(resp["result"]["result"]["data"], "result");
}

#[tokio::test]
async fn test_handle_tasks_result_failed() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let task_id = create_test_task(&router, "task-1");
    router.task_manager.update_status(&task_id, crate::tasks::TaskStatus::Failed);
    router.task_manager.set_error(&task_id, json!("Something went wrong"));

    let resp = router
        .handle_tasks_result(Some(json!(1)), json!({"taskId": task_id}))
        .await
        .unwrap()
        .unwrap();

    assert_eq!(resp["result"]["status"], "failed");
    assert_eq!(resp["result"]["error"], "Something went wrong");
}

#[tokio::test]
async fn test_handle_tasks_result_cancelled() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let task_id = create_test_task(&router, "task-1");
    router.task_manager.cancel_task(&task_id);

    let resp = router
        .handle_tasks_result(Some(json!(1)), json!({"taskId": task_id}))
        .await
        .unwrap()
        .unwrap();

    assert_eq!(resp["result"]["status"], "cancelled");
}

#[tokio::test]
async fn test_handle_tasks_result_not_found() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let err = router
        .handle_tasks_result(Some(json!(1)), json!({"taskId": "nonexistent"}))
        .await
        .unwrap_err();

    assert!(err.to_string().contains("not found"));
}

#[tokio::test]
async fn test_handle_tasks_result_missing_task_id() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let err = router
        .handle_tasks_result(Some(json!(1)), json!({}))
        .await
        .unwrap_err();

    assert!(err.to_string().contains("Missing taskId"));
}

#[tokio::test]
async fn test_handle_tasks_cancel_pending() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let task_id = create_test_task(&router, "task-1");

    let resp = router
        .handle_tasks_cancel(Some(json!(1)), json!({"taskId": task_id.clone()}), None)
        .await
        .unwrap()
        .unwrap();

    assert!(resp.get("result").is_some());

    // Verify task was cancelled
    let task = router.task_manager.get_task(&task_id).unwrap();
    assert!(matches!(task.status, crate::tasks::TaskStatus::Cancelled));
}

#[tokio::test]
async fn test_handle_tasks_cancel_running() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let task_id = create_test_task(&router, "task-1");
    router.task_manager.update_status(&task_id, crate::tasks::TaskStatus::Running);

    let resp = router
        .handle_tasks_cancel(Some(json!(1)), json!({"taskId": task_id}), None)
        .await
        .unwrap()
        .unwrap();

    assert!(resp.get("result").is_some());
}

#[tokio::test]
async fn test_handle_tasks_cancel_already_completed() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let task_id = create_test_task(&router, "task-1");
    router.task_manager.update_status(&task_id, crate::tasks::TaskStatus::Completed);

    let resp = router
        .handle_tasks_cancel(Some(json!(1)), json!({"taskId": task_id}), None)
        .await
        .unwrap()
        .unwrap();

    assert!(resp.get("error").is_some());
    assert_eq!(resp["error"]["message"], "Task is already completed");
}

#[tokio::test]
async fn test_handle_tasks_cancel_already_failed() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let task_id = create_test_task(&router, "task-1");
    router.task_manager.update_status(&task_id, crate::tasks::TaskStatus::Failed);

    let resp = router
        .handle_tasks_cancel(Some(json!(1)), json!({"taskId": task_id}), None)
        .await
        .unwrap()
        .unwrap();

    assert!(resp.get("error").is_some());
}

#[tokio::test]
async fn test_handle_tasks_cancel_already_cancelled() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let task_id = create_test_task(&router, "task-1");
    router.task_manager.cancel_task(&task_id);

    let resp = router
        .handle_tasks_cancel(Some(json!(1)), json!({"taskId": task_id}), None)
        .await
        .unwrap()
        .unwrap();

    assert!(resp.get("error").is_some());
}

#[tokio::test]
async fn test_handle_tasks_cancel_not_found() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let err = router
        .handle_tasks_cancel(Some(json!(1)), json!({"taskId": "nonexistent"}), None)
        .await
        .unwrap_err();

    assert!(err.to_string().contains("not found"));
}

#[tokio::test]
async fn test_handle_tasks_cancel_missing_task_id() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let err = router
        .handle_tasks_cancel(Some(json!(1)), json!({}), None)
        .await
        .unwrap_err();

    assert!(err.to_string().contains("Missing taskId"));
}

// ===================
// Lifecycle Tests
// ===================

#[tokio::test]
async fn test_reload_config_basic() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let config = mcp_director_config::schema::Config::default();
    let result = router.reload_config(config).await;
    assert!(result.is_ok());
}

#[tokio::test]
async fn test_reload_config_unsupported_protocol_version() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let mut config = mcp_director_config::schema::Config::default();
    config.settings.protocol_version = "1.0.0-invalid".to_string();

    let result = router.reload_config(config).await;
    assert!(result.is_err());
    assert!(result.unwrap_err().to_string().contains("Unsupported protocol version"));
}

#[tokio::test]
async fn test_reload_config_updates_task_ttl() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let mut config = mcp_director_config::schema::Config::default();
    config.settings.tasks.completed_task_ttl_secs = 3600;

    router.reload_config(config).await.unwrap();
    // TTL is set internally, we can verify no error occurred
}

#[tokio::test]
async fn test_reload_config_with_projects_and_profiles() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let profile_manager = Arc::new(ProfileManager::new(HashMap::new()));
    let project_manager = Arc::new(ProjectManager::new(HashMap::new()));
    let router = Router::new(registry, pool)
        .with_profiles(profile_manager)
        .with_projects(project_manager);

    let mut config = mcp_director_config::schema::Config::default();
    config.projects.insert("test-project".to_string(), Default::default());
    config.profiles.insert("test-profile".to_string(), ProfileConfig::default());

    router.reload_config(config).await.unwrap();
    assert!(router.list_projects().contains(&"test-project".to_string()));
    assert!(router.list_profiles().contains(&"test-profile".to_string()));
}

#[tokio::test]
async fn test_reload_config_removes_old_backends() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool.clone());

    // Add a mock backend
    pool.add_backend(Arc::new(MockBackend { name: "old-backend".to_string() }));
    assert_eq!(router.list_backends().len(), 1);

    // Reload with empty config (no servers)
    let config = mcp_director_config::schema::Config::default();
    router.reload_config(config).await.unwrap();

    // Backend should be removed
    assert_eq!(router.list_backends().len(), 0);
}

#[tokio::test]
async fn test_with_config_path() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let _router = Router::new(registry, pool)
        .with_config_path(std::path::PathBuf::from("/test/path/config.yaml"));

    // Config path is set internally, we verify no panic
}

#[tokio::test]
async fn test_with_analytics() {
    use sqlx::SqlitePool;

    let db_pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
    sqlx::query(
        "CREATE TABLE request_logs (
            id INTEGER PRIMARY KEY,
            session_id TEXT,
            profile_name TEXT,
            method TEXT,
            params TEXT,
            response TEXT,
            error TEXT,
            latency_ms INTEGER
        )",
    )
    .execute(&db_pool)
    .await
    .unwrap();

    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let analytics = Arc::new(crate::analytics::Analytics::new(db_pool));
    let router = Router::new(registry, pool).with_analytics(analytics);

    let health = router.analytics_health().await;
    assert_eq!(health, Some(true));
}

#[tokio::test]
async fn test_reload_from_file_no_path() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let result = router.reload_from_file().await;
    assert!(result.is_err());
    assert!(result.unwrap_err().to_string().contains("Config path not set"));
}

#[tokio::test]
async fn test_update_config_file_no_path() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let config = mcp_director_config::schema::Config::default();
    let result = router.update_config_file(config).await;
    assert!(result.is_err());
    assert!(result.unwrap_err().to_string().contains("Config path not set"));
}

#[tokio::test]
async fn test_add_project_no_config() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let result = router
        .add_project("test".to_string(), Default::default())
        .await;
    assert!(result.is_err());
    assert!(result.unwrap_err().to_string().contains("Config not loaded"));
}

#[tokio::test]
async fn test_remove_project_no_config() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let result = router.remove_project("test").await;
    assert!(result.is_err());
    assert!(result.unwrap_err().to_string().contains("Config not loaded"));
}

#[tokio::test]
async fn test_add_profile_no_config() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let result = router
        .add_profile("test".to_string(), ProfileConfig::default())
        .await;
    assert!(result.is_err());
    assert!(result.unwrap_err().to_string().contains("Config not loaded"));
}

#[tokio::test]
async fn test_remove_profile_no_config() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let result = router.remove_profile("test").await;
    assert!(result.is_err());
    assert!(result.unwrap_err().to_string().contains("Config not loaded"));
}

#[tokio::test]
async fn test_remove_backend_not_found() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let result = router.remove_backend("nonexistent").await;
    assert!(result.is_err());
    assert!(result.unwrap_err().to_string().contains("not found"));
}

#[tokio::test]
async fn test_get_backend_status_not_found() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let result = router.get_backend_status("nonexistent").await;
    assert!(result.is_err());
    assert!(result.unwrap_err().to_string().contains("not found"));
}

#[tokio::test]
async fn test_get_config_after_reload() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    // Initially no config
    assert!(router.get_config().is_none());

    // After reload, config should be available
    let mut config = mcp_director_config::schema::Config::default();
    config.settings.log_level = "debug".to_string();
    router.reload_config(config).await.unwrap();

    let loaded = router.get_config();
    assert!(loaded.is_some());
    assert_eq!(loaded.unwrap().settings.log_level, "debug");
}

#[tokio::test]
async fn test_reload_config_updates_disabled_tools() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry.clone(), pool);

    // Add a tool
    registry.register_tools(
        "s1",
        vec![AggregatedTool {
            server_name: "s1".to_string(),
            original_name: "tool1".to_string(),
            name: "".to_string(),
            title: None,
            description: None,
            input_schema: json!({}),
            icons: None,
        }],
    );

    // Reload with disabled tool
    let mut config = mcp_director_config::schema::Config::default();
    config.settings.disabled_tools = vec!["s1/tool1".to_string()];
    router.reload_config(config).await.unwrap();

    // Tool call should be rejected
    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": "s1/tool1", "arguments": {} }
    });
    let resp = router.handle_request(req, None, None).await.unwrap().unwrap();
    assert!(resp["error"]["message"].as_str().unwrap().contains("Tool disabled"));
}

// ===================
// Routing Tests
// ===================

#[tokio::test]
async fn test_handle_ping() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "ping"
    });

    let resp = router.handle_request(req, None, None).await.unwrap().unwrap();
    assert!(resp.get("result").is_some());
}

#[tokio::test]
async fn test_handle_ping_no_id() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let req = json!({
        "jsonrpc": "2.0",
        "method": "ping"
    });

    let resp = router.handle_request(req, None, None).await.unwrap();
    assert!(resp.is_none());
}

#[tokio::test]
async fn test_handle_initialize_success() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "test", "version": "1.0" }
        }
    });

    let resp = router.handle_request(req, None, None).await.unwrap().unwrap();
    assert!(resp.get("result").is_some());
    assert!(resp["result"]["serverInfo"]["name"].as_str().is_some());
}

#[tokio::test]
async fn test_handle_initialize_missing_protocol_version() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "capabilities": {},
            "clientInfo": { "name": "test", "version": "1.0" }
        }
    });

    let resp = router.handle_request(req, None, None).await.unwrap().unwrap();
    assert!(resp.get("error").is_some());
    assert!(resp["error"]["message"].as_str().unwrap().contains("Missing protocolVersion"));
}

#[tokio::test]
async fn test_handle_initialize_unsupported_protocol_version() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "9999-99-99",
            "capabilities": {},
            "clientInfo": { "name": "test", "version": "1.0" }
        }
    });

    let resp = router.handle_request(req, None, None).await.unwrap().unwrap();
    assert!(resp.get("error").is_some());
    assert!(resp["error"]["message"].as_str().unwrap().contains("Unsupported protocol version"));
}

#[tokio::test]
async fn test_handle_method_not_found() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "unknown/method"
    });

    let resp = router.handle_request(req, None, None).await.unwrap().unwrap();
    assert!(resp.get("error").is_some());
    assert_eq!(resp["error"]["code"], -32601);
    assert!(resp["error"]["message"].as_str().unwrap().contains("Method not found"));
}

#[tokio::test]
async fn test_handle_method_not_found_no_id() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let req = json!({
        "jsonrpc": "2.0",
        "method": "unknown/method"
    });

    let resp = router.handle_request(req, None, None).await.unwrap();
    assert!(resp.is_none());
}

#[tokio::test]
async fn test_handle_resources_list_empty() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "resources/list"
    });

    let resp = router.handle_request(req, None, None).await.unwrap().unwrap();
    assert!(resp.get("result").is_some());
    assert!(resp["result"]["resources"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn test_handle_prompts_list_empty() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "prompts/list"
    });

    let resp = router.handle_request(req, None, None).await.unwrap().unwrap();
    assert!(resp.get("result").is_some());
    assert!(resp["result"]["prompts"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn test_handle_resources_templates_list_empty() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "resources/templates/list"
    });

    let resp = router.handle_request(req, None, None).await.unwrap().unwrap();
    assert!(resp.get("result").is_some());
    assert!(resp["result"]["templates"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn test_handle_resources_read_not_found() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "resources/read",
        "params": { "uri": "unknown://resource" }
    });

    let resp = router.handle_request(req, None, None).await.unwrap().unwrap();
    assert!(resp.get("error").is_some());
    assert!(resp["error"]["message"].as_str().unwrap().contains("not found"));
}

#[tokio::test]
async fn test_handle_prompts_get_not_found() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "prompts/get",
        "params": { "name": "unknown__prompt" }
    });

    // This returns an error because backend is not found
    let err = router.handle_request(req, None, None).await.unwrap_err();
    assert!(err.to_string().contains("not found"));
}

#[tokio::test]
async fn test_handle_tools_list_with_pagination() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry.clone(), pool);

    // Add multiple tools
    for i in 0..10 {
        registry.register_tools(
            &format!("s{}", i),
            vec![AggregatedTool {
                server_name: format!("s{}", i),
                original_name: format!("tool{}", i),
                name: "".to_string(),
                title: None,
                description: None,
                input_schema: json!({}),
                icons: None,
            }],
        );
    }

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/list",
        "params": {}
    });

    let resp = router.handle_request(req, None, None).await.unwrap().unwrap();
    assert_eq!(resp["result"]["tools"].as_array().unwrap().len(), 10);
}

#[tokio::test]
async fn test_handle_tools_call_not_found() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": "unknown__tool", "arguments": {} }
    });

    // This returns an error because backend is not found
    let err = router.handle_request(req, None, None).await.unwrap_err();
    assert!(err.to_string().contains("not found"));
}

#[tokio::test]
async fn test_handle_notification_without_method_returns_none() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    let req = json!({
        "jsonrpc": "2.0"
    });

    let resp = router.handle_request(req, None, None).await.unwrap();
    assert!(resp.is_none());
}

#[tokio::test]
async fn test_handle_response_resolves_pending_request() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry, pool);

    // Register a pending request
    let id = Value::String("req-1".to_string());
    let rx = router.client_request_tracker.register(&id).unwrap();

    // Send a response
    let response = json!({
        "jsonrpc": "2.0",
        "id": "req-1",
        "result": { "data": "test" }
    });

    let handled = router
        .handle_request_with_session(response.clone(), None, None, Some("session-1".to_string()))
        .await
        .unwrap();
    assert!(handled.is_none());

    // The receiver should get the response
    let resolved = rx.await.unwrap();
    assert_eq!(resolved["result"]["data"], "test");
}

#[tokio::test]
async fn test_handle_tools_call_with_profile_whitelist() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Router::new(registry.clone(), pool.clone());

    registry.register_tools(
        "s1",
        vec![AggregatedTool {
            server_name: "s1".to_string(),
            original_name: "allowed_tool".to_string(),
            name: "".to_string(),
            title: None,
            description: None,
            input_schema: json!({}),
            icons: None,
        }],
    );

    pool.add_backend(Arc::new(MockBackend { name: "s1".to_string() }));

    let profile = Arc::new(ClientProfile::new(
        "test".to_string(),
        ProfileConfig {
            tools_whitelist: vec!["s1__*".to_string()],
            tools_blacklist: vec![],
            log_requests: false,
            rate_limit: None,
            time_restriction: None,
            auth: None,
            allowed_projects: vec![],
            allow_all_servers: true,
        },
    ));

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": "s1__allowed_tool", "arguments": {} }
    });

    let resp = router.handle_request(req, Some(profile), None).await.unwrap().unwrap();
    assert!(resp.get("result").is_some());
}
