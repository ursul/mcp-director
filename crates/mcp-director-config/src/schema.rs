pub use mcp_director_protocol::namespace::NamespaceStrategy;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const SUPPORTED_PROTOCOL_VERSIONS: [&str; 4] =
    ["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"];
pub const DEFAULT_PROTOCOL_VERSION: &str = "2025-11-25";

pub fn is_supported_protocol_version(version: &str) -> bool {
    SUPPORTED_PROTOCOL_VERSIONS.contains(&version)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub version: String,
    pub settings: Settings,
    #[serde(default)]
    pub servers: HashMap<String, ServerConfig>,
    #[serde(default)]
    pub projects: HashMap<String, ProjectConfig>,
    #[serde(default)]
    pub profiles: HashMap<String, ProfileConfig>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: "1.0".to_string(),
            settings: Settings::default(),
            servers: HashMap::new(),
            projects: HashMap::new(),
            profiles: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub log_level: String,
    pub namespace_strategy: NamespaceStrategy,
    #[serde(default = "default_protocol_version")]
    pub protocol_version: String,
    #[serde(default)]
    pub default_project: Option<String>,
    #[serde(default)]
    pub http: HttpSettings,
    #[serde(default)]
    pub tasks: TaskSettings,
    #[serde(default)]
    pub stdio: StdioSettings,
    #[serde(default)]
    pub web: WebSettings,
    #[serde(default)]
    pub auth: AuthSettings,
    #[serde(default)]
    pub disabled_tools: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            log_level: "info".to_string(),
            namespace_strategy: NamespaceStrategy::default(),
            protocol_version: default_protocol_version(),
            default_project: None,
            http: HttpSettings::default(),
            tasks: TaskSettings::default(),
            stdio: StdioSettings::default(),
            web: WebSettings::default(),
            auth: AuthSettings::default(),
            disabled_tools: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthSettings {
    #[serde(default = "default_auth_enabled")]
    pub enabled: bool,
    #[serde(default = "default_auth_username")]
    pub username: String,
    #[serde(default)]
    pub password_hash: String,
}

impl AuthSettings {
    /// Returns true if auth is enabled but password is not configured.
    /// This indicates that the user needs to set up authentication.
    pub fn needs_password_setup(&self) -> bool {
        self.enabled && self.password_hash.is_empty()
    }

    /// Validates that the auth configuration is complete.
    /// Returns an error message if configuration is invalid.
    pub fn validate(&self) -> Result<(), String> {
        if self.enabled {
            if self.password_hash.is_empty() {
                return Err(
                    "Authentication is enabled but no password is configured. \
                     Please set a password using the web UI or API (/api/auth/enable)."
                        .to_string(),
                );
            }
            if !self.password_hash.starts_with("$2") {
                return Err(
                    "Invalid password hash format. Password hash must be a bcrypt hash."
                        .to_string(),
                );
            }
        }
        Ok(())
    }
}

impl Default for AuthSettings {
    fn default() -> Self {
        Self {
            enabled: default_auth_enabled(),
            username: default_auth_username(),
            password_hash: String::new(),
        }
    }
}

fn default_auth_enabled() -> bool {
    false
}

fn default_auth_username() -> String {
    "admin".to_string()
}

fn default_protocol_version() -> String {
    DEFAULT_PROTOCOL_VERSION.to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HttpSettings {
    #[serde(default = "default_http_enabled")]
    pub enabled: bool,
    #[serde(default = "default_http_host")]
    pub host: String,
    #[serde(default = "default_http_port")]
    pub port: u16,
    #[serde(default)]
    pub allowed_origins: Vec<String>,
    #[serde(default = "default_http_allowed_methods")]
    pub allowed_methods: Vec<String>,
    #[serde(default = "default_http_allowed_headers")]
    pub allowed_headers: Vec<String>,
    #[serde(default = "default_http_localhost_only")]
    pub localhost_only: bool,
    #[serde(default)]
    pub rate_limit: Option<HttpRateLimitSettings>,
    #[serde(default = "default_http_max_body_bytes")]
    pub max_body_bytes: usize,
}

impl Default for HttpSettings {
    fn default() -> Self {
        Self {
            enabled: default_http_enabled(),
            host: default_http_host(),
            port: default_http_port(),
            allowed_origins: Vec::new(),
            allowed_methods: default_http_allowed_methods(),
            allowed_headers: default_http_allowed_headers(),
            localhost_only: default_http_localhost_only(),
            rate_limit: None,
            max_body_bytes: default_http_max_body_bytes(),
        }
    }
}

fn default_http_enabled() -> bool {
    true
}

fn default_http_host() -> String {
    "127.0.0.1".to_string()
}

fn default_http_port() -> u16 {
    3000
}

fn default_http_allowed_methods() -> Vec<String> {
    vec![
        "GET".to_string(),
        "POST".to_string(),
        "DELETE".to_string(),
        "OPTIONS".to_string(),
    ]
}

fn default_http_allowed_headers() -> Vec<String> {
    vec![
        "Authorization".to_string(),
        "Content-Type".to_string(),
        "Accept".to_string(),
        "X-CSRF-Token".to_string(),
    ]
}

fn default_http_localhost_only() -> bool {
    true
}

fn default_http_max_body_bytes() -> usize {
    1024 * 1024
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HttpRateLimitSettings {
    #[serde(default = "default_http_rate_limit_per_minute")]
    pub requests_per_minute: u64,
}

fn default_http_rate_limit_per_minute() -> u64 {
    600
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskSettings {
    #[serde(default = "default_task_completed_ttl_secs")]
    pub completed_task_ttl_secs: u64,
}

impl Default for TaskSettings {
    fn default() -> Self {
        Self {
            completed_task_ttl_secs: default_task_completed_ttl_secs(),
        }
    }
}

fn default_task_completed_ttl_secs() -> u64 {
    3600
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebSettings {
    #[serde(default = "default_web_enabled")]
    pub enabled: bool,
}

impl Default for WebSettings {
    fn default() -> Self {
        Self {
            enabled: default_web_enabled(),
        }
    }
}

fn default_web_enabled() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct StdioSettings {
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct ServerConfig {
    pub transport: String, // "subprocess" | "http"
    pub command: Option<String>,
    pub args: Option<Vec<String>>,
    pub url: Option<String>,
    #[serde(default)]
    pub env: HashMap<String, String>,
    #[serde(default)]
    pub headers: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProjectConfig {
    pub servers: Vec<String>,
    #[serde(default)]
    pub overrides: HashMap<String, ServerOverride>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ServerOverride {
    pub env: Option<HashMap<String, String>>,
    pub args: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProfileConfig {
    #[serde(default)]
    pub tools_whitelist: Vec<String>,
    #[serde(default)]
    pub tools_blacklist: Vec<String>,
    #[serde(default)]
    pub log_requests: bool,
    #[serde(default)]
    pub rate_limit: Option<RateLimitConfig>,
    #[serde(default)]
    pub time_restriction: Option<TimeRestrictionConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<ProfileAuthConfig>,
    #[serde(default)]
    pub allowed_projects: Vec<String>,
    #[serde(default = "default_allow_all_servers")]
    pub allow_all_servers: bool,
}

fn default_allow_all_servers() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RateLimitConfig {
    pub requests_per_minute: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProfileAuthConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TimeRestrictionConfig {
    pub allowed_days: Vec<u8>,
    pub start_hour: u8,
    pub end_hour: u8,
}

#[cfg(test)]
mod tests {
    use super::*;

    // ===================
    // Protocol Version Tests
    // ===================

    #[test]
    fn test_supported_protocol_versions_count() {
        assert_eq!(SUPPORTED_PROTOCOL_VERSIONS.len(), 4);
    }

    #[test]
    fn test_supported_protocol_versions_contains_expected() {
        assert!(SUPPORTED_PROTOCOL_VERSIONS.contains(&"2024-11-05"));
        assert!(SUPPORTED_PROTOCOL_VERSIONS.contains(&"2025-03-26"));
        assert!(SUPPORTED_PROTOCOL_VERSIONS.contains(&"2025-06-18"));
        assert!(SUPPORTED_PROTOCOL_VERSIONS.contains(&"2025-11-25"));
    }

    #[test]
    fn test_default_protocol_version_is_supported() {
        assert!(SUPPORTED_PROTOCOL_VERSIONS.contains(&DEFAULT_PROTOCOL_VERSION));
    }

    #[test]
    fn test_default_protocol_version_is_latest() {
        assert_eq!(DEFAULT_PROTOCOL_VERSION, "2025-11-25");
    }

    #[test]
    fn test_is_supported_protocol_version_valid() {
        assert!(is_supported_protocol_version("2024-11-05"));
        assert!(is_supported_protocol_version("2025-03-26"));
        assert!(is_supported_protocol_version("2025-06-18"));
        assert!(is_supported_protocol_version("2025-11-25"));
    }

    #[test]
    fn test_is_supported_protocol_version_invalid() {
        assert!(!is_supported_protocol_version("2023-01-01"));
        assert!(!is_supported_protocol_version("invalid"));
        assert!(!is_supported_protocol_version(""));
        assert!(!is_supported_protocol_version("2025-11-25-extra"));
    }

    // ===================
    // Config Default Tests
    // ===================

    #[test]
    fn test_config_default() {
        let config = Config::default();

        assert_eq!(config.version, "1.0");
        assert!(config.servers.is_empty());
        assert!(config.projects.is_empty());
        assert!(config.profiles.is_empty());
    }

    #[test]
    fn test_config_default_settings() {
        let config = Config::default();

        assert_eq!(config.settings.log_level, "info");
        assert_eq!(config.settings.protocol_version, DEFAULT_PROTOCOL_VERSION);
        assert!(config.settings.default_project.is_none());
        assert!(config.settings.disabled_tools.is_empty());
    }

    // ===================
    // Settings Default Tests
    // ===================

    #[test]
    fn test_settings_default() {
        let settings = Settings::default();

        assert_eq!(settings.log_level, "info");
        assert_eq!(settings.protocol_version, "2025-11-25");
        assert!(settings.default_project.is_none());
        assert!(settings.disabled_tools.is_empty());
    }

    #[test]
    fn test_settings_default_namespace_strategy() {
        let settings = Settings::default();
        // Default namespace strategy should be Prefix
        assert_eq!(settings.namespace_strategy, NamespaceStrategy::Prefix);
    }

    // ===================
    // AuthSettings Tests
    // ===================

    #[test]
    fn test_auth_settings_default() {
        let auth = AuthSettings::default();

        assert!(!auth.enabled);
        assert_eq!(auth.username, "admin");
        assert!(auth.password_hash.is_empty());
    }

    #[test]
    fn test_auth_settings_disabled_by_default() {
        let auth = AuthSettings::default();
        assert!(!auth.enabled);
    }

    #[test]
    fn test_auth_settings_needs_password_setup() {
        // Disabled auth doesn't need setup
        let auth = AuthSettings::default();
        assert!(!auth.needs_password_setup());

        // Enabled auth with empty password needs setup
        let auth = AuthSettings {
            enabled: true,
            username: "admin".to_string(),
            password_hash: String::new(),
        };
        assert!(auth.needs_password_setup());

        // Enabled auth with password doesn't need setup
        let auth = AuthSettings {
            enabled: true,
            username: "admin".to_string(),
            password_hash: "$2b$12$somehash".to_string(),
        };
        assert!(!auth.needs_password_setup());
    }

    #[test]
    fn test_auth_settings_validate() {
        // Disabled auth is always valid
        let auth = AuthSettings::default();
        assert!(auth.validate().is_ok());

        // Enabled auth without password is invalid
        let auth = AuthSettings {
            enabled: true,
            username: "admin".to_string(),
            password_hash: String::new(),
        };
        assert!(auth.validate().is_err());

        // Enabled auth with invalid hash format is invalid
        let auth = AuthSettings {
            enabled: true,
            username: "admin".to_string(),
            password_hash: "not-a-bcrypt-hash".to_string(),
        };
        assert!(auth.validate().is_err());

        // Enabled auth with valid bcrypt hash is valid
        let auth = AuthSettings {
            enabled: true,
            username: "admin".to_string(),
            password_hash: "$2b$12$validhash".to_string(),
        };
        assert!(auth.validate().is_ok());
    }

    // ===================
    // HttpSettings Tests
    // ===================

    #[test]
    fn test_http_settings_default() {
        let http = HttpSettings::default();

        assert!(http.enabled);
        assert_eq!(http.host, "127.0.0.1");
        assert_eq!(http.port, 3000);
        assert!(http.localhost_only);
        assert!(http.allowed_origins.is_empty());
        assert!(http.rate_limit.is_none());
        assert_eq!(http.max_body_bytes, 1024 * 1024);
    }

    #[test]
    fn test_http_settings_default_allowed_methods() {
        let http = HttpSettings::default();

        assert_eq!(http.allowed_methods.len(), 4);
        assert!(http.allowed_methods.contains(&"GET".to_string()));
        assert!(http.allowed_methods.contains(&"POST".to_string()));
        assert!(http.allowed_methods.contains(&"DELETE".to_string()));
        assert!(http.allowed_methods.contains(&"OPTIONS".to_string()));
    }

    #[test]
    fn test_http_settings_default_allowed_headers() {
        let http = HttpSettings::default();

        assert_eq!(http.allowed_headers.len(), 4);
        assert!(http.allowed_headers.contains(&"Authorization".to_string()));
        assert!(http.allowed_headers.contains(&"Content-Type".to_string()));
        assert!(http.allowed_headers.contains(&"Accept".to_string()));
        assert!(http.allowed_headers.contains(&"X-CSRF-Token".to_string()));
    }

    // ===================
    // TaskSettings Tests
    // ===================

    #[test]
    fn test_task_settings_default() {
        let tasks = TaskSettings::default();
        assert_eq!(tasks.completed_task_ttl_secs, 3600);
    }

    // ===================
    // WebSettings Tests
    // ===================

    #[test]
    fn test_web_settings_default() {
        let web = WebSettings::default();
        assert!(web.enabled);
    }

    // ===================
    // StdioSettings Tests
    // ===================

    #[test]
    fn test_stdio_settings_default() {
        let stdio = StdioSettings::default();
        assert!(!stdio.enabled);
    }

    // ===================
    // ServerConfig Tests
    // ===================

    #[test]
    fn test_server_config_default() {
        let server = ServerConfig::default();

        assert_eq!(server.transport, "");
        assert!(server.command.is_none());
        assert!(server.args.is_none());
        assert!(server.url.is_none());
        assert!(server.env.is_empty());
        assert!(server.headers.is_empty());
    }

    #[test]
    fn test_server_config_subprocess() {
        let server = ServerConfig {
            transport: "subprocess".to_string(),
            command: Some("node".to_string()),
            args: Some(vec!["server.js".to_string()]),
            url: None,
            env: HashMap::new(),
            headers: HashMap::new(),
        };

        assert_eq!(server.transport, "subprocess");
        assert_eq!(server.command, Some("node".to_string()));
        assert_eq!(server.args, Some(vec!["server.js".to_string()]));
    }

    #[test]
    fn test_server_config_http() {
        let server = ServerConfig {
            transport: "http".to_string(),
            command: None,
            args: None,
            url: Some("http://localhost:8080".to_string()),
            env: HashMap::new(),
            headers: HashMap::from([("Authorization".to_string(), "Bearer token".to_string())]),
        };

        assert_eq!(server.transport, "http");
        assert_eq!(server.url, Some("http://localhost:8080".to_string()));
        assert_eq!(server.headers.get("Authorization"), Some(&"Bearer token".to_string()));
    }

    #[test]
    fn test_server_config_equality() {
        let server1 = ServerConfig {
            transport: "subprocess".to_string(),
            command: Some("node".to_string()),
            ..Default::default()
        };
        let server2 = ServerConfig {
            transport: "subprocess".to_string(),
            command: Some("node".to_string()),
            ..Default::default()
        };

        assert_eq!(server1, server2);
    }

    // ===================
    // ProjectConfig Tests
    // ===================

    #[test]
    fn test_project_config_default() {
        let project = ProjectConfig::default();

        assert!(project.servers.is_empty());
        assert!(project.overrides.is_empty());
    }

    #[test]
    fn test_project_config_with_servers() {
        let project = ProjectConfig {
            servers: vec!["server1".to_string(), "server2".to_string()],
            overrides: HashMap::new(),
        };

        assert_eq!(project.servers.len(), 2);
        assert!(project.servers.contains(&"server1".to_string()));
        assert!(project.servers.contains(&"server2".to_string()));
    }

    #[test]
    fn test_project_config_with_overrides() {
        let mut overrides = HashMap::new();
        overrides.insert(
            "server1".to_string(),
            ServerOverride {
                env: Some(HashMap::from([("KEY".to_string(), "value".to_string())])),
                args: Some(vec!["--flag".to_string()]),
            },
        );

        let project = ProjectConfig {
            servers: vec!["server1".to_string()],
            overrides,
        };

        let override_config = project.overrides.get("server1").unwrap();
        assert!(override_config.env.is_some());
        assert!(override_config.args.is_some());
    }

    // ===================
    // ProfileConfig Tests
    // ===================

    #[test]
    fn test_profile_config_default() {
        let profile = ProfileConfig::default();

        assert!(profile.tools_whitelist.is_empty());
        assert!(profile.tools_blacklist.is_empty());
        assert!(!profile.log_requests);
        assert!(profile.rate_limit.is_none());
        assert!(profile.time_restriction.is_none());
        assert!(profile.auth.is_none());
        assert!(profile.allowed_projects.is_empty());
        // Note: Default derive sets allow_all_servers to false (bool default)
        // but serde(default = "default_allow_all_servers") applies when deserializing
        assert!(!profile.allow_all_servers);
    }

    #[test]
    fn test_profile_config_with_acl() {
        let profile = ProfileConfig {
            tools_whitelist: vec!["tool1/*".to_string(), "tool2/*".to_string()],
            tools_blacklist: vec!["dangerous/*".to_string()],
            ..Default::default()
        };

        assert_eq!(profile.tools_whitelist.len(), 2);
        assert_eq!(profile.tools_blacklist.len(), 1);
    }

    #[test]
    fn test_profile_config_with_rate_limit() {
        let profile = ProfileConfig {
            rate_limit: Some(RateLimitConfig {
                requests_per_minute: 100,
            }),
            ..Default::default()
        };

        assert!(profile.rate_limit.is_some());
        assert_eq!(profile.rate_limit.unwrap().requests_per_minute, 100);
    }

    #[test]
    fn test_profile_config_with_time_restriction() {
        let profile = ProfileConfig {
            time_restriction: Some(TimeRestrictionConfig {
                allowed_days: vec![1, 2, 3, 4, 5], // Mon-Fri
                start_hour: 9,
                end_hour: 17,
            }),
            ..Default::default()
        };

        let time = profile.time_restriction.unwrap();
        assert_eq!(time.allowed_days, vec![1, 2, 3, 4, 5]);
        assert_eq!(time.start_hour, 9);
        assert_eq!(time.end_hour, 17);
    }

    // ===================
    // ServerOverride Tests
    // ===================

    #[test]
    fn test_server_override_default() {
        let override_config = ServerOverride::default();

        assert!(override_config.env.is_none());
        assert!(override_config.args.is_none());
    }

    // ===================
    // RateLimitConfig Tests
    // ===================

    #[test]
    fn test_rate_limit_config_default() {
        let rate_limit = RateLimitConfig::default();
        assert_eq!(rate_limit.requests_per_minute, 0);
    }

    // ===================
    // ProfileAuthConfig Tests
    // ===================

    #[test]
    fn test_profile_auth_config_default() {
        let auth = ProfileAuthConfig::default();

        assert!(!auth.enabled);
        assert!(auth.token.is_none());
    }

    // ===================
    // TimeRestrictionConfig Tests
    // ===================

    #[test]
    fn test_time_restriction_config_default() {
        let time = TimeRestrictionConfig::default();

        assert!(time.allowed_days.is_empty());
        assert_eq!(time.start_hour, 0);
        assert_eq!(time.end_hour, 0);
    }

    // ===================
    // HttpRateLimitSettings Tests
    // ===================

    #[test]
    fn test_http_rate_limit_settings_deserialize_default() {
        let yaml = "requests_per_minute: 100";
        let settings: HttpRateLimitSettings = serde_yaml::from_str(yaml).unwrap();
        assert_eq!(settings.requests_per_minute, 100);
    }

    // ===================
    // YAML Serialization Tests
    // ===================

    #[test]
    fn test_config_serialize_deserialize_roundtrip() {
        let config = Config::default();
        let yaml = serde_yaml::to_string(&config).unwrap();
        let deserialized: Config = serde_yaml::from_str(&yaml).unwrap();

        assert_eq!(config.version, deserialized.version);
        assert_eq!(config.settings.log_level, deserialized.settings.log_level);
    }

    #[test]
    fn test_config_deserialize_minimal() {
        let yaml = r#"
version: "1.0"
settings:
  log_level: debug
  namespace_strategy: flat
"#;
        let config: Config = serde_yaml::from_str(yaml).unwrap();

        assert_eq!(config.version, "1.0");
        assert_eq!(config.settings.log_level, "debug");
        assert_eq!(config.settings.namespace_strategy, NamespaceStrategy::Flat);
        // Defaults should be applied
        assert!(config.servers.is_empty());
        assert!(config.projects.is_empty());
        assert!(config.profiles.is_empty());
    }

    #[test]
    fn test_config_deserialize_with_servers() {
        let yaml = r#"
version: "1.0"
settings:
  log_level: info
  namespace_strategy: prefix
servers:
  my-server:
    transport: subprocess
    command: node
    args:
      - server.js
"#;
        let config: Config = serde_yaml::from_str(yaml).unwrap();

        assert_eq!(config.servers.len(), 1);
        let server = config.servers.get("my-server").unwrap();
        assert_eq!(server.transport, "subprocess");
        assert_eq!(server.command, Some("node".to_string()));
        assert_eq!(server.args, Some(vec!["server.js".to_string()]));
    }

    #[test]
    fn test_config_deserialize_with_http_server() {
        let yaml = r#"
version: "1.0"
settings:
  log_level: info
  namespace_strategy: prefix
servers:
  remote-api:
    transport: http
    url: https://api.example.com/mcp
    headers:
      Authorization: Bearer secret
"#;
        let config: Config = serde_yaml::from_str(yaml).unwrap();

        let server = config.servers.get("remote-api").unwrap();
        assert_eq!(server.transport, "http");
        assert_eq!(server.url, Some("https://api.example.com/mcp".to_string()));
        assert_eq!(
            server.headers.get("Authorization"),
            Some(&"Bearer secret".to_string())
        );
    }

    #[test]
    fn test_config_deserialize_with_projects() {
        let yaml = r#"
version: "1.0"
settings:
  log_level: info
  namespace_strategy: prefix
projects:
  dev:
    servers:
      - server1
      - server2
    overrides:
      server1:
        env:
          DEBUG: "true"
"#;
        let config: Config = serde_yaml::from_str(yaml).unwrap();

        assert_eq!(config.projects.len(), 1);
        let project = config.projects.get("dev").unwrap();
        assert_eq!(project.servers, vec!["server1", "server2"]);

        let override_config = project.overrides.get("server1").unwrap();
        assert_eq!(
            override_config.env.as_ref().unwrap().get("DEBUG"),
            Some(&"true".to_string())
        );
    }

    #[test]
    fn test_config_deserialize_with_profiles() {
        let yaml = r#"
version: "1.0"
settings:
  log_level: info
  namespace_strategy: prefix
profiles:
  restricted:
    tools_whitelist:
      - "safe/*"
    tools_blacklist:
      - "dangerous/*"
    log_requests: true
    rate_limit:
      requests_per_minute: 60
"#;
        let config: Config = serde_yaml::from_str(yaml).unwrap();

        assert_eq!(config.profiles.len(), 1);
        let profile = config.profiles.get("restricted").unwrap();
        assert_eq!(profile.tools_whitelist, vec!["safe/*"]);
        assert_eq!(profile.tools_blacklist, vec!["dangerous/*"]);
        assert!(profile.log_requests);
        assert_eq!(profile.rate_limit.as_ref().unwrap().requests_per_minute, 60);
    }

    #[test]
    fn test_config_deserialize_with_http_settings() {
        let yaml = r#"
version: "1.0"
settings:
  log_level: info
  namespace_strategy: prefix
  http:
    enabled: true
    host: "0.0.0.0"
    port: 8080
    localhost_only: false
    max_body_bytes: 2097152
"#;
        let config: Config = serde_yaml::from_str(yaml).unwrap();

        assert!(config.settings.http.enabled);
        assert_eq!(config.settings.http.host, "0.0.0.0");
        assert_eq!(config.settings.http.port, 8080);
        assert!(!config.settings.http.localhost_only);
        assert_eq!(config.settings.http.max_body_bytes, 2097152);
    }

    #[test]
    fn test_config_deserialize_with_auth() {
        let yaml = r#"
version: "1.0"
settings:
  log_level: info
  namespace_strategy: prefix
  auth:
    enabled: true
    username: superadmin
    password_hash: "$2b$12$customhash"
"#;
        let config: Config = serde_yaml::from_str(yaml).unwrap();

        assert!(config.settings.auth.enabled);
        assert_eq!(config.settings.auth.username, "superadmin");
        assert_eq!(config.settings.auth.password_hash, "$2b$12$customhash");
    }

    #[test]
    fn test_config_deserialize_defaults_applied() {
        // Minimal YAML - most fields should get defaults
        let yaml = r#"
version: "1.0"
settings:
  log_level: info
  namespace_strategy: prefix
"#;
        let config: Config = serde_yaml::from_str(yaml).unwrap();

        // HTTP defaults
        assert!(config.settings.http.enabled);
        assert_eq!(config.settings.http.host, "127.0.0.1");
        assert_eq!(config.settings.http.port, 3000);

        // Auth defaults
        assert!(!config.settings.auth.enabled);
        assert_eq!(config.settings.auth.username, "admin");
        assert!(config.settings.auth.password_hash.is_empty());

        // Task defaults
        assert_eq!(config.settings.tasks.completed_task_ttl_secs, 3600);

        // Web defaults
        assert!(config.settings.web.enabled);

        // Stdio defaults
        assert!(!config.settings.stdio.enabled);

        // Protocol version default
        assert_eq!(config.settings.protocol_version, DEFAULT_PROTOCOL_VERSION);
    }

    #[test]
    fn test_config_deserialize_with_disabled_tools() {
        let yaml = r#"
version: "1.0"
settings:
  log_level: info
  namespace_strategy: prefix
  disabled_tools:
    - dangerous_tool
    - another_tool
"#;
        let config: Config = serde_yaml::from_str(yaml).unwrap();

        assert_eq!(config.settings.disabled_tools.len(), 2);
        assert!(config.settings.disabled_tools.contains(&"dangerous_tool".to_string()));
        assert!(config.settings.disabled_tools.contains(&"another_tool".to_string()));
    }

    #[test]
    fn test_server_config_with_env() {
        let yaml = r#"
transport: subprocess
command: python
args:
  - script.py
env:
  PYTHONPATH: /custom/path
  DEBUG: "1"
"#;
        let server: ServerConfig = serde_yaml::from_str(yaml).unwrap();

        assert_eq!(server.env.len(), 2);
        assert_eq!(server.env.get("PYTHONPATH"), Some(&"/custom/path".to_string()));
        assert_eq!(server.env.get("DEBUG"), Some(&"1".to_string()));
    }

    #[test]
    fn test_profile_with_auth_token() {
        let yaml = r#"
tools_whitelist: []
tools_blacklist: []
auth:
  enabled: true
  token: secret-token-123
"#;
        let profile: ProfileConfig = serde_yaml::from_str(yaml).unwrap();

        assert!(profile.auth.is_some());
        let auth = profile.auth.unwrap();
        assert!(auth.enabled);
        assert_eq!(auth.token, Some("secret-token-123".to_string()));
    }

    #[test]
    fn test_profile_allow_all_servers_default() {
        let yaml = r#"
tools_whitelist: []
"#;
        let profile: ProfileConfig = serde_yaml::from_str(yaml).unwrap();

        // allow_all_servers should default to true
        assert!(profile.allow_all_servers);
    }

    #[test]
    fn test_profile_allow_all_servers_false() {
        let yaml = r#"
tools_whitelist: []
allow_all_servers: false
allowed_projects:
  - project1
"#;
        let profile: ProfileConfig = serde_yaml::from_str(yaml).unwrap();

        assert!(!profile.allow_all_servers);
        assert_eq!(profile.allowed_projects, vec!["project1"]);
    }

    // ===================
    // JSON Serialization Tests
    // ===================

    #[test]
    fn test_config_json_roundtrip() {
        let config = Config::default();
        let json = serde_json::to_string(&config).unwrap();
        let deserialized: Config = serde_json::from_str(&json).unwrap();

        assert_eq!(config.version, deserialized.version);
    }

    #[test]
    fn test_server_config_json_roundtrip() {
        let server = ServerConfig {
            transport: "subprocess".to_string(),
            command: Some("node".to_string()),
            args: Some(vec!["--port".to_string(), "3000".to_string()]),
            url: None,
            env: HashMap::from([("NODE_ENV".to_string(), "production".to_string())]),
            headers: HashMap::new(),
        };

        let json = serde_json::to_string(&server).unwrap();
        let deserialized: ServerConfig = serde_json::from_str(&json).unwrap();

        assert_eq!(server, deserialized);
    }
}
