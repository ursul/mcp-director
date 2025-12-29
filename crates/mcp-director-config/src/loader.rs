use crate::schema::Config;
use anyhow::{Context, Result};
use regex::Regex;
use std::env;
use std::path::{Path, PathBuf};
use tracing::warn;

pub fn find_config_path() -> PathBuf {
    // 1. Check for environment variable
    if let Ok(path) = env::var("MCP_DIRECTOR_CONFIG") {
        return PathBuf::from(path);
    }

    // 2. Check current directory
    let local_config = PathBuf::from("config/default.yaml");
    if local_config.exists() {
        return local_config;
    }

    // 3. Check two levels up (common when running from an app folder in dev)
    let dev_config = PathBuf::from("../../config/default.yaml");
    if dev_config.exists() {
        return dev_config;
    }

    // 4. Check home directory
    let home_var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    if let Ok(home) = env::var(home_var) {
        let mut path = PathBuf::from(home);
        path.push(".mcp-director");
        path.push("config.yaml");
        return path;
    }

    // Fallback
    local_config
}

pub fn load_config<P: AsRef<Path>>(path: P) -> Result<Config> {
    let content = std::fs::read_to_string(path.as_ref())
        .with_context(|| format!("Failed to read config file: {:?}", path.as_ref()))?;

    let expanded = expand_env_vars(&content);
    let config: Config =
        serde_yaml::from_str(&expanded).with_context(|| "Failed to parse YAML configuration")?;

    Ok(config)
}

pub fn save_config<P: AsRef<Path>>(path: P, config: &Config) -> Result<()> {
    let path = path.as_ref();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create directory: {:?}", parent))?;
    }

    let content = serde_yaml::to_string(config)
        .with_context(|| "Failed to serialize configuration to YAML")?;
    std::fs::write(path, content).with_context(|| "Failed to write config file")?;
    Ok(())
}

/// List of environment variable patterns that are potentially sensitive and should
/// trigger a warning when used in configuration files.
const SENSITIVE_VAR_PATTERNS: &[&str] = &[
    "PASSWORD",
    "SECRET",
    "KEY",
    "TOKEN",
    "CREDENTIAL",
    "PRIVATE",
    "AWS_",
    "AZURE_",
    "GCP_",
    "DATABASE_",
    "DB_",
    "MYSQL_",
    "POSTGRES_",
    "REDIS_",
    "MONGO_",
];

/// Checks if a variable name looks like it might contain sensitive data.
fn is_sensitive_var(name: &str) -> bool {
    let upper = name.to_uppercase();
    SENSITIVE_VAR_PATTERNS
        .iter()
        .any(|pattern| upper.contains(pattern))
}

/// Expands environment variable references in the format ${VAR_NAME}.
///
/// This function only expands variables that are explicitly referenced in the content,
/// rather than iterating over all environment variables. This is a security improvement
/// as it prevents accidental exposure of sensitive environment variables.
///
/// Variables that appear to contain sensitive data (passwords, secrets, etc.) will
/// trigger a warning log message when expanded.
fn expand_env_vars(content: &str) -> String {
    // Regex to find ${VAR_NAME} patterns
    // Variable names can contain letters, digits, and underscores
    let re = Regex::new(r"\$\{([A-Za-z_][A-Za-z0-9_]*)\}").expect("Invalid regex pattern");

    re.replace_all(content, |caps: &regex::Captures| {
        let var_name = &caps[1];

        match env::var(var_name) {
            Ok(value) => {
                if is_sensitive_var(var_name) {
                    warn!(
                        "Expanding potentially sensitive environment variable '{}' in configuration. \
                         Consider using a secrets manager instead.",
                        var_name
                    );
                }
                value
            }
            Err(_) => {
                warn!(
                    "Environment variable '{}' referenced in configuration but not set. \
                     The reference will remain unexpanded.",
                    var_name
                );
                // Return the original pattern unchanged
                caps[0].to_string()
            }
        }
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;

    // ===================
    // Expand Env Vars Tests
    // ===================

    #[test]
    fn test_expand_env_vars() {
        env::set_var("TEST_VAR", "hello");
        let content = "value: ${TEST_VAR}";
        let expanded = expand_env_vars(content);
        assert_eq!(expanded, "value: hello");
    }

    #[test]
    fn test_expand_env_vars_multiple() {
        env::set_var("VAR1", "one");
        env::set_var("VAR2", "two");
        let content = "first: ${VAR1}, second: ${VAR2}";
        let expanded = expand_env_vars(content);
        assert_eq!(expanded, "first: one, second: two");
    }

    #[test]
    fn test_expand_env_vars_not_found() {
        let content = "value: ${NONEXISTENT_TEST_VAR_12345}";
        let expanded = expand_env_vars(content);
        // Should remain unchanged if var doesn't exist
        assert_eq!(expanded, "value: ${NONEXISTENT_TEST_VAR_12345}");
    }

    #[test]
    fn test_is_sensitive_var() {
        // Should detect sensitive patterns
        assert!(is_sensitive_var("MY_PASSWORD"));
        assert!(is_sensitive_var("API_SECRET"));
        assert!(is_sensitive_var("AWS_ACCESS_KEY_ID"));
        assert!(is_sensitive_var("DATABASE_URL"));
        assert!(is_sensitive_var("PRIVATE_KEY"));

        // Should not flag normal variables
        assert!(!is_sensitive_var("HOME"));
        assert!(!is_sensitive_var("PATH"));
        assert!(!is_sensitive_var("MCP_DIRECTOR_CONFIG"));
        assert!(!is_sensitive_var("LOG_LEVEL"));
    }

    #[test]
    fn test_expand_env_vars_only_referenced() {
        // Set multiple env vars but only reference one
        env::set_var("TEST_REFERENCED", "referenced_value");
        env::set_var("TEST_NOT_REFERENCED", "should_not_appear");

        let content = "value: ${TEST_REFERENCED}";
        let expanded = expand_env_vars(content);

        assert_eq!(expanded, "value: referenced_value");
        // The unreferenced variable should not be in the output
        assert!(!expanded.contains("should_not_appear"));
    }

    #[test]
    fn test_expand_env_vars_empty_content() {
        let content = "";
        let expanded = expand_env_vars(content);
        assert_eq!(expanded, "");
    }

    // ===================
    // Load Config Tests
    // ===================

    #[test]
    fn test_load_config_missing_fields() {
        let yaml = r#"
version: "1.0"
settings:
  log_level: "info"
  namespace_strategy: "prefix"
"#;
        let temp_dir = env::temp_dir();
        let file_path = temp_dir.join("test_missing_fields.yaml");
        std::fs::write(&file_path, yaml).expect("Failed to write test config");

        let loaded = load_config(&file_path).expect("Failed to load config with missing fields");
        assert!(loaded.settings.http.enabled); // Default value
        assert_eq!(loaded.settings.http.port, 3000); // Default value
        assert!(loaded.settings.web.enabled); // Default value

        std::fs::remove_file(file_path).ok();
    }

    #[test]
    fn test_load_config_file_not_found() {
        let result = load_config("/nonexistent/path/config.yaml");
        assert!(result.is_err());
    }

    #[test]
    fn test_load_config_invalid_yaml() {
        let temp_dir = env::temp_dir();
        let file_path = temp_dir.join("test_invalid_yaml.yaml");
        std::fs::write(&file_path, "not: valid: yaml: syntax: [").expect("Failed to write");

        let result = load_config(&file_path);
        assert!(result.is_err());

        std::fs::remove_file(file_path).ok();
    }

    #[test]
    fn test_load_config_with_env_vars() {
        env::set_var("TEST_PORT", "8080");
        let yaml = r#"
version: "1.0"
settings:
  log_level: "info"
  namespace_strategy: "prefix"
"#;
        let temp_dir = env::temp_dir();
        let file_path = temp_dir.join("test_env_config.yaml");
        std::fs::write(&file_path, yaml).expect("Failed to write");

        let loaded = load_config(&file_path);
        assert!(loaded.is_ok());

        std::fs::remove_file(file_path).ok();
    }

    #[test]
    fn test_load_config_full() {
        let yaml = r#"
version: "1.0"
settings:
  log_level: "debug"
  namespace_strategy: "prefix"
  http:
    enabled: true
    port: 4000
  web:
    enabled: false
servers:
  test-server:
    transport: subprocess
    command: echo
    args: []
"#;
        let temp_dir = env::temp_dir();
        let file_path = temp_dir.join("test_full_config.yaml");
        std::fs::write(&file_path, yaml).expect("Failed to write");

        let loaded = load_config(&file_path).expect("Failed to load config");
        assert_eq!(loaded.settings.log_level, "debug");
        assert_eq!(loaded.settings.http.port, 4000);
        assert!(!loaded.settings.web.enabled);
        assert!(loaded.servers.contains_key("test-server"));

        std::fs::remove_file(file_path).ok();
    }

    // ===================
    // Save Config Tests
    // ===================

    #[test]
    fn test_save_config() {
        use crate::schema::Config;

        let temp_dir = env::temp_dir();
        let file_path = temp_dir.join("test_save_config.yaml");

        let config = Config::default();
        save_config(&file_path, &config).expect("Failed to save config");

        // Verify file was created
        assert!(file_path.exists());

        // Verify we can load it back
        let loaded = load_config(&file_path).expect("Failed to load saved config");
        assert_eq!(loaded.version, config.version);

        std::fs::remove_file(file_path).ok();
    }

    #[test]
    fn test_save_config_creates_directory() {
        use crate::schema::Config;

        let temp_dir = env::temp_dir();
        let nested_path = temp_dir.join("nested/dir/config.yaml");

        let config = Config::default();
        save_config(&nested_path, &config).expect("Failed to save config");

        assert!(nested_path.exists());

        // Cleanup
        std::fs::remove_file(&nested_path).ok();
        std::fs::remove_dir(nested_path.parent().unwrap()).ok();
    }

    // ===================
    // Find Config Path Tests
    // ===================

    #[test]
    fn test_find_config_path_env_var() {
        let expected = "/custom/config/path.yaml";
        env::set_var("MCP_DIRECTOR_CONFIG", expected);

        let path = find_config_path();
        assert_eq!(path, PathBuf::from(expected));

        env::remove_var("MCP_DIRECTOR_CONFIG");
    }

    #[test]
    fn test_find_config_path_fallback() {
        // Make sure env var is not set
        env::remove_var("MCP_DIRECTOR_CONFIG");

        let path = find_config_path();
        // Should return some path (either local or home-based)
        assert!(!path.to_string_lossy().is_empty());
    }
}
