use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum NamespaceStrategy {
    #[default]
    Prefix,
    Flat,
}

impl NamespaceStrategy {
    pub fn format_name(&self, server_name: &str, original_name: &str) -> String {
        match self {
            Self::Prefix => format!("{}/{}", server_name, original_name),
            Self::Flat => original_name.to_string(),
        }
    }

    pub fn parse_name(&self, full_name: &str) -> (Option<String>, String) {
        match self {
            Self::Prefix => {
                if let Some((server, original)) = full_name.split_once('/') {
                    if server.contains(':') {
                        return (None, full_name.to_string());
                    }
                    if server.is_empty() || original.is_empty() {
                        return (None, full_name.to_string());
                    }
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
    fn test_prefix_strategy() {
        let strategy = NamespaceStrategy::Prefix;
        assert_eq!(strategy.format_name("server", "tool"), "server/tool");
        assert_eq!(
            strategy.parse_name("server/tool"),
            (Some("server".to_string()), "tool".to_string())
        );
        assert_eq!(strategy.parse_name("notool"), (None, "notool".to_string()));
        assert_eq!(
            strategy.parse_name("server/"),
            (None, "server/".to_string())
        );
        assert_eq!(
            strategy.parse_name("/tool"),
            (None, "/tool".to_string())
        );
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
        assert_eq!(strategy.format_name("server", "tool"), "tool");
        assert_eq!(
            strategy.parse_name("server/tool"),
            (None, "server/tool".to_string())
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
    fn test_prefix_with_nested_path() {
        let strategy = NamespaceStrategy::Prefix;
        // server/path/to/tool should extract server and path/to/tool
        assert_eq!(
            strategy.parse_name("server/path/to/tool"),
            (Some("server".to_string()), "path/to/tool".to_string())
        );
    }

    #[test]
    fn test_format_with_special_characters() {
        let strategy = NamespaceStrategy::Prefix;
        assert_eq!(
            strategy.format_name("my-server", "my_tool"),
            "my-server/my_tool"
        );
        assert_eq!(
            strategy.format_name("server.v1", "tool.call"),
            "server.v1/tool.call"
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
