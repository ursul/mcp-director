use mcp_director_backends::pool::BackendPool;
use mcp_director_config::schema::{
    AuthSettings, Config, HttpSettings, Settings, StdioSettings, TaskSettings, WebSettings,
    DEFAULT_PROTOCOL_VERSION,
};
use mcp_director_core::registry::Registry;
use mcp_director_core::router::Router;
use mcp_director_protocol::namespace::NamespaceStrategy;
use mcp_director_shared::events::DirectorEvent;
use std::collections::HashMap;
use std::sync::Arc;

#[tokio::test]
async fn test_event_broadcasting() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());
    let router = Arc::new(Router::new(registry, pool));

    let mut receiver = router.events().subscribe();

    let config = Config {
        version: "1.0".to_string(),
        settings: Settings {
            log_level: "info".to_string(),
            namespace_strategy: NamespaceStrategy::Prefix,
            protocol_version: DEFAULT_PROTOCOL_VERSION.to_string(),
            default_project: None,
            http: HttpSettings {
                enabled: false,
                host: "127.0.0.1".to_string(),
                port: 0,
                ..Default::default()
            },
            tasks: TaskSettings::default(),
            stdio: StdioSettings { enabled: true },
            web: WebSettings { enabled: false },
            auth: AuthSettings::default(),
            disabled_tools: Vec::new(),
        },
        servers: HashMap::new(),
        projects: HashMap::new(),
        profiles: HashMap::new(),
    };

    router.reload_config(config).await.unwrap();

    let event = receiver.recv().await.unwrap();
    match event {
        DirectorEvent::ConfigReloaded => {}
        _ => panic!("Expected ConfigReloaded event"),
    }
}
