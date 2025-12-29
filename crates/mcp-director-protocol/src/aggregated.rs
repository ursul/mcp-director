use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Icon {
    pub src: String,
    #[serde(rename = "mimeType", skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sizes: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AggregatedTool {
    #[serde(skip)]
    pub server_name: String,
    #[serde(skip)]
    pub original_name: String,
    pub name: String, // namespaced name
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub description: Option<String>,
    #[serde(rename = "inputSchema")]
    pub input_schema: serde_json::Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icons: Option<Vec<Icon>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AggregatedResource {
    #[serde(skip)]
    pub server_name: String,
    #[serde(skip)]
    pub original_uri: String,
    pub uri: String, // namespaced uri
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub description: Option<String>,
    #[serde(rename = "mimeType")]
    pub mime_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icons: Option<Vec<Icon>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AggregatedPrompt {
    #[serde(skip)]
    pub server_name: String,
    #[serde(skip)]
    pub original_name: String,
    pub name: String, // namespaced name
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub description: Option<String>,
    pub arguments: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icons: Option<Vec<Icon>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceTemplate {
    #[serde(skip)]
    pub server_name: String,
    #[serde(skip)]
    pub original_uri_template: String,
    #[serde(rename = "uriTemplate")]
    pub uri_template: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub description: Option<String>,
    #[serde(rename = "mimeType", skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icons: Option<Vec<Icon>>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_icon_serialization_full() {
        let icon = Icon {
            src: "https://example.com/icon.png".to_string(),
            mime_type: Some("image/png".to_string()),
            sizes: Some(vec!["32x32".to_string(), "64x64".to_string()]),
            theme: Some("dark".to_string()),
        };

        let json = serde_json::to_value(&icon).unwrap();
        assert_eq!(json["src"], "https://example.com/icon.png");
        assert_eq!(json["mimeType"], "image/png");
        assert_eq!(json["sizes"], json!(["32x32", "64x64"]));
        assert_eq!(json["theme"], "dark");
    }

    #[test]
    fn test_icon_serialization_minimal() {
        let icon = Icon {
            src: "icon.svg".to_string(),
            mime_type: None,
            sizes: None,
            theme: None,
        };

        let json = serde_json::to_value(&icon).unwrap();
        assert_eq!(json["src"], "icon.svg");
        assert!(json.get("mimeType").is_none());
        assert!(json.get("sizes").is_none());
        assert!(json.get("theme").is_none());
    }

    #[test]
    fn test_icon_deserialization() {
        let json = json!({
            "src": "test.png",
            "mimeType": "image/png",
            "sizes": ["16x16"],
            "theme": "light"
        });

        let icon: Icon = serde_json::from_value(json).unwrap();
        assert_eq!(icon.src, "test.png");
        assert_eq!(icon.mime_type, Some("image/png".to_string()));
        assert_eq!(icon.sizes, Some(vec!["16x16".to_string()]));
        assert_eq!(icon.theme, Some("light".to_string()));
    }

    #[test]
    fn test_aggregated_tool_skipped_fields() {
        let tool = AggregatedTool {
            server_name: "backend-server".to_string(),
            original_name: "my_tool".to_string(),
            name: "backend__my_tool".to_string(),
            title: Some("My Tool".to_string()),
            description: Some("A test tool".to_string()),
            input_schema: json!({"type": "object"}),
            icons: None,
        };

        let json = serde_json::to_value(&tool).unwrap();

        // Skipped fields should not be present
        assert!(json.get("server_name").is_none());
        assert!(json.get("original_name").is_none());

        // Regular fields should be present
        assert_eq!(json["name"], "backend__my_tool");
        assert_eq!(json["title"], "My Tool");
        assert_eq!(json["description"], "A test tool");
        assert_eq!(json["inputSchema"], json!({"type": "object"}));
    }

    #[test]
    fn test_aggregated_tool_roundtrip() {
        let json = json!({
            "name": "server__tool",
            "title": "Tool Title",
            "description": "Tool description",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "arg1": {"type": "string"}
                }
            },
            "icons": [{
                "src": "tool-icon.png",
                "mimeType": "image/png"
            }]
        });

        let tool: AggregatedTool = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(tool.name, "server__tool");
        assert_eq!(tool.server_name, ""); // Default for skipped field
        assert_eq!(tool.original_name, ""); // Default for skipped field
        assert!(tool.icons.is_some());
        assert_eq!(tool.icons.as_ref().unwrap().len(), 1);
    }

    #[test]
    fn test_aggregated_resource_skipped_fields() {
        let resource = AggregatedResource {
            server_name: "data-server".to_string(),
            original_uri: "file:///data.txt".to_string(),
            uri: "data-server://file:///data.txt".to_string(),
            name: "Data File".to_string(),
            title: Some("Data File Title".to_string()),
            description: Some("A data file".to_string()),
            mime_type: Some("text/plain".to_string()),
            icons: None,
        };

        let json = serde_json::to_value(&resource).unwrap();

        // Skipped fields should not be present
        assert!(json.get("server_name").is_none());
        assert!(json.get("original_uri").is_none());

        // Regular fields should be present with correct renames
        assert_eq!(json["uri"], "data-server://file:///data.txt");
        assert_eq!(json["name"], "Data File");
        assert_eq!(json["mimeType"], "text/plain");
    }

    #[test]
    fn test_aggregated_resource_roundtrip() {
        let json = json!({
            "uri": "server://resource",
            "name": "Resource Name",
            "title": "Resource Title",
            "description": "Resource description",
            "mimeType": "application/json"
        });

        let resource: AggregatedResource = serde_json::from_value(json).unwrap();
        assert_eq!(resource.uri, "server://resource");
        assert_eq!(resource.name, "Resource Name");
        assert_eq!(resource.mime_type, Some("application/json".to_string()));
        assert_eq!(resource.server_name, ""); // Default for skipped field
        assert_eq!(resource.original_uri, ""); // Default for skipped field
    }

    #[test]
    fn test_aggregated_prompt_skipped_fields() {
        let prompt = AggregatedPrompt {
            server_name: "prompt-server".to_string(),
            original_name: "greet".to_string(),
            name: "prompt-server__greet".to_string(),
            title: Some("Greeting Prompt".to_string()),
            description: Some("A greeting prompt".to_string()),
            arguments: Some(json!([{"name": "name", "required": true}])),
            icons: None,
        };

        let json = serde_json::to_value(&prompt).unwrap();

        // Skipped fields should not be present
        assert!(json.get("server_name").is_none());
        assert!(json.get("original_name").is_none());

        // Regular fields should be present
        assert_eq!(json["name"], "prompt-server__greet");
        assert_eq!(json["title"], "Greeting Prompt");
        assert_eq!(json["arguments"], json!([{"name": "name", "required": true}]));
    }

    #[test]
    fn test_aggregated_prompt_roundtrip() {
        let json = json!({
            "name": "server__prompt",
            "description": "A prompt",
            "arguments": [
                {"name": "arg1", "required": true},
                {"name": "arg2", "required": false}
            ]
        });

        let prompt: AggregatedPrompt = serde_json::from_value(json).unwrap();
        assert_eq!(prompt.name, "server__prompt");
        assert_eq!(prompt.description, Some("A prompt".to_string()));
        assert!(prompt.arguments.is_some());
        assert_eq!(prompt.server_name, ""); // Default for skipped field
    }

    #[test]
    fn test_resource_template_skipped_fields() {
        let template = ResourceTemplate {
            server_name: "template-server".to_string(),
            original_uri_template: "file:///{path}".to_string(),
            uri_template: "template-server://file:///{path}".to_string(),
            name: "File Template".to_string(),
            title: Some("File Template Title".to_string()),
            description: Some("A file template".to_string()),
            mime_type: Some("application/octet-stream".to_string()),
            icons: None,
        };

        let json = serde_json::to_value(&template).unwrap();

        // Skipped fields should not be present
        assert!(json.get("server_name").is_none());
        assert!(json.get("original_uri_template").is_none());

        // Regular fields should be present with correct renames
        assert_eq!(json["uriTemplate"], "template-server://file:///{path}");
        assert_eq!(json["name"], "File Template");
        assert_eq!(json["mimeType"], "application/octet-stream");
    }

    #[test]
    fn test_resource_template_roundtrip() {
        let json = json!({
            "uriTemplate": "server://{id}",
            "name": "Template",
            "title": "Template Title",
            "description": "A template",
            "mimeType": "text/html"
        });

        let template: ResourceTemplate = serde_json::from_value(json).unwrap();
        assert_eq!(template.uri_template, "server://{id}");
        assert_eq!(template.name, "Template");
        assert_eq!(template.mime_type, Some("text/html".to_string()));
        assert_eq!(template.server_name, ""); // Default for skipped field
        assert_eq!(template.original_uri_template, ""); // Default for skipped field
    }

    #[test]
    fn test_optional_fields_not_serialized_when_none() {
        let tool = AggregatedTool {
            server_name: String::new(),
            original_name: String::new(),
            name: "tool".to_string(),
            title: None,
            description: None,
            input_schema: json!({}),
            icons: None,
        };

        let json = serde_json::to_value(&tool).unwrap();
        assert!(json.get("title").is_none());
        assert!(json.get("icons").is_none());
        // description is not skip_serializing_if, so it will be present as null
        assert!(json.get("description").is_some());
    }

    #[test]
    fn test_clone_implementations() {
        let icon = Icon {
            src: "icon.png".to_string(),
            mime_type: Some("image/png".to_string()),
            sizes: None,
            theme: None,
        };
        let cloned = icon.clone();
        assert_eq!(icon.src, cloned.src);
        assert_eq!(icon.mime_type, cloned.mime_type);

        let tool = AggregatedTool {
            server_name: "server".to_string(),
            original_name: "tool".to_string(),
            name: "server__tool".to_string(),
            title: None,
            description: None,
            input_schema: json!({}),
            icons: Some(vec![icon]),
        };
        let cloned_tool = tool.clone();
        assert_eq!(tool.name, cloned_tool.name);
        assert_eq!(tool.icons.as_ref().unwrap().len(), cloned_tool.icons.as_ref().unwrap().len());
    }
}
