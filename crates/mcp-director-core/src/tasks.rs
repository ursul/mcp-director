use dashmap::DashMap;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tracing::debug;
use uuid::Uuid;

/// Maximum age for pending/running tasks before they are considered abandoned (1 hour)
const PENDING_TASK_MAX_AGE_SECS: u64 = 3600;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TaskStatus {
    Pending,
    Running,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TaskMetadata {
    pub name: Option<String>,
    pub description: Option<String>,
    pub priority: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct TaskDetails {
    pub method: String,
    pub params: serde_json::Value,
    pub metadata: TaskMetadata,
    pub backend_name: Option<String>,
    pub session_id: Option<String>,
    pub request_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub method: String,
    pub params: serde_json::Value,
    pub status: TaskStatus,
    pub result: Option<serde_json::Value>,
    pub error: Option<serde_json::Value>,
    pub created_at_ms: u64,
    pub completed_at_ms: Option<u64>,
    #[serde(default)]
    pub metadata: TaskMetadata,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backend_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

#[derive(Debug)]
pub struct TaskManager {
    tasks: DashMap<String, Task>,
    completed_task_ttl_secs: AtomicU64,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

impl TaskManager {
    pub fn new(completed_task_ttl_secs: u64) -> Self {
        Self {
            tasks: DashMap::new(),
            completed_task_ttl_secs: AtomicU64::new(completed_task_ttl_secs),
        }
    }

    pub fn create_task(
        &self,
        method: String,
        params: serde_json::Value,
        metadata: TaskMetadata,
        backend_name: Option<String>,
        session_id: Option<String>,
        request_key: Option<String>,
    ) -> String {
        let task_id = Uuid::new_v4().to_string();
        self.create_task_with_id(
            task_id.clone(),
            TaskDetails {
                method,
                params,
                metadata,
                backend_name,
                session_id,
                request_key,
            },
        );
        task_id
    }

    pub fn create_task_with_id(
        &self,
        task_id: String,
        details: TaskDetails,
    ) -> String {
        let task = Task {
            id: task_id.clone(),
            method: details.method,
            params: details.params,
            status: TaskStatus::Pending,
            result: None,
            error: None,
            created_at_ms: now_ms(),
            completed_at_ms: None,
            metadata: details.metadata,
            request_key: details.request_key,
            backend_name: details.backend_name,
            session_id: details.session_id,
        };
        self.tasks.insert(task_id.clone(), task);
        task_id
    }

    pub fn get_task(&self, task_id: &str) -> Option<Task> {
        self.tasks.get(task_id).map(|entry| entry.clone())
    }

    pub fn update_status(&self, task_id: &str, status: TaskStatus) {
        if let Some(mut entry) = self.tasks.get_mut(task_id) {
            entry.status = status.clone();
            if matches!(status, TaskStatus::Completed | TaskStatus::Failed | TaskStatus::Cancelled) {
                entry.completed_at_ms = Some(now_ms());
            }
        }
    }

    pub fn set_running(&self, task_id: &str) {
        self.update_status(task_id, TaskStatus::Running);
    }

    pub fn set_result(&self, task_id: &str, result: serde_json::Value) {
        if let Some(mut entry) = self.tasks.get_mut(task_id) {
            entry.result = Some(result);
            entry.status = TaskStatus::Completed;
            entry.completed_at_ms = Some(now_ms());
        }
    }

    pub fn set_error(&self, task_id: &str, error: serde_json::Value) {
        if let Some(mut entry) = self.tasks.get_mut(task_id) {
            entry.error = Some(error);
            entry.status = TaskStatus::Failed;
            entry.completed_at_ms = Some(now_ms());
        }
    }

    pub fn cancel_task(&self, task_id: &str) {
        self.update_status(task_id, TaskStatus::Cancelled);
    }

    pub fn list_tasks(&self) -> Vec<Task> {
        self.tasks.iter().map(|entry| entry.clone()).collect()
    }

    pub fn list_tasks_filtered(&self, status: Option<TaskStatus>) -> Vec<Task> {
        let mut tasks = self.list_tasks();
        if let Some(status) = status {
            tasks.retain(|task| task.status == status);
        }
        tasks
    }

    /// Cleans up old tasks from memory.
    ///
    /// This removes:
    /// - Completed/failed/cancelled tasks older than the configured TTL
    /// - Pending/running tasks older than PENDING_TASK_MAX_AGE_SECS (abandoned tasks)
    pub fn cleanup_old_tasks(&self) {
        let now = now_ms();
        let completed_ttl_secs = self.completed_task_ttl_secs.load(Ordering::Relaxed);
        let completed_ttl_ms = Duration::from_secs(completed_ttl_secs).as_millis() as u64;
        let pending_max_age_ms = Duration::from_secs(PENDING_TASK_MAX_AGE_SECS).as_millis() as u64;

        let before_count = self.tasks.len();
        self.tasks.retain(|_, task| {
            match task.status {
                TaskStatus::Completed | TaskStatus::Failed | TaskStatus::Cancelled => {
                    // Remove completed tasks after TTL
                    if let Some(completed_at) = task.completed_at_ms {
                        now.saturating_sub(completed_at) < completed_ttl_ms
                    } else {
                        // Completed task without timestamp - keep it for TTL from creation
                        now.saturating_sub(task.created_at_ms) < completed_ttl_ms
                    }
                }
                TaskStatus::Pending | TaskStatus::Running => {
                    // Remove abandoned pending/running tasks
                    let age = now.saturating_sub(task.created_at_ms);
                    if age >= pending_max_age_ms {
                        debug!(
                            "Removing abandoned {} task '{}' (age: {}s)",
                            if task.status == TaskStatus::Pending { "pending" } else { "running" },
                            task.id,
                            age / 1000
                        );
                        false
                    } else {
                        true
                    }
                }
            }
        });

        let removed = before_count - self.tasks.len();
        if removed > 0 {
            debug!("Task cleanup: removed {} old tasks", removed);
        }
    }

    pub fn remove_tasks_for_session(&self, session_id: &str) {
        self.tasks
            .retain(|_, task| task.session_id.as_deref() != Some(session_id));
    }

    pub fn set_completed_task_ttl_secs(&self, ttl_secs: u64) {
        self.completed_task_ttl_secs
            .store(ttl_secs, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // ===================
    // TaskStatus Tests
    // ===================

    #[test]
    fn test_task_status_eq() {
        assert_eq!(TaskStatus::Pending, TaskStatus::Pending);
        assert_eq!(TaskStatus::Running, TaskStatus::Running);
        assert_eq!(TaskStatus::Completed, TaskStatus::Completed);
        assert_eq!(TaskStatus::Failed, TaskStatus::Failed);
        assert_eq!(TaskStatus::Cancelled, TaskStatus::Cancelled);
        assert_ne!(TaskStatus::Pending, TaskStatus::Running);
    }

    #[test]
    fn test_task_status_serialize() {
        assert_eq!(serde_json::to_string(&TaskStatus::Pending).unwrap(), "\"pending\"");
        assert_eq!(serde_json::to_string(&TaskStatus::Running).unwrap(), "\"running\"");
        assert_eq!(serde_json::to_string(&TaskStatus::Completed).unwrap(), "\"completed\"");
        assert_eq!(serde_json::to_string(&TaskStatus::Failed).unwrap(), "\"failed\"");
        assert_eq!(serde_json::to_string(&TaskStatus::Cancelled).unwrap(), "\"cancelled\"");
    }

    #[test]
    fn test_task_status_deserialize() {
        assert_eq!(serde_json::from_str::<TaskStatus>("\"pending\"").unwrap(), TaskStatus::Pending);
        assert_eq!(serde_json::from_str::<TaskStatus>("\"running\"").unwrap(), TaskStatus::Running);
    }

    // ===================
    // TaskMetadata Tests
    // ===================

    #[test]
    fn test_task_metadata_default() {
        let meta = TaskMetadata::default();
        assert!(meta.name.is_none());
        assert!(meta.description.is_none());
        assert!(meta.priority.is_none());
    }

    #[test]
    fn test_task_metadata_with_values() {
        let meta = TaskMetadata {
            name: Some("Test Task".to_string()),
            description: Some("A test task".to_string()),
            priority: Some(1.5),
        };
        assert_eq!(meta.name, Some("Test Task".to_string()));
        assert_eq!(meta.priority, Some(1.5));
    }

    // ===================
    // TaskManager Constructor Tests
    // ===================

    #[test]
    fn test_task_manager_new() {
        let manager = TaskManager::new(60);
        assert!(manager.list_tasks().is_empty());
    }

    #[test]
    fn test_task_manager_new_zero_ttl() {
        let manager = TaskManager::new(0);
        assert!(manager.list_tasks().is_empty());
    }

    // ===================
    // Create Task Tests
    // ===================

    #[test]
    fn test_task_manager_create_get_list() {
        let manager = TaskManager::new(60);
        let id = manager.create_task(
            "tools/call".to_string(),
            json!({"name": "t"}),
            TaskMetadata::default(),
            Some("backend".to_string()),
            Some("session".to_string()),
            None,
        );
        let task = manager.get_task(&id).expect("task missing");
        assert_eq!(task.method, "tools/call");
        assert_eq!(manager.list_tasks().len(), 1);
    }

    #[test]
    fn test_create_task_generates_uuid() {
        let manager = TaskManager::new(60);
        let id1 = manager.create_task(
            "test".to_string(),
            json!({}),
            TaskMetadata::default(),
            None,
            None,
            None,
        );
        let id2 = manager.create_task(
            "test".to_string(),
            json!({}),
            TaskMetadata::default(),
            None,
            None,
            None,
        );
        assert_ne!(id1, id2);
        // UUIDs should be 36 chars
        assert_eq!(id1.len(), 36);
    }

    #[test]
    fn test_create_task_with_custom_id() {
        let manager = TaskManager::new(60);
        let custom_id = "my-custom-task-id".to_string();
        let returned_id = manager.create_task_with_id(
            custom_id.clone(),
            TaskDetails {
                method: "test".to_string(),
                params: json!({}),
                metadata: TaskMetadata::default(),
                backend_name: None,
                session_id: None,
                request_key: None,
            },
        );
        assert_eq!(returned_id, custom_id);
        assert!(manager.get_task(&custom_id).is_some());
    }

    #[test]
    fn test_create_task_initial_status_pending() {
        let manager = TaskManager::new(60);
        let id = manager.create_task(
            "test".to_string(),
            json!({}),
            TaskMetadata::default(),
            None,
            None,
            None,
        );
        let task = manager.get_task(&id).unwrap();
        assert_eq!(task.status, TaskStatus::Pending);
        assert!(task.completed_at_ms.is_none());
    }

    #[test]
    fn test_create_task_with_all_fields() {
        let manager = TaskManager::new(60);
        let meta = TaskMetadata {
            name: Some("My Task".to_string()),
            description: Some("Description".to_string()),
            priority: Some(2.0),
        };
        let id = manager.create_task(
            "tools/call".to_string(),
            json!({"arg": 123}),
            meta,
            Some("backend1".to_string()),
            Some("session1".to_string()),
            Some("req-key-123".to_string()),
        );
        let task = manager.get_task(&id).unwrap();
        assert_eq!(task.method, "tools/call");
        assert_eq!(task.params, json!({"arg": 123}));
        assert_eq!(task.metadata.name, Some("My Task".to_string()));
        assert_eq!(task.backend_name, Some("backend1".to_string()));
        assert_eq!(task.session_id, Some("session1".to_string()));
        assert_eq!(task.request_key, Some("req-key-123".to_string()));
    }

    // ===================
    // Status Transition Tests
    // ===================

    #[test]
    fn test_task_status_transitions() {
        let manager = TaskManager::new(60);
        let id = manager.create_task(
            "tools/call".to_string(),
            json!({}),
            TaskMetadata::default(),
            None,
            None,
            None,
        );
        assert_eq!(manager.get_task(&id).unwrap().status, TaskStatus::Pending);

        manager.set_running(&id);
        assert_eq!(manager.get_task(&id).unwrap().status, TaskStatus::Running);

        manager.set_result(&id, json!({"ok": true}));
        let task = manager.get_task(&id).unwrap();
        assert_eq!(task.status, TaskStatus::Completed);
        assert!(task.completed_at_ms.is_some());
    }

    #[test]
    fn test_set_error() {
        let manager = TaskManager::new(60);
        let id = manager.create_task(
            "test".to_string(),
            json!({}),
            TaskMetadata::default(),
            None,
            None,
            None,
        );

        manager.set_error(&id, json!({"code": -1, "message": "Error"}));

        let task = manager.get_task(&id).unwrap();
        assert_eq!(task.status, TaskStatus::Failed);
        assert_eq!(task.error, Some(json!({"code": -1, "message": "Error"})));
        assert!(task.completed_at_ms.is_some());
    }

    #[test]
    fn test_cancel_task() {
        let manager = TaskManager::new(60);
        let id = manager.create_task(
            "test".to_string(),
            json!({}),
            TaskMetadata::default(),
            None,
            None,
            None,
        );

        manager.cancel_task(&id);

        let task = manager.get_task(&id).unwrap();
        assert_eq!(task.status, TaskStatus::Cancelled);
        assert!(task.completed_at_ms.is_some());
    }

    #[test]
    fn test_update_nonexistent_task() {
        let manager = TaskManager::new(60);
        // Should not panic
        manager.set_running("nonexistent");
        manager.set_result("nonexistent", json!({}));
        manager.set_error("nonexistent", json!({}));
        manager.cancel_task("nonexistent");
    }

    // ===================
    // List and Filter Tests
    // ===================

    #[test]
    fn test_list_tasks_empty() {
        let manager = TaskManager::new(60);
        assert!(manager.list_tasks().is_empty());
    }

    #[test]
    fn test_list_tasks_multiple() {
        let manager = TaskManager::new(60);
        for i in 0..5 {
            manager.create_task(
                format!("method-{}", i),
                json!({}),
                TaskMetadata::default(),
                None,
                None,
                None,
            );
        }
        assert_eq!(manager.list_tasks().len(), 5);
    }

    #[test]
    fn test_task_list_filtering() {
        let manager = TaskManager::new(60);
        let completed_id = manager.create_task(
            "tools/call".to_string(),
            json!({}),
            TaskMetadata::default(),
            None,
            None,
            None,
        );
        let running_id = manager.create_task(
            "tools/list".to_string(),
            json!({}),
            TaskMetadata::default(),
            None,
            None,
            None,
        );
        manager.set_result(&completed_id, json!({ "done": true }));
        manager.set_running(&running_id);

        let completed = manager.list_tasks_filtered(Some(TaskStatus::Completed));
        assert_eq!(completed.len(), 1);
        assert_eq!(completed[0].id, completed_id);
    }

    #[test]
    fn test_list_tasks_filtered_none() {
        let manager = TaskManager::new(60);
        manager.create_task(
            "test".to_string(),
            json!({}),
            TaskMetadata::default(),
            None,
            None,
            None,
        );
        // None filter returns all
        let all = manager.list_tasks_filtered(None);
        assert_eq!(all.len(), 1);
    }

    #[test]
    fn test_list_tasks_filtered_by_all_statuses() {
        let manager = TaskManager::new(60);

        let pending_id = manager.create_task("p".to_string(), json!({}), TaskMetadata::default(), None, None, None);
        let running_id = manager.create_task("r".to_string(), json!({}), TaskMetadata::default(), None, None, None);
        let completed_id = manager.create_task("c".to_string(), json!({}), TaskMetadata::default(), None, None, None);
        let failed_id = manager.create_task("f".to_string(), json!({}), TaskMetadata::default(), None, None, None);
        let cancelled_id = manager.create_task("x".to_string(), json!({}), TaskMetadata::default(), None, None, None);

        manager.set_running(&running_id);
        manager.set_result(&completed_id, json!({}));
        manager.set_error(&failed_id, json!({}));
        manager.cancel_task(&cancelled_id);

        assert_eq!(manager.list_tasks_filtered(Some(TaskStatus::Pending)).len(), 1);
        assert_eq!(manager.list_tasks_filtered(Some(TaskStatus::Running)).len(), 1);
        assert_eq!(manager.list_tasks_filtered(Some(TaskStatus::Completed)).len(), 1);
        assert_eq!(manager.list_tasks_filtered(Some(TaskStatus::Failed)).len(), 1);
        assert_eq!(manager.list_tasks_filtered(Some(TaskStatus::Cancelled)).len(), 1);
    }

    // ===================
    // Session Management Tests
    // ===================

    #[test]
    fn test_remove_tasks_for_session() {
        let manager = TaskManager::new(60);
        let session_a = "session-a".to_string();
        let session_b = "session-b".to_string();

        let task_a = manager.create_task(
            "tools/call".to_string(),
            json!({}),
            TaskMetadata::default(),
            None,
            Some(session_a.clone()),
            None,
        );
        let _task_b = manager.create_task(
            "tools/call".to_string(),
            json!({}),
            TaskMetadata::default(),
            None,
            Some(session_b.clone()),
            None,
        );

        manager.remove_tasks_for_session(&session_a);

        assert!(manager.get_task(&task_a).is_none());
        assert_eq!(manager.list_tasks().len(), 1);
    }

    #[test]
    fn test_remove_tasks_nonexistent_session() {
        let manager = TaskManager::new(60);
        manager.create_task(
            "test".to_string(),
            json!({}),
            TaskMetadata::default(),
            None,
            Some("session1".to_string()),
            None,
        );

        // Should not panic or remove existing tasks
        manager.remove_tasks_for_session("nonexistent");
        assert_eq!(manager.list_tasks().len(), 1);
    }

    // ===================
    // Cleanup Tests
    // ===================

    #[test]
    fn test_task_cleanup_by_ttl() {
        let manager = TaskManager::new(0);
        let completed_id = manager.create_task(
            "tools/call".to_string(),
            json!({}),
            TaskMetadata::default(),
            None,
            None,
            None,
        );
        let pending_id = manager.create_task(
            "tools/list".to_string(),
            json!({}),
            TaskMetadata::default(),
            None,
            None,
            None,
        );
        manager.set_result(&completed_id, json!({ "done": true }));
        manager.cleanup_old_tasks();

        assert!(manager.get_task(&completed_id).is_none());
        assert!(manager.get_task(&pending_id).is_some());
    }

    #[test]
    fn test_set_completed_task_ttl() {
        let manager = TaskManager::new(60);
        manager.set_completed_task_ttl_secs(120);

        // Create and complete a task
        let id = manager.create_task(
            "test".to_string(),
            json!({}),
            TaskMetadata::default(),
            None,
            None,
            None,
        );
        manager.set_result(&id, json!({}));

        // With TTL of 120 seconds, task should not be cleaned up
        manager.cleanup_old_tasks();
        assert!(manager.get_task(&id).is_some());
    }

    // ===================
    // Concurrent Access Tests
    // ===================

    #[test]
    fn test_concurrent_task_creation() {
        use std::sync::Arc;
        use std::thread;

        let manager = Arc::new(TaskManager::new(60));
        let mut handles = vec![];

        for i in 0..10 {
            let mgr = manager.clone();
            handles.push(thread::spawn(move || {
                mgr.create_task(
                    format!("method-{}", i),
                    json!({}),
                    TaskMetadata::default(),
                    None,
                    None,
                    None,
                )
            }));
        }

        for h in handles {
            h.join().unwrap();
        }

        assert_eq!(manager.list_tasks().len(), 10);
    }

    // ===================
    // Task Serialization Tests
    // ===================

    #[test]
    fn test_task_serialize() {
        let manager = TaskManager::new(60);
        let id = manager.create_task(
            "test".to_string(),
            json!({"key": "value"}),
            TaskMetadata::default(),
            None,
            None,
            None,
        );
        let task = manager.get_task(&id).unwrap();

        let json_str = serde_json::to_string(&task).unwrap();
        assert!(json_str.contains("\"method\":\"test\""));
        assert!(json_str.contains("\"status\":\"pending\""));
    }
}
