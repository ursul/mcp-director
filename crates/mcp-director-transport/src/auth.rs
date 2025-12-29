use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::net::IpAddr;
use std::time::Duration;
use tokio::sync::RwLock;
use url::Url;

pub const DEFAULT_SCOPE: &str = "mcp";
pub const DEFAULT_SCOPES: [&str; 1] = [DEFAULT_SCOPE];
const CLIENT_METADATA_TIMEOUT_SECS: u64 = 10;

#[derive(Clone, Debug)]
pub struct ClientRegistration {
    pub client_id: String,
    pub redirect_uris: Vec<String>,
    pub client_name: Option<String>,
    pub created_at: u64,
}

#[derive(Clone, Debug)]
pub struct PendingAuthorization {
    pub client_id: String,
    pub redirect_uri: String,
    pub state: Option<String>,
    pub scope: String,
    pub resource: String,
    pub code_challenge: String,
    pub code_challenge_method: String,
    pub expires_at: u64,
}

#[derive(Clone, Debug)]
pub struct AuthorizationCode {
    pub client_id: String,
    pub redirect_uri: String,
    pub scope: String,
    pub resource: String,
    pub code_challenge: String,
    pub code_challenge_method: String,
    pub expires_at: u64,
}

#[derive(Clone, Debug)]
pub struct AccessToken {
    pub client_id: String,
    pub scope: String,
    pub resource: String,
    pub expires_at: u64,
}

#[derive(Clone, Debug)]
pub struct AdminSession {
    pub csrf_token: String,
    pub expires_at: u64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ClientMetadataDocument {
    pub redirect_uris: Vec<String>,
    pub client_name: Option<String>,
    pub grant_types: Option<Vec<String>>,
    pub response_types: Option<Vec<String>>,
    pub token_endpoint_auth_method: Option<String>,
}

pub struct AuthState {
    clients: RwLock<HashMap<String, ClientRegistration>>,
    pending: RwLock<HashMap<String, PendingAuthorization>>,
    codes: RwLock<HashMap<String, AuthorizationCode>>,
    tokens: RwLock<HashMap<String, AccessToken>>,
    admin_sessions: RwLock<HashMap<String, AdminSession>>,
}

impl Default for AuthState {
    fn default() -> Self {
        Self::new()
    }
}

impl AuthState {
    pub fn new() -> Self {
        Self {
            clients: RwLock::new(HashMap::new()),
            pending: RwLock::new(HashMap::new()),
            codes: RwLock::new(HashMap::new()),
            tokens: RwLock::new(HashMap::new()),
            admin_sessions: RwLock::new(HashMap::new()),
        }
    }

    pub async fn register_client(&self, client: ClientRegistration) {
        self.clients
            .write()
            .await
            .insert(client.client_id.clone(), client);
    }

    pub async fn get_client(&self, client_id: &str) -> Option<ClientRegistration> {
        self.clients.read().await.get(client_id).cloned()
    }

    pub async fn store_pending(&self, id: String, pending: PendingAuthorization) {
        self.pending.write().await.insert(id, pending);
    }

    pub async fn take_pending(&self, id: &str, now_ms: u64) -> Option<PendingAuthorization> {
        let mut pending = self.pending.write().await;
        match pending.get(id) {
            Some(entry) if entry.expires_at > now_ms => pending.remove(id),
            Some(_) => {
                pending.remove(id);
                None
            }
            None => None,
        }
    }

    pub async fn store_code(&self, code: String, entry: AuthorizationCode) {
        self.codes.write().await.insert(code, entry);
    }

    pub async fn take_code(&self, code: &str, now_ms: u64) -> Option<AuthorizationCode> {
        let mut codes = self.codes.write().await;
        match codes.get(code) {
            Some(entry) if entry.expires_at > now_ms => codes.remove(code),
            Some(_) => {
                codes.remove(code);
                None
            }
            None => None,
        }
    }

    pub async fn store_token(&self, token: String, entry: AccessToken) {
        let key = hash_token(&token);
        self.tokens.write().await.insert(key, entry);
    }

    pub async fn get_token(&self, token: &str, now_ms: u64) -> Option<AccessToken> {
        let key = hash_token(token);
        let mut tokens = self.tokens.write().await;
        match tokens.get(&key) {
            Some(entry) if entry.expires_at > now_ms => Some(entry.clone()),
            Some(_) => {
                tokens.remove(&key);
                None
            }
            None => None,
        }
    }

    pub async fn store_admin_session(&self, token: String, session: AdminSession) {
        let key = hash_token(&token);
        self.admin_sessions.write().await.insert(key, session);
    }

    pub async fn get_admin_session(&self, token: &str, now_ms: u64) -> Option<AdminSession> {
        let key = hash_token(token);
        let mut sessions = self.admin_sessions.write().await;
        match sessions.get(&key) {
            Some(entry) if entry.expires_at > now_ms => Some(entry.clone()),
            Some(_) => {
                sessions.remove(&key);
                None
            }
            None => None,
        }
    }

    pub async fn remove_admin_session(&self, token: &str) {
        let key = hash_token(token);
        self.admin_sessions.write().await.remove(&key);
    }
}

fn hash_token(token: &str) -> String {
    let digest = Sha256::digest(token.as_bytes());
    let mut value = String::with_capacity(64);
    for byte in digest.iter() {
        value.push_str(&format!("{:02x}", byte));
    }
    value
}

fn is_disallowed_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_unspecified()
        }
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unique_local()
                || v6.is_unicast_link_local()
                || v6.is_unspecified()
        }
    }
}

fn validate_metadata_url(url: &Url) -> Result<(), String> {
    let scheme = url.scheme();
    if scheme != "http" && scheme != "https" {
        return Err(format!(
            "Client metadata URL must use http or https, got: {}",
            scheme
        ));
    }

    let host = url
        .host_str()
        .ok_or_else(|| "Client metadata URL missing host".to_string())?;
    let normalized = host.trim_end_matches('.').to_ascii_lowercase();
    if normalized == "localhost"
        || normalized.ends_with(".localhost")
        || normalized.ends_with(".local")
    {
        return Err("Client metadata URL points to a local host".to_string());
    }

    if let Ok(ip) = normalized.parse::<IpAddr>() {
        if is_disallowed_ip(ip) {
            return Err("Client metadata URL points to a private IP".to_string());
        }
    }

    Ok(())
}

pub async fn fetch_client_metadata(url: &str) -> Result<ClientMetadataDocument, String> {
    let parsed =
        Url::parse(url).map_err(|e| format!("Invalid client metadata URL: {}", e))?;
    validate_metadata_url(&parsed)?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(CLIENT_METADATA_TIMEOUT_SECS))
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {}", e))?;
    let response = client
        .get(parsed)
        .send()
        .await
        .map_err(|e| format!("Failed to fetch client metadata: {}", e))?;
    if !response.status().is_success() {
        return Err(format!(
            "Client metadata fetch failed with status {}",
            response.status()
        ));
    }
    response
        .json::<ClientMetadataDocument>()
        .await
        .map_err(|e| format!("Invalid client metadata JSON: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{admin_authorized, parse_basic_auth};
    use crate::http::{insert_www_authenticate, HttpContext};
    use crate::metrics::MetricsRegistry;
    use axum::http::{header, HeaderMap};
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    use bcrypt::hash;
    use mcp_director_backends::pool::BackendPool;
    use mcp_director_core::profiles::ProfileManager;
    use mcp_director_core::projects::ProjectManager;
    use mcp_director_core::registry::Registry;
    use mcp_director_core::router::Router;
    use std::collections::HashMap;
    use std::net::{Ipv4Addr, Ipv6Addr};
    use std::sync::Arc;
    use tokio::sync::RwLock;

    // ===================
    // hash_token Tests
    // ===================

    #[test]
    fn test_hash_token_produces_hex_string() {
        let result = hash_token("test-token");
        assert_eq!(result.len(), 64); // SHA-256 produces 32 bytes = 64 hex chars
        assert!(result.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn test_hash_token_same_input_same_output() {
        let result1 = hash_token("same-token");
        let result2 = hash_token("same-token");
        assert_eq!(result1, result2);
    }

    #[test]
    fn test_hash_token_different_input_different_output() {
        let result1 = hash_token("token-1");
        let result2 = hash_token("token-2");
        assert_ne!(result1, result2);
    }

    #[test]
    fn test_hash_token_empty_string() {
        let result = hash_token("");
        assert_eq!(result.len(), 64);
    }

    // ===================
    // is_disallowed_ip Tests
    // ===================

    #[test]
    fn test_is_disallowed_ip_private_ipv4() {
        assert!(is_disallowed_ip(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1))));
        assert!(is_disallowed_ip(IpAddr::V4(Ipv4Addr::new(172, 16, 0, 1))));
        assert!(is_disallowed_ip(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 1))));
    }

    #[test]
    fn test_is_disallowed_ip_loopback() {
        assert!(is_disallowed_ip(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1))));
        assert!(is_disallowed_ip(IpAddr::V6(Ipv6Addr::LOCALHOST)));
    }

    #[test]
    fn test_is_disallowed_ip_link_local() {
        assert!(is_disallowed_ip(IpAddr::V4(Ipv4Addr::new(169, 254, 1, 1))));
    }

    #[test]
    fn test_is_disallowed_ip_broadcast() {
        assert!(is_disallowed_ip(IpAddr::V4(Ipv4Addr::BROADCAST)));
    }

    #[test]
    fn test_is_disallowed_ip_unspecified() {
        assert!(is_disallowed_ip(IpAddr::V4(Ipv4Addr::UNSPECIFIED)));
        assert!(is_disallowed_ip(IpAddr::V6(Ipv6Addr::UNSPECIFIED)));
    }

    #[test]
    fn test_is_disallowed_ip_public_allowed() {
        assert!(!is_disallowed_ip(IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8))));
        assert!(!is_disallowed_ip(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1))));
    }

    // ===================
    // validate_metadata_url Tests
    // ===================

    #[test]
    fn test_validate_metadata_url_valid_https() {
        let url = Url::parse("https://example.com/.well-known/oauth").unwrap();
        assert!(validate_metadata_url(&url).is_ok());
    }

    #[test]
    fn test_validate_metadata_url_valid_http() {
        let url = Url::parse("http://example.com/metadata").unwrap();
        assert!(validate_metadata_url(&url).is_ok());
    }

    #[test]
    fn test_validate_metadata_url_invalid_scheme() {
        let url = Url::parse("ftp://example.com/metadata").unwrap();
        let result = validate_metadata_url(&url);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("http or https"));
    }

    #[test]
    fn test_validate_metadata_url_localhost_rejected() {
        let url = Url::parse("https://localhost/metadata").unwrap();
        let result = validate_metadata_url(&url);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("local host"));
    }

    #[test]
    fn test_validate_metadata_url_localhost_subdomain_rejected() {
        let url = Url::parse("https://api.localhost/metadata").unwrap();
        let result = validate_metadata_url(&url);
        assert!(result.is_err());
    }

    #[test]
    fn test_validate_metadata_url_local_domain_rejected() {
        let url = Url::parse("https://myapp.local/metadata").unwrap();
        let result = validate_metadata_url(&url);
        assert!(result.is_err());
    }

    #[test]
    fn test_validate_metadata_url_private_ip_rejected() {
        let url = Url::parse("https://192.168.1.1/metadata").unwrap();
        let result = validate_metadata_url(&url);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("private IP"));
    }

    #[test]
    fn test_validate_metadata_url_loopback_ip_rejected() {
        let url = Url::parse("https://127.0.0.1/metadata").unwrap();
        let result = validate_metadata_url(&url);
        assert!(result.is_err());
    }

    // ===================
    // AuthState Tests
    // ===================

    #[test]
    fn test_auth_state_new() {
        let state = AuthState::new();
        // Should not panic
        assert!(true);
    }

    #[test]
    fn test_auth_state_default() {
        let state = AuthState::default();
        // Should be equivalent to new()
        assert!(true);
    }

    #[tokio::test]
    async fn test_auth_state_register_and_get_client() {
        let state = AuthState::new();
        let client = ClientRegistration {
            client_id: "client-123".to_string(),
            redirect_uris: vec!["https://example.com/callback".to_string()],
            client_name: Some("Test Client".to_string()),
            created_at: 1000,
        };

        state.register_client(client.clone()).await;
        let retrieved = state.get_client("client-123").await;

        assert!(retrieved.is_some());
        let retrieved = retrieved.unwrap();
        assert_eq!(retrieved.client_id, "client-123");
        assert_eq!(retrieved.client_name, Some("Test Client".to_string()));
    }

    #[tokio::test]
    async fn test_auth_state_get_client_not_found() {
        let state = AuthState::new();
        let result = state.get_client("nonexistent").await;
        assert!(result.is_none());
    }

    #[tokio::test]
    async fn test_auth_state_store_and_take_pending() {
        let state = AuthState::new();
        let pending = PendingAuthorization {
            client_id: "client-1".to_string(),
            redirect_uri: "https://example.com/cb".to_string(),
            state: Some("state-123".to_string()),
            scope: "mcp".to_string(),
            resource: "res-1".to_string(),
            code_challenge: "challenge".to_string(),
            code_challenge_method: "S256".to_string(),
            expires_at: u64::MAX,
        };

        state.store_pending("pending-1".to_string(), pending).await;
        let taken = state.take_pending("pending-1", 1000).await;

        assert!(taken.is_some());
        assert_eq!(taken.unwrap().client_id, "client-1");

        // Should be removed after take
        let taken_again = state.take_pending("pending-1", 1000).await;
        assert!(taken_again.is_none());
    }

    #[tokio::test]
    async fn test_auth_state_take_pending_expired() {
        let state = AuthState::new();
        let pending = PendingAuthorization {
            client_id: "client-1".to_string(),
            redirect_uri: "https://example.com/cb".to_string(),
            state: None,
            scope: "mcp".to_string(),
            resource: "res-1".to_string(),
            code_challenge: "challenge".to_string(),
            code_challenge_method: "S256".to_string(),
            expires_at: 500, // Already expired
        };

        state.store_pending("pending-1".to_string(), pending).await;
        let taken = state.take_pending("pending-1", 1000).await; // now_ms > expires_at

        assert!(taken.is_none());
    }

    #[tokio::test]
    async fn test_auth_state_store_and_take_code() {
        let state = AuthState::new();
        let code_entry = AuthorizationCode {
            client_id: "client-1".to_string(),
            redirect_uri: "https://example.com/cb".to_string(),
            scope: "mcp".to_string(),
            resource: "res-1".to_string(),
            code_challenge: "challenge".to_string(),
            code_challenge_method: "S256".to_string(),
            expires_at: u64::MAX,
        };

        state.store_code("code-abc".to_string(), code_entry).await;
        let taken = state.take_code("code-abc", 1000).await;

        assert!(taken.is_some());
        assert_eq!(taken.unwrap().client_id, "client-1");

        // Should be removed after take
        let taken_again = state.take_code("code-abc", 1000).await;
        assert!(taken_again.is_none());
    }

    #[tokio::test]
    async fn test_auth_state_take_code_expired() {
        let state = AuthState::new();
        let code_entry = AuthorizationCode {
            client_id: "client-1".to_string(),
            redirect_uri: "https://example.com/cb".to_string(),
            scope: "mcp".to_string(),
            resource: "res-1".to_string(),
            code_challenge: "challenge".to_string(),
            code_challenge_method: "S256".to_string(),
            expires_at: 500,
        };

        state.store_code("code-abc".to_string(), code_entry).await;
        let taken = state.take_code("code-abc", 1000).await;

        assert!(taken.is_none());
    }

    #[tokio::test]
    async fn test_auth_state_store_and_get_token() {
        let state = AuthState::new();
        let token_entry = AccessToken {
            client_id: "client-1".to_string(),
            scope: "mcp".to_string(),
            resource: "res-1".to_string(),
            expires_at: u64::MAX,
        };

        state.store_token("token-xyz".to_string(), token_entry).await;
        let retrieved = state.get_token("token-xyz", 1000).await;

        assert!(retrieved.is_some());
        assert_eq!(retrieved.unwrap().client_id, "client-1");
    }

    #[tokio::test]
    async fn test_auth_state_get_token_expired() {
        let state = AuthState::new();
        let token_entry = AccessToken {
            client_id: "client-1".to_string(),
            scope: "mcp".to_string(),
            resource: "res-1".to_string(),
            expires_at: 500,
        };

        state.store_token("token-xyz".to_string(), token_entry).await;
        let retrieved = state.get_token("token-xyz", 1000).await;

        assert!(retrieved.is_none());
    }

    #[tokio::test]
    async fn test_auth_state_admin_session() {
        let state = AuthState::new();
        let session = AdminSession {
            csrf_token: "csrf-123".to_string(),
            expires_at: u64::MAX,
        };

        state.store_admin_session("session-token".to_string(), session).await;
        let retrieved = state.get_admin_session("session-token", 1000).await;

        assert!(retrieved.is_some());
        assert_eq!(retrieved.unwrap().csrf_token, "csrf-123");
    }

    #[tokio::test]
    async fn test_auth_state_admin_session_expired() {
        let state = AuthState::new();
        let session = AdminSession {
            csrf_token: "csrf-123".to_string(),
            expires_at: 500,
        };

        state.store_admin_session("session-token".to_string(), session).await;
        let retrieved = state.get_admin_session("session-token", 1000).await;

        assert!(retrieved.is_none());
    }

    #[tokio::test]
    async fn test_auth_state_remove_admin_session() {
        let state = AuthState::new();
        let session = AdminSession {
            csrf_token: "csrf-123".to_string(),
            expires_at: u64::MAX,
        };

        state.store_admin_session("session-token".to_string(), session).await;
        state.remove_admin_session("session-token").await;

        let retrieved = state.get_admin_session("session-token", 1000).await;
        assert!(retrieved.is_none());
    }

    // ===================
    // ClientMetadataDocument Tests
    // ===================

    #[test]
    fn test_client_metadata_document_deserialize() {
        let json = r#"{
            "redirect_uris": ["https://example.com/callback"],
            "client_name": "Test App",
            "grant_types": ["authorization_code"],
            "response_types": ["code"],
            "token_endpoint_auth_method": "none"
        }"#;

        let doc: ClientMetadataDocument = serde_json::from_str(json).unwrap();
        assert_eq!(doc.redirect_uris, vec!["https://example.com/callback"]);
        assert_eq!(doc.client_name, Some("Test App".to_string()));
    }

    #[test]
    fn test_client_metadata_document_minimal() {
        let json = r#"{"redirect_uris": ["https://example.com/cb"]}"#;
        let doc: ClientMetadataDocument = serde_json::from_str(json).unwrap();
        assert_eq!(doc.redirect_uris.len(), 1);
        assert!(doc.client_name.is_none());
    }

    #[test]
    fn test_parse_basic_auth_valid() {
        let credentials = STANDARD.encode("user:pass");
        let mut headers = HeaderMap::new();
        headers.insert(
            header::AUTHORIZATION,
            format!("Basic {}", credentials).parse().unwrap(),
        );
        let parsed = parse_basic_auth(&headers).unwrap();
        assert_eq!(parsed.0, "user");
        assert_eq!(parsed.1, "pass");
    }

    #[test]
    fn test_parse_basic_auth_invalid() {
        let headers = HeaderMap::new();
        assert!(parse_basic_auth(&headers).is_none());

        let mut headers = HeaderMap::new();
        headers.insert(header::AUTHORIZATION, "Bearer nope".parse().unwrap());
        assert!(parse_basic_auth(&headers).is_none());

        let mut headers = HeaderMap::new();
        headers.insert(header::AUTHORIZATION, "Basic not-base64".parse().unwrap());
        assert!(parse_basic_auth(&headers).is_none());
    }

    async fn setup_context_with_admin() -> Arc<HttpContext> {
        let registry = Arc::new(Registry::new(
            mcp_director_protocol::namespace::NamespaceStrategy::Prefix,
        ));
        let pool = Arc::new(BackendPool::new());
        let profile_manager = Arc::new(ProfileManager::new(HashMap::new()));
        let project_manager = Arc::new(ProjectManager::new(HashMap::new()));
        let router = Router::new(registry, pool)
            .with_profiles(profile_manager)
            .with_projects(project_manager);

        let mut config = mcp_director_config::schema::Config::default();
        config.settings.auth.enabled = true;
        config.settings.auth.username = "admin".to_string();
        config.settings.auth.password_hash =
            hash("secret", bcrypt::DEFAULT_COST).unwrap();
        router.reload_config(config).await.unwrap();

        Arc::new(HttpContext {
            router: Arc::new(router),
            sessions: RwLock::new(HashMap::new()),
            http_clients: RwLock::new(HashMap::new()),
            auth_state: Arc::new(AuthState::new()),
            metrics: Arc::new(MetricsRegistry::new()),
            rate_limiter: None,
        })
    }

    #[tokio::test]
    async fn test_admin_authorized_valid_and_invalid() {
        let context = setup_context_with_admin().await;
        let mut headers = HeaderMap::new();
        let invalid = STANDARD.encode("admin:wrong");
        headers.insert(
            header::AUTHORIZATION,
            format!("Basic {}", invalid).parse().unwrap(),
        );
        assert!(!admin_authorized(&context, &headers));

        let mut headers = HeaderMap::new();
        let valid = STANDARD.encode("admin:secret");
        headers.insert(
            header::AUTHORIZATION,
            format!("Basic {}", valid).parse().unwrap(),
        );
        assert!(admin_authorized(&context, &headers));
    }

    #[tokio::test]
    async fn test_insert_www_authenticate_header() {
        let context = setup_context_with_admin().await;
        let mut response_headers = HeaderMap::new();
        let request_headers = HeaderMap::new();
        insert_www_authenticate(&mut response_headers, &context, &request_headers);
        let value = response_headers
            .get(header::WWW_AUTHENTICATE)
            .unwrap()
            .to_str()
            .unwrap();
        assert!(value.contains("Bearer"));
    }
}
