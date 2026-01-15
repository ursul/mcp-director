use crate::notifications::{Notification, NotificationBus};
use mcp_director_protocol::aggregated::{
    AggregatedPrompt, AggregatedResource, AggregatedTool, ResourceTemplate,
};
use mcp_director_protocol::namespace::NamespaceStrategy;
use parking_lot::RwLock;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub struct Registry {
    tools: RwLock<HashMap<String, AggregatedTool>>,
    resources: RwLock<HashMap<String, AggregatedResource>>,
    prompts: RwLock<HashMap<String, AggregatedPrompt>>,
    resource_templates: RwLock<HashMap<String, ResourceTemplate>>,
    strategy: NamespaceStrategy,
    notification_bus: RwLock<Option<Arc<NotificationBus>>>,
}

impl Registry {
    pub fn new(strategy: NamespaceStrategy) -> Self {
        Self {
            tools: RwLock::new(HashMap::new()),
            resources: RwLock::new(HashMap::new()),
            prompts: RwLock::new(HashMap::new()),
            resource_templates: RwLock::new(HashMap::new()),
            strategy,
            notification_bus: RwLock::new(None),
        }
    }

    pub fn set_notification_bus(&self, bus: Arc<NotificationBus>) {
        let mut guard = self.notification_bus.write();
        *guard = Some(bus);
    }

    fn publish(&self, notification: Notification) {
        if let Some(bus) = self.notification_bus.read().as_ref() {
            bus.publish(notification);
        }
    }

    pub fn register_tools(&self, server_name: &str, tools: Vec<AggregatedTool>) {
        let mut tools_map = self.tools.write();
        let before_len = tools_map.len();
        tools_map.retain(|_, v| v.server_name != server_name);
        let mut changed = tools_map.len() != before_len;
        for mut tool in tools {
            let namespaced_name = self.strategy.format_name(server_name, &tool.original_name);
            tool.name = namespaced_name.clone();
            if tools_map.insert(namespaced_name, tool).is_some() {
                changed = true;
            }
        }
        if changed {
            self.publish(Notification::ToolsListChanged);
        }
    }

    pub fn list_tools(&self) -> Vec<AggregatedTool> {
        let tools_map = self.tools.read();
        tools_map.values().cloned().collect()
    }

    pub fn resolve_tool(&self, name: &str) -> Option<(String, String)> {
        let (server_name, original_name) = self.strategy.parse_name(name);
        if let Some(server) = server_name {
            Some((server, original_name))
        } else {
            // If the strategy is Flat or the name is without a prefix, we try to find it in the registry
            let tools_map = self.tools.read();
            tools_map
                .get(name)
                .map(|t| (t.server_name.clone(), t.original_name.clone()))
        }
    }

    pub fn register_resources(&self, server_name: &str, resources: Vec<AggregatedResource>) {
        let mut resources_map = self.resources.write();
        let previous_uris: HashSet<String> = resources_map
            .values()
            .filter(|resource| resource.server_name == server_name)
            .map(|resource| resource.uri.clone())
            .collect();
        let before_len = resources_map.len();
        resources_map.retain(|_, v| v.server_name != server_name);
        let mut changed = resources_map.len() != before_len;
        for mut resource in resources {
            let namespaced_uri = self
                .strategy
                .format_name(server_name, &resource.original_uri);
            resource.uri = namespaced_uri.clone();
            if resources_map.insert(namespaced_uri.clone(), resource).is_some() {
                changed = true;
            }
            if previous_uris.contains(&namespaced_uri) {
                self.publish(Notification::ResourceUpdated { uri: namespaced_uri });
            }
        }
        if changed {
            self.publish(Notification::ResourcesListChanged);
        }
    }

    pub fn list_resources(&self) -> Vec<AggregatedResource> {
        let resources_map = self.resources.read();
        resources_map.values().cloned().collect()
    }

    pub fn resolve_resource(&self, uri: &str) -> Option<(String, String)> {
        let (server_name, original_uri) = self.strategy.parse_name(uri);
        if let Some(server) = server_name {
            Some((server, original_uri))
        } else {
            let resources_map = self.resources.read();
            resources_map
                .get(uri)
                .map(|r| (r.server_name.clone(), r.original_uri.clone()))
        }
    }

    pub fn register_prompts(&self, server_name: &str, prompts: Vec<AggregatedPrompt>) {
        let mut prompts_map = self.prompts.write();
        let before_len = prompts_map.len();
        prompts_map.retain(|_, v| v.server_name != server_name);
        let mut changed = prompts_map.len() != before_len;
        for mut prompt in prompts {
            let namespaced_name = self
                .strategy
                .format_name(server_name, &prompt.original_name);
            prompt.name = namespaced_name.clone();
            if prompts_map.insert(namespaced_name, prompt).is_some() {
                changed = true;
            }
        }
        if changed {
            self.publish(Notification::PromptsListChanged);
        }
    }

    pub fn list_prompts(&self) -> Vec<AggregatedPrompt> {
        let prompts_map = self.prompts.read();
        prompts_map.values().cloned().collect()
    }

    pub fn resolve_prompt(&self, name: &str) -> Option<(String, String)> {
        let (server_name, original_name) = self.strategy.parse_name(name);
        if let Some(server) = server_name {
            Some((server, original_name))
        } else {
            let prompts_map = self.prompts.read();
            prompts_map
                .get(name)
                .map(|p| (p.server_name.clone(), p.original_name.clone()))
        }
    }

    pub fn register_resource_templates(
        &self,
        server_name: &str,
        templates: Vec<ResourceTemplate>,
    ) {
        let mut templates_map = self.resource_templates.write();
        templates_map.retain(|_, v| v.server_name != server_name);
        for mut template in templates {
            let namespaced = self
                .strategy
                .format_name(server_name, &template.original_uri_template);
            template.uri_template = namespaced.clone();
            templates_map.insert(namespaced, template);
        }
    }

    pub fn list_resource_templates(&self) -> Vec<ResourceTemplate> {
        let templates_map = self.resource_templates.read();
        templates_map.values().cloned().collect()
    }

    pub fn resolve_resource_template(&self, uri_template: &str) -> Option<(String, String)> {
        let (server_name, original_template) = self.strategy.parse_name(uri_template);
        if let Some(server) = server_name {
            Some((server, original_template))
        } else {
            let templates_map = self.resource_templates.read();
            templates_map
                .get(uri_template)
                .map(|t| (t.server_name.clone(), t.original_uri_template.clone()))
        }
    }

    pub fn unregister_server(&self, server_name: &str) {
        let mut tools_map = self.tools.write();
        tools_map.retain(|_, v| v.server_name != server_name);

        let mut resources_map = self.resources.write();
        resources_map.retain(|_, v| v.server_name != server_name);

        let mut prompts_map = self.prompts.write();
        prompts_map.retain(|_, v| v.server_name != server_name);

        let mut templates_map = self.resource_templates.write();
        templates_map.retain(|_, v| v.server_name != server_name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notifications::{Notification, NotificationBus};
    use serde_json::json;

    // ===================
    // Helper Functions
    // ===================

    fn make_tool(server: &str, name: &str) -> AggregatedTool {
        AggregatedTool {
            server_name: server.to_string(),
            original_name: name.to_string(),
            name: String::new(),
            title: None,
            description: None,
            input_schema: json!({}),
            icons: None,
        }
    }

    fn make_resource(server: &str, uri: &str) -> AggregatedResource {
        AggregatedResource {
            server_name: server.to_string(),
            original_uri: uri.to_string(),
            uri: String::new(),
            name: format!("Resource {}", uri),
            title: None,
            description: None,
            mime_type: None,
            icons: None,
        }
    }

    fn make_prompt(server: &str, name: &str) -> AggregatedPrompt {
        AggregatedPrompt {
            server_name: server.to_string(),
            original_name: name.to_string(),
            name: String::new(),
            title: None,
            description: None,
            arguments: None,
            icons: None,
        }
    }

    fn make_template(server: &str, template: &str) -> ResourceTemplate {
        ResourceTemplate {
            server_name: server.to_string(),
            original_uri_template: template.to_string(),
            uri_template: String::new(),
            name: format!("Template {}", template),
            title: None,
            description: None,
            mime_type: None,
            icons: None,
        }
    }

    // ===================
    // Constructor Tests
    // ===================

    #[test]
    fn test_new_with_prefix_strategy() {
        let registry = Registry::new(NamespaceStrategy::Prefix);
        assert!(registry.list_tools().is_empty());
        assert!(registry.list_resources().is_empty());
        assert!(registry.list_prompts().is_empty());
        assert!(registry.list_resource_templates().is_empty());
    }

    #[test]
    fn test_new_with_flat_strategy() {
        let registry = Registry::new(NamespaceStrategy::Flat);
        assert!(registry.list_tools().is_empty());
    }

    // ===================
    // Tools Tests
    // ===================

    #[test]
    fn test_registry_tools() {
        let registry = Registry::new(NamespaceStrategy::Prefix);
        let tool = AggregatedTool {
            server_name: "test-server".to_string(),
            original_name: "test-tool".to_string(),
            name: "".to_string(),
            title: None,
            description: None,
            input_schema: json!({}),
            icons: None,
        };

        registry.register_tools("test-server", vec![tool]);
        let tools = registry.list_tools();
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].name, "test_server__test_tool");

        let resolved = registry.resolve_tool("test_server__test_tool");
        assert_eq!(
            resolved,
            Some(("test_server".to_string(), "test_tool".to_string()))
        );
    }

    #[test]
    fn test_registry_resources() {
        let registry = Registry::new(NamespaceStrategy::Prefix);
        let resource = AggregatedResource {
            server_name: "test-server".to_string(),
            original_uri: "test://resource".to_string(),
            uri: "".to_string(),
            name: "Test Resource".to_string(),
            title: None,
            description: None,
            mime_type: None,
            icons: None,
        };

        registry.register_resources("test-server", vec![resource]);
        let resources = registry.list_resources();
        assert_eq!(resources.len(), 1);
        assert_eq!(resources[0].uri, "test_server__test:_resource");

        let resolved = registry.resolve_resource("test_server__test:_resource");
        assert_eq!(
            resolved,
            Some(("test_server".to_string(), "test:_resource".to_string()))
        );
    }

    #[test]
    fn test_registry_prompts() {
        let registry = Registry::new(NamespaceStrategy::Prefix);
        let prompt = AggregatedPrompt {
            server_name: "test-server".to_string(),
            original_name: "test-prompt".to_string(),
            name: "".to_string(),
            title: None,
            description: None,
            arguments: None,
            icons: None,
        };

        registry.register_prompts("test-server", vec![prompt]);
        let prompts = registry.list_prompts();
        assert_eq!(prompts.len(), 1);
        assert_eq!(prompts[0].name, "test_server__test_prompt");

        let resolved = registry.resolve_prompt("test_server__test_prompt");
        assert_eq!(
            resolved,
            Some(("test_server".to_string(), "test_prompt".to_string()))
        );
    }

    #[test]
    fn test_registry_flat_resolve() {
        let registry = Registry::new(NamespaceStrategy::Flat);
        let tool = AggregatedTool {
            server_name: "test-server".to_string(),
            original_name: "test-tool".to_string(),
            name: "test_tool".to_string(), // flat strategy still uses snake_case for tool name
            title: None,
            description: None,
            input_schema: json!({}),
            icons: None,
        };

        registry.register_tools("test-server", vec![tool]);
        let resolved = registry.resolve_tool("test_tool");
        assert_eq!(
            resolved,
            Some(("test-server".to_string(), "test-tool".to_string()))
        );
    }

    #[test]
    fn test_registry_unregister() {
        let registry = Registry::new(NamespaceStrategy::Prefix);
        let tool = AggregatedTool {
            server_name: "s1".to_string(),
            original_name: "t1".to_string(),
            name: "".to_string(),
            title: None,
            description: None,
            input_schema: json!({}),
            icons: None,
        };
        registry.register_tools("s1", vec![tool]);
        assert_eq!(registry.list_tools().len(), 1);

        registry.unregister_server("s1");
        assert_eq!(registry.list_tools().len(), 0);
    }

    #[test]
    fn test_registry_resolve_not_found() {
        let registry = Registry::new(NamespaceStrategy::Flat);
        assert_eq!(registry.resolve_tool("nonexistent"), None);
        assert_eq!(registry.resolve_resource("nonexistent"), None);
        assert_eq!(registry.resolve_prompt("nonexistent"), None);
    }

    #[test]
    fn test_registry_resource_templates() {
        let registry = Registry::new(NamespaceStrategy::Prefix);
        let template = ResourceTemplate {
            server_name: "test-server".to_string(),
            original_uri_template: "res://{id}".to_string(),
            uri_template: "".to_string(),
            name: "resource".to_string(),
            title: None,
            description: Some("desc".to_string()),
            mime_type: None,
            icons: None,
        };

        registry.register_resource_templates("test-server", vec![template]);
        let templates = registry.list_resource_templates();
        assert_eq!(templates.len(), 1);
        assert_eq!(templates[0].uri_template, "test_server__res:_{id}");

        let resolved = registry.resolve_resource_template("test_server__res:_{id}");
        assert_eq!(
            resolved,
            Some(("test_server".to_string(), "res:_{id}".to_string()))
        );
    }

    #[tokio::test]
    async fn test_registry_notifications() {
        let registry = Registry::new(NamespaceStrategy::Prefix);
        let bus = Arc::new(NotificationBus::new());
        registry.set_notification_bus(bus.clone());
        let mut rx = bus.subscribe();

        let tool = AggregatedTool {
            server_name: "s1".to_string(),
            original_name: "t1".to_string(),
            name: "".to_string(),
            title: None,
            description: None,
            input_schema: json!({}),
            icons: None,
        };
        registry.register_tools("s1", vec![tool.clone()]);
        registry.register_tools("s1", vec![tool]);

        let note = tokio::time::timeout(std::time::Duration::from_secs(1), rx.recv())
            .await
            .expect("notification timeout")
            .unwrap();
        assert!(matches!(note, Notification::ToolsListChanged));

        let resource = AggregatedResource {
            server_name: "s1".to_string(),
            original_uri: "res://1".to_string(),
            uri: "".to_string(),
            name: "r1".to_string(),
            title: None,
            description: None,
            mime_type: None,
            icons: None,
        };
        registry.register_resources("s1", vec![resource.clone()]);
        registry.register_resources("s1", vec![resource]);
        let mut saw_update = false;
        for _ in 0..2 {
            let note = tokio::time::timeout(std::time::Duration::from_secs(1), rx.recv())
                .await
                .expect("notification timeout")
                .unwrap();
            if matches!(note, Notification::ResourceUpdated { .. }) {
                saw_update = true;
                break;
            }
        }
        assert!(saw_update);
    }

    // ===================
    // Multiple Servers Tests
    // ===================

    #[test]
    fn test_multiple_servers_tools() {
        let registry = Registry::new(NamespaceStrategy::Prefix);

        registry.register_tools("server1", vec![make_tool("server1", "tool-a")]);
        registry.register_tools("server2", vec![make_tool("server2", "tool-b")]);
        registry.register_tools("server3", vec![make_tool("server3", "tool-c")]);

        let tools = registry.list_tools();
        assert_eq!(tools.len(), 3);

        assert!(registry.resolve_tool("server1__tool_a").is_some());
        assert!(registry.resolve_tool("server2__tool_b").is_some());
        assert!(registry.resolve_tool("server3__tool_c").is_some());
    }

    #[test]
    fn test_multiple_tools_same_server() {
        let registry = Registry::new(NamespaceStrategy::Prefix);

        let tools = vec![
            make_tool("srv", "tool1"),
            make_tool("srv", "tool2"),
            make_tool("srv", "tool3"),
        ];
        registry.register_tools("srv", tools);

        let listed = registry.list_tools();
        assert_eq!(listed.len(), 3);
    }

    #[test]
    fn test_replace_tools_for_server() {
        let registry = Registry::new(NamespaceStrategy::Prefix);

        // Register initial tools
        registry.register_tools("srv", vec![
            make_tool("srv", "old-tool1"),
            make_tool("srv", "old-tool2"),
        ]);
        assert_eq!(registry.list_tools().len(), 2);

        // Replace with new tools
        registry.register_tools("srv", vec![make_tool("srv", "new-tool")]);

        let tools = registry.list_tools();
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].original_name, "new-tool");
    }

    #[test]
    fn test_replace_tools_doesnt_affect_other_servers() {
        let registry = Registry::new(NamespaceStrategy::Prefix);

        registry.register_tools("server1", vec![make_tool("server1", "tool1")]);
        registry.register_tools("server2", vec![make_tool("server2", "tool2")]);

        // Replace server1's tools
        registry.register_tools("server1", vec![make_tool("server1", "new-tool")]);

        // Check list of tools
        let tools = registry.list_tools();
        assert_eq!(tools.len(), 2);

        // Check tools exist by looking at list
        let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
        assert!(names.contains(&"server2__tool2"));
        assert!(!names.contains(&"server1__tool1"));
        assert!(names.contains(&"server1__new_tool"));
    }

    // ===================
    // Namespace Strategy Tests
    // ===================

    #[test]
    fn test_prefix_strategy_formats_name() {
        let registry = Registry::new(NamespaceStrategy::Prefix);
        registry.register_tools("myserver", vec![make_tool("myserver", "mytool")]);

        let tools = registry.list_tools();
        assert_eq!(tools[0].name, "myserver__mytool");
    }

    #[test]
    fn test_flat_strategy_keeps_original_name() {
        let registry = Registry::new(NamespaceStrategy::Flat);
        registry.register_tools("myserver", vec![make_tool("myserver", "mytool")]);

        let tools = registry.list_tools();
        assert_eq!(tools[0].name, "mytool");
    }

    #[test]
    fn test_flat_strategy_resolve_by_original_name() {
        let registry = Registry::new(NamespaceStrategy::Flat);
        registry.register_tools("srv", vec![make_tool("srv", "my-tool")]);

        let resolved = registry.resolve_tool("my_tool");
        assert_eq!(resolved, Some(("srv".to_string(), "my-tool".to_string())));
    }

    // ===================
    // Resources Extended Tests
    // ===================

    #[test]
    fn test_multiple_resources_same_server() {
        let registry = Registry::new(NamespaceStrategy::Prefix);

        let resources = vec![
            make_resource("srv", "res://1"),
            make_resource("srv", "res://2"),
            make_resource("srv", "res://3"),
        ];
        registry.register_resources("srv", resources);

        assert_eq!(registry.list_resources().len(), 3);
    }

    #[test]
    fn test_replace_resources_for_server() {
        let registry = Registry::new(NamespaceStrategy::Prefix);

        registry.register_resources("srv", vec![make_resource("srv", "res://old")]);
        assert_eq!(registry.list_resources().len(), 1);

        registry.register_resources("srv", vec![make_resource("srv", "res://new")]);

        let resources = registry.list_resources();
        assert_eq!(resources.len(), 1);
        assert_eq!(resources[0].original_uri, "res://new");
    }

    // ===================
    // Prompts Extended Tests
    // ===================

    #[test]
    fn test_multiple_prompts_same_server() {
        let registry = Registry::new(NamespaceStrategy::Prefix);

        let prompts = vec![
            make_prompt("srv", "prompt1"),
            make_prompt("srv", "prompt2"),
        ];
        registry.register_prompts("srv", prompts);

        assert_eq!(registry.list_prompts().len(), 2);
    }

    #[test]
    fn test_replace_prompts_for_server() {
        let registry = Registry::new(NamespaceStrategy::Prefix);

        registry.register_prompts("srv", vec![make_prompt("srv", "old-prompt")]);
        registry.register_prompts("srv", vec![make_prompt("srv", "new-prompt")]);

        let prompts = registry.list_prompts();
        assert_eq!(prompts.len(), 1);
        assert_eq!(prompts[0].original_name, "new-prompt");
    }

    // ===================
    // Resource Templates Extended Tests
    // ===================

    #[test]
    fn test_multiple_templates_same_server() {
        let registry = Registry::new(NamespaceStrategy::Prefix);

        let templates = vec![
            make_template("srv", "tpl://{id}"),
            make_template("srv", "tpl://{name}"),
        ];
        registry.register_resource_templates("srv", templates);

        assert_eq!(registry.list_resource_templates().len(), 2);
    }

    #[test]
    fn test_replace_templates_for_server() {
        let registry = Registry::new(NamespaceStrategy::Prefix);

        registry.register_resource_templates("srv", vec![make_template("srv", "old://{x}")]);
        registry.register_resource_templates("srv", vec![make_template("srv", "new://{y}")]);

        let templates = registry.list_resource_templates();
        assert_eq!(templates.len(), 1);
        assert_eq!(templates[0].original_uri_template, "new://{y}");
    }

    #[test]
    fn test_resolve_template_flat_strategy() {
        let registry = Registry::new(NamespaceStrategy::Flat);
        registry.register_resource_templates("srv", vec![make_template("srv", "tpl://{id}")]);

        let resolved = registry.resolve_resource_template("tpl:_{id}");
        assert_eq!(resolved, Some(("srv".to_string(), "tpl://{id}".to_string())));
    }

    // ===================
    // Unregister Tests
    // ===================

    #[test]
    fn test_unregister_removes_all_types() {
        let registry = Registry::new(NamespaceStrategy::Prefix);

        registry.register_tools("srv", vec![make_tool("srv", "t1")]);
        registry.register_resources("srv", vec![make_resource("srv", "r1")]);
        registry.register_prompts("srv", vec![make_prompt("srv", "p1")]);
        registry.register_resource_templates("srv", vec![make_template("srv", "tpl")]);

        assert_eq!(registry.list_tools().len(), 1);
        assert_eq!(registry.list_resources().len(), 1);
        assert_eq!(registry.list_prompts().len(), 1);
        assert_eq!(registry.list_resource_templates().len(), 1);

        registry.unregister_server("srv");

        assert!(registry.list_tools().is_empty());
        assert!(registry.list_resources().is_empty());
        assert!(registry.list_prompts().is_empty());
        assert!(registry.list_resource_templates().is_empty());
    }

    #[test]
    fn test_unregister_nonexistent_server() {
        let registry = Registry::new(NamespaceStrategy::Prefix);
        registry.register_tools("srv1", vec![make_tool("srv1", "t1")]);

        // Should not panic
        registry.unregister_server("nonexistent");

        // Original tools should remain
        assert_eq!(registry.list_tools().len(), 1);
    }

    #[test]
    fn test_unregister_only_affects_target_server() {
        let registry = Registry::new(NamespaceStrategy::Prefix);

        registry.register_tools("srv1", vec![make_tool("srv1", "t1")]);
        registry.register_tools("srv2", vec![make_tool("srv2", "t2")]);

        registry.unregister_server("srv1");

        let tools = registry.list_tools();
        assert_eq!(tools.len(), 1);

        // Check by looking at list
        let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
        assert!(names.contains(&"srv2__t2"));
        assert!(!names.contains(&"srv1__t1"));
    }

    // ===================
    // Resolve Edge Cases
    // ===================

    #[test]
    fn test_resolve_tool_with_prefix_parses_name() {
        // Prefix strategy parses and returns server/name without checking registry
        let registry = Registry::new(NamespaceStrategy::Prefix);
        let resolved = registry.resolve_tool("unknown__tool");
        assert_eq!(resolved, Some(("unknown".to_string(), "tool".to_string())));
    }

    #[test]
    fn test_resolve_resource_with_prefix_parses_uri() {
        let registry = Registry::new(NamespaceStrategy::Prefix);
        let resolved = registry.resolve_resource("unknown__res:_data");
        assert_eq!(resolved, Some(("unknown".to_string(), "res:_data".to_string())));
    }

    #[test]
    fn test_resolve_prompt_with_prefix_parses_name() {
        let registry = Registry::new(NamespaceStrategy::Prefix);
        let resolved = registry.resolve_prompt("unknown__prompt");
        assert_eq!(resolved, Some(("unknown".to_string(), "prompt".to_string())));
    }

    #[test]
    fn test_resolve_template_with_prefix_parses_template() {
        let registry = Registry::new(NamespaceStrategy::Prefix);
        let resolved = registry.resolve_resource_template("unknown__tpl:_{id}");
        assert_eq!(resolved, Some(("unknown".to_string(), "tpl:_{id}".to_string())));
    }

    #[test]
    fn test_resolve_tool_flat_not_found() {
        // Flat strategy checks registry for unprefixed names
        let registry = Registry::new(NamespaceStrategy::Flat);
        assert!(registry.resolve_tool("nonexistent").is_none());
    }

    #[test]
    fn test_resolve_resource_flat_not_found() {
        let registry = Registry::new(NamespaceStrategy::Flat);
        assert!(registry.resolve_resource("nonexistent").is_none());
    }

    #[test]
    fn test_resolve_prompt_flat_not_found() {
        let registry = Registry::new(NamespaceStrategy::Flat);
        assert!(registry.resolve_prompt("nonexistent").is_none());
    }

    #[test]
    fn test_resolve_template_flat_not_found() {
        let registry = Registry::new(NamespaceStrategy::Flat);
        assert!(registry.resolve_resource_template("nonexistent").is_none());
    }

    // ===================
    // Concurrent Access Tests
    // ===================

    #[test]
    fn test_concurrent_reads() {
        use std::sync::Arc;
        use std::thread;

        let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
        registry.register_tools("srv", vec![make_tool("srv", "tool")]);

        let mut handles = vec![];
        for _ in 0..10 {
            let reg = registry.clone();
            handles.push(thread::spawn(move || {
                for _ in 0..100 {
                    let _ = reg.list_tools();
                    let _ = reg.resolve_tool("srv__tool");
                }
            }));
        }

        for h in handles {
            h.join().unwrap();
        }
    }

    #[test]
    fn test_concurrent_writes() {
        use std::sync::Arc;
        use std::thread;

        let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));

        let mut handles = vec![];
        for i in 0..10 {
            let reg = registry.clone();
            handles.push(thread::spawn(move || {
                let server = format!("server-{}", i);
                reg.register_tools(&server, vec![make_tool(&server, "tool")]);
            }));
        }

        for h in handles {
            h.join().unwrap();
        }

        assert_eq!(registry.list_tools().len(), 10);
    }

    // ===================
    // Empty Registration Tests
    // ===================

    #[test]
    fn test_register_empty_tools() {
        let registry = Registry::new(NamespaceStrategy::Prefix);
        registry.register_tools("srv", vec![]);
        assert!(registry.list_tools().is_empty());
    }

    #[test]
    fn test_register_empty_resources() {
        let registry = Registry::new(NamespaceStrategy::Prefix);
        registry.register_resources("srv", vec![]);
        assert!(registry.list_resources().is_empty());
    }

    #[test]
    fn test_register_empty_prompts() {
        let registry = Registry::new(NamespaceStrategy::Prefix);
        registry.register_prompts("srv", vec![]);
        assert!(registry.list_prompts().is_empty());
    }

    #[test]
    fn test_register_empty_templates() {
        let registry = Registry::new(NamespaceStrategy::Prefix);
        registry.register_resource_templates("srv", vec![]);
        assert!(registry.list_resource_templates().is_empty());
    }

    // ===================
    // Special Characters Tests
    // ===================

    #[test]
    fn test_tool_with_special_characters() {
        let registry = Registry::new(NamespaceStrategy::Prefix);
        registry.register_tools("my-server_1", vec![make_tool("my-server_1", "tool.name-v2")]);

        let tools = registry.list_tools();
        assert_eq!(tools.len(), 1);
        // "my-server_1" -> "my_server_1", "tool.name-v2" -> "tool_name_v2"
        assert!(registry.resolve_tool("my_server_1__tool_name_v2").is_some());
    }

    #[test]
    fn test_unicode_server_name() {
        let registry = Registry::new(NamespaceStrategy::Prefix);
        registry.register_tools("сервер", vec![make_tool("сервер", "инструмент")]);

        let tools = registry.list_tools();
        assert_eq!(tools.len(), 1);
        // Unicode characters pass through as-is (no uppercase conversion needed)
        assert!(registry.resolve_tool("сервер__инструмент").is_some());
    }
}
