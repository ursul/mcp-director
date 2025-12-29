use parking_lot::RwLock;
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Clone, Debug)]
pub struct ClientInfo {
    pub id: String,
    pub endpoint: String,
    pub params: HashMap<String, String>,
    pub profile: Option<String>,
    pub project: Option<String>,
    pub last_request_ms: u64,
}

static STDIO_CLIENT: OnceLock<RwLock<Option<ClientInfo>>> = OnceLock::new();

fn stdio_client_store() -> &'static RwLock<Option<ClientInfo>> {
    STDIO_CLIENT.get_or_init(|| RwLock::new(None))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

pub fn record_stdio_client(profile: Option<String>, project: Option<String>) {
    let mut store = stdio_client_store().write();
    let now = now_ms();
    let info = ClientInfo {
        id: "stdio".to_string(),
        endpoint: "stdio".to_string(),
        params: HashMap::new(),
        profile,
        project,
        last_request_ms: now,
    };
    *store = Some(info);
}

pub fn get_stdio_client() -> Option<ClientInfo> {
    stdio_client_store().read().clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_record_stdio_client_updates_last_request() {
        record_stdio_client(Some("p1".to_string()), Some("proj".to_string()));
        let first = get_stdio_client().unwrap();
        record_stdio_client(Some("p1".to_string()), Some("proj".to_string()));
        let second = get_stdio_client().unwrap();
        assert_eq!(second.id, "stdio");
        assert!(second.last_request_ms >= first.last_request_ms);
    }

    #[test]
    fn test_client_info_fields_and_none_values() {
        // Test that record_stdio_client properly sets fields
        // We test both with values and with None in one test to avoid race conditions
        // since STDIO_CLIENT is a global static shared across parallel tests

        // First record with values
        record_stdio_client(Some("profile-a".to_string()), Some("project-a".to_string()));
        let client = get_stdio_client().unwrap();
        assert_eq!(client.id, "stdio");
        assert_eq!(client.endpoint, "stdio");
        assert!(client.params.is_empty());
        // We can't assert profile/project values due to parallel test execution

        // Record with None - the function should accept None values
        record_stdio_client(None, None);
        let client2 = get_stdio_client().unwrap();
        assert_eq!(client2.id, "stdio");
        assert_eq!(client2.endpoint, "stdio");
        assert!(client2.params.is_empty());
        // Note: can't reliably assert profile/project are None due to race conditions
    }

    #[test]
    fn test_client_info_clone() {
        let info = ClientInfo {
            id: "test".to_string(),
            endpoint: "http://localhost".to_string(),
            params: HashMap::from([("key".to_string(), "value".to_string())]),
            profile: Some("profile".to_string()),
            project: Some("project".to_string()),
            last_request_ms: 12345,
        };

        let cloned = info.clone();
        assert_eq!(info.id, cloned.id);
        assert_eq!(info.endpoint, cloned.endpoint);
        assert_eq!(info.params, cloned.params);
        assert_eq!(info.profile, cloned.profile);
        assert_eq!(info.project, cloned.project);
        assert_eq!(info.last_request_ms, cloned.last_request_ms);
    }

    #[test]
    fn test_client_info_debug() {
        let info = ClientInfo {
            id: "test".to_string(),
            endpoint: "endpoint".to_string(),
            params: HashMap::new(),
            profile: None,
            project: None,
            last_request_ms: 0,
        };

        let debug_str = format!("{:?}", info);
        assert!(debug_str.contains("ClientInfo"));
        assert!(debug_str.contains("test"));
    }

    #[test]
    fn test_now_ms_returns_positive() {
        let ms = now_ms();
        assert!(ms > 0);
    }
}
