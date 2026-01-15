use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum NamespaceStrategy {
    #[default]
    Prefix,
    Flat,
}

/// Converts a string to snake_case.
/// - Replaces spaces, hyphens, dots, and slashes with underscores
/// - Converts camelCase and PascalCase to snake_case
/// - Handles acronyms properly: "SQLApi" -> "sql_api", "HTTPResponse" -> "http_response"
/// - Collapses multiple consecutive underscores into one
/// - Removes leading/trailing underscores
fn to_snake_case(s: &str) -> String {
    let mut result = String::with_capacity(s.len() + 10);
    let chars: Vec<char> = s.chars().collect();
    let mut prev_was_underscore = true; // Start true to avoid leading underscore
    let mut prev_was_upper = false;

    for (i, &c) in chars.iter().enumerate() {
        if c == ' ' || c == '-' || c == '.' || c == '/' {
            if !prev_was_underscore {
                result.push('_');
                prev_was_underscore = true;
            }
            prev_was_upper = false;
        } else if c.is_uppercase() {
            let next_is_lower = chars.get(i + 1).map(|nc| nc.is_lowercase()).unwrap_or(false);

            // Add underscore before uppercase if:
            // 1. Previous was lowercase (camelCase boundary: "getApi" -> "get_api")
            // 2. Previous was uppercase AND next is lowercase (acronym end: "HTTPApi" -> "http_api")
            if !prev_was_underscore && i > 0 {
                if !prev_was_upper || next_is_lower {
                    result.push('_');
                }
            }
            result.push(c.to_ascii_lowercase());
            prev_was_underscore = false;
            prev_was_upper = true;
        } else if c == '_' {
            if !prev_was_underscore {
                result.push('_');
                prev_was_underscore = true;
            }
            prev_was_upper = false;
        } else {
            result.push(c);
            prev_was_underscore = false;
            prev_was_upper = false;
        }
    }

    // Remove trailing underscore if present
    if result.ends_with('_') {
        result.pop();
    }

    result
}

impl NamespaceStrategy {
    pub fn format_name(&self, server_name: &str, original_name: &str) -> String {
        match self {
            Self::Prefix => {
                let server_snake = to_snake_case(server_name);
                let tool_snake = to_snake_case(original_name);
                format!("{}__{}", server_snake, tool_snake)
            }
            Self::Flat => to_snake_case(original_name),
        }
    }

    pub fn parse_name(&self, full_name: &str) -> (Option<String>, String) {
        match self {
            Self::Prefix => {
                if let Some((server, original)) = full_name.split_once("__") {
                    if server.is_empty() || original.is_empty() {
                        return (None, full_name.to_string());
                    }
                    // Check that original doesn't contain another __ (ambiguous)
                    // We take everything after first __ as the original name
                    (Some(server.to_string()), original.to_string())
                } else {
                    (None, full_name.to_string())
                }
            }
            Self::Flat => (None, full_name.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_to_snake_case() {
        // Basic cases
        assert_eq!(to_snake_case("hello"), "hello");
        assert_eq!(to_snake_case("hello_world"), "hello_world");

        // Spaces and hyphens
        assert_eq!(to_snake_case("hello world"), "hello_world");
        assert_eq!(to_snake_case("hello-world"), "hello_world");
        assert_eq!(to_snake_case("hello.world"), "hello_world");
        assert_eq!(to_snake_case("hello/world"), "hello_world");

        // CamelCase and PascalCase
        assert_eq!(to_snake_case("helloWorld"), "hello_world");
        assert_eq!(to_snake_case("HelloWorld"), "hello_world");

        // Acronyms - consecutive uppercase letters stay together
        assert_eq!(to_snake_case("getHTTPResponse"), "get_http_response");
        assert_eq!(to_snake_case("SQLDatabase"), "sql_database");
        assert_eq!(to_snake_case("parseJSON"), "parse_json");
        assert_eq!(to_snake_case("SQL API"), "sql_api");
        assert_eq!(to_snake_case("HTTPSConnection"), "https_connection");
        assert_eq!(to_snake_case("XMLHTTPRequest"), "xmlhttp_request");

        // Multiple separators
        assert_eq!(to_snake_case("hello--world"), "hello_world");
        assert_eq!(to_snake_case("hello  world"), "hello_world");
        assert_eq!(to_snake_case("hello__world"), "hello_world");

        // Edge cases
        assert_eq!(to_snake_case(""), "");
        assert_eq!(to_snake_case("A"), "a");
        assert_eq!(to_snake_case("_hello_"), "hello");
        assert_eq!(to_snake_case("my-server.v1"), "my_server_v1");
    }

    #[test]
    fn test_prefix_strategy() {
        let strategy = NamespaceStrategy::Prefix;
        // format_name converts both parts to snake_case and joins with __
        assert_eq!(strategy.format_name("server", "tool"), "server__tool");
        assert_eq!(strategy.format_name("MyServer", "getTool"), "my_server__get_tool");
        assert_eq!(strategy.format_name("my-server", "my_tool"), "my_server__my_tool");

        // parse_name splits on __
        assert_eq!(
            strategy.parse_name("server__tool"),
            (Some("server".to_string()), "tool".to_string())
        );
        assert_eq!(strategy.parse_name("notool"), (None, "notool".to_string()));
        assert_eq!(
            strategy.parse_name("server__"),
            (None, "server__".to_string())
        );
        assert_eq!(
            strategy.parse_name("__tool"),
            (None, "__tool".to_string())
        );
        // URLs without __ are returned as-is
        assert_eq!(
            strategy.parse_name("res://{id}"),
            (None, "res://{id}".to_string())
        );
        assert_eq!(
            strategy.parse_name("https://example.com/resource"),
            (None, "https://example.com/resource".to_string())
        );
    }

    #[test]
    fn test_flat_strategy() {
        let strategy = NamespaceStrategy::Flat;
        // Flat strategy converts tool name to snake_case but ignores server
        assert_eq!(strategy.format_name("server", "tool"), "tool");
        assert_eq!(strategy.format_name("server", "myTool"), "my_tool");
        assert_eq!(
            strategy.parse_name("server__tool"),
            (None, "server__tool".to_string())
        );
        assert_eq!(strategy.parse_name("tool"), (None, "tool".to_string()));
    }

    #[test]
    fn test_default_strategy() {
        let strategy = NamespaceStrategy::default();
        assert_eq!(strategy, NamespaceStrategy::Prefix);
    }

    #[test]
    fn test_strategy_serialization() {
        let prefix = NamespaceStrategy::Prefix;
        let flat = NamespaceStrategy::Flat;

        let prefix_json = serde_json::to_string(&prefix).unwrap();
        let flat_json = serde_json::to_string(&flat).unwrap();

        assert_eq!(prefix_json, "\"prefix\"");
        assert_eq!(flat_json, "\"flat\"");
    }

    #[test]
    fn test_strategy_deserialization() {
        let prefix: NamespaceStrategy = serde_json::from_str("\"prefix\"").unwrap();
        let flat: NamespaceStrategy = serde_json::from_str("\"flat\"").unwrap();

        assert_eq!(prefix, NamespaceStrategy::Prefix);
        assert_eq!(flat, NamespaceStrategy::Flat);
    }

    #[test]
    fn test_strategy_roundtrip() {
        for strategy in [NamespaceStrategy::Prefix, NamespaceStrategy::Flat] {
            let json = serde_json::to_string(&strategy).unwrap();
            let parsed: NamespaceStrategy = serde_json::from_str(&json).unwrap();
            assert_eq!(strategy, parsed);
        }
    }

    #[test]
    fn test_prefix_with_nested_name() {
        let strategy = NamespaceStrategy::Prefix;
        // If original name has __ in it, everything after first __ is the original name
        assert_eq!(
            strategy.parse_name("server__path__to__tool"),
            (Some("server".to_string()), "path__to__tool".to_string())
        );
    }

    #[test]
    fn test_format_with_special_characters() {
        let strategy = NamespaceStrategy::Prefix;
        // Hyphens, dots, slashes are converted to underscores
        assert_eq!(
            strategy.format_name("my-server", "my_tool"),
            "my_server__my_tool"
        );
        assert_eq!(
            strategy.format_name("server.v1", "tool.call"),
            "server_v1__tool_call"
        );
        assert_eq!(
            strategy.format_name("My Server", "Get Tool"),
            "my_server__get_tool"
        );
    }

    #[test]
    fn test_strategy_clone_and_copy() {
        let strategy = NamespaceStrategy::Prefix;
        let cloned = strategy.clone();
        let copied = strategy;

        assert_eq!(strategy, cloned);
        assert_eq!(strategy, copied);
    }

    #[test]
    fn test_strategy_debug() {
        let prefix = NamespaceStrategy::Prefix;
        let flat = NamespaceStrategy::Flat;

        assert_eq!(format!("{:?}", prefix), "Prefix");
        assert_eq!(format!("{:?}", flat), "Flat");
    }
}
