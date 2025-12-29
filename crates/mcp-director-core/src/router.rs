use crate::analytics::{Analytics, RequestLog};
use crate::icon_validator::IconValidator;
use crate::notifications::{Notification, NotificationBus};
use crate::profiles::{ClientProfile, ProfileManager};
use crate::progress::ProgressTracker;
use crate::projects::ProjectManager;
use crate::registry::Registry;
use crate::request_tracker::RequestTracker;
use crate::tasks::{TaskDetails, TaskManager, TaskMetadata, TaskStatus};
use dashmap::DashMap;
use mcp_director_backends::pool::BackendPool;
use mcp_director_backends::traits::{Backend, BackendEventHandler};
use mcp_director_config::schema::{
    is_supported_protocol_version, DEFAULT_PROTOCOL_VERSION, SUPPORTED_PROTOCOL_VERSIONS,
};
use mcp_director_protocol::aggregated::{
    AggregatedPrompt, AggregatedResource, AggregatedTool, Icon, ResourceTemplate,
};
use mcp_director_shared::error::{DirectorError, Result};
use mcp_director_shared::events::{DirectorEvent, EventBus};
use parking_lot::RwLock;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tokio::sync::oneshot;
use tokio::time::{timeout, Duration};
use tracing::{debug, error, info};
use uuid::Uuid;

mod lifecycle;
mod routing;
mod session;
mod tasks;

pub(crate) use routing::RouterBackendHandler;

#[cfg(test)]
mod tests;

pub struct Router {
    registry: Arc<Registry>,
    pool: Arc<BackendPool>,
    profile_manager: Option<Arc<ProfileManager>>,
    project_manager: Option<Arc<ProjectManager>>,
    analytics: Option<Arc<Analytics>>,
    last_config: RwLock<Option<mcp_director_config::schema::Config>>,
    config_path: RwLock<Option<std::path::PathBuf>>,
    event_bus: Arc<EventBus>,
    notification_bus: Arc<NotificationBus>,
    progress_tracker: Arc<ProgressTracker>,
    request_tracker: Arc<RequestTracker>,
    task_manager: Arc<TaskManager>,
    active_sessions: Arc<RwLock<HashSet<String>>>,
    resource_subscriptions: Arc<RwLock<HashMap<String, HashSet<String>>>>,
    client_request_tracker: Arc<ClientRequestTracker>,
}

struct BackendRequestContext<'a> {
    request_tracker: Arc<RequestTracker>,
    progress_tracker: Arc<ProgressTracker>,
    backend_name: &'a str,
    backend: Arc<dyn Backend>,
    method: &'a str,
    params: Value,
    request_id: Option<&'a Value>,
    session_id: Option<&'a str>,
}

#[derive(Default)]
struct ClientRequestTracker {
    pending: DashMap<String, oneshot::Sender<Value>>,
}

impl ClientRequestTracker {
    fn register(&self, id: &Value) -> Option<oneshot::Receiver<Value>> {
        let key = request_id_key(id)?;
        let (tx, rx) = oneshot::channel();
        self.pending.insert(key, tx);
        Some(rx)
    }

    fn resolve(&self, id: &Value, response: Value) -> bool {
        let key = match request_id_key(id) {
            Some(key) => key,
            None => return false,
        };
        if let Some((_, sender)) = self.pending.remove(&key) {
            let _ = sender.send(response);
            return true;
        }
        false
    }
}

fn request_id_key(id: &Value) -> Option<String> {
    match id {
        Value::String(value) => Some(value.clone()),
        Value::Number(value) => Some(value.to_string()),
        _ => None,
    }
}

fn request_key(session_id: Option<&str>, id: &Value) -> Option<String> {
    let request_id = request_id_key(id)?;
    Some(format!("{}:{}", session_id.unwrap_or(""), request_id))
}

fn extract_progress_token(params: &Value) -> Option<String> {
    params
        .get("_meta")
        .and_then(|meta| meta.get("progressToken"))
        .and_then(|token| token.as_str())
        .map(|token| token.to_string())
}

fn negotiate_protocol_version(requested: &str) -> String {
    if is_supported_protocol_version(requested) {
        requested.to_string()
    } else {
        DEFAULT_PROTOCOL_VERSION.to_string()
    }
}

impl Router {
    pub fn new(registry: Arc<Registry>, pool: Arc<BackendPool>) -> Self {
        let notification_bus = Arc::new(NotificationBus::new());
        registry.set_notification_bus(notification_bus.clone());
        Self {
            registry,
            pool,
            profile_manager: None,
            project_manager: None,
            analytics: None,
            last_config: RwLock::new(None),
            config_path: RwLock::new(None),
            event_bus: Arc::new(EventBus::new()),
            notification_bus,
            progress_tracker: Arc::new(ProgressTracker::new()),
            request_tracker: Arc::new(RequestTracker::new()),
            task_manager: Arc::new(TaskManager::new(3600)),
            active_sessions: Arc::new(RwLock::new(HashSet::new())),
            resource_subscriptions: Arc::new(RwLock::new(HashMap::new())),
            client_request_tracker: Arc::new(ClientRequestTracker::default()),
        }
    }

    pub fn events(&self) -> Arc<EventBus> {
        self.event_bus.clone()
    }

    pub fn notifications(&self) -> Arc<NotificationBus> {
        self.notification_bus.clone()
    }

    pub fn request_tracker(&self) -> Arc<RequestTracker> {
        self.request_tracker.clone()
    }

    pub fn get_profile(&self, name: &str) -> Option<Arc<ClientProfile>> {
        self.profile_manager
            .as_ref()
            .and_then(|pm| pm.get_profile(name))
    }

    pub fn list_tools(&self) -> Vec<mcp_director_protocol::aggregated::AggregatedTool> {
        self.registry.list_tools()
    }

    pub fn list_backends(&self) -> Vec<String> {
        self.pool
            .list_backends()
            .into_iter()
            .map(|b| b.name().to_string())
            .collect()
    }

    pub fn get_backend(&self, name: &str) -> Option<Arc<dyn mcp_director_backends::traits::Backend>> {
        self.pool.get_backend(name)
    }

    pub fn list_projects(&self) -> Vec<String> {
        self.project_manager
            .as_ref()
            .map(|pm| pm.list_projects())
            .unwrap_or_default()
    }

    pub fn list_profiles(&self) -> Vec<String> {
        self.profile_manager
            .as_ref()
            .map(|pm| pm.list_profiles())
            .unwrap_or_default()
    }

    pub fn get_project_config(
        &self,
        name: &str,
    ) -> Option<mcp_director_config::schema::ProjectConfig> {
        self.project_manager
            .as_ref()
            .and_then(|pm| pm.get_project_config(name))
    }

    pub fn disabled_tools(&self) -> HashSet<String> {
        self.get_config()
            .map(|config| config.settings.disabled_tools.into_iter().collect())
            .unwrap_or_default()
    }

    pub async fn analytics_health(&self) -> Option<bool> {
        match &self.analytics {
            Some(analytics) => Some(analytics.is_healthy().await),
            None => None,
        }
    }

    pub fn get_config(&self) -> Option<mcp_director_config::schema::Config> {
        self.last_config.read().clone()
    }

    pub fn get_config_path(&self) -> Option<std::path::PathBuf> {
        self.config_path.read().clone()
    }
}
