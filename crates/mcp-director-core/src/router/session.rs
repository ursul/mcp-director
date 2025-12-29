use super::*;

impl Router {
    pub fn register_session(&self, session_id: String) {
        let mut sessions = self.active_sessions.write();
        sessions.insert(session_id);
    }

    pub fn unregister_session(&self, session_id: &str) {
        let mut sessions = self.active_sessions.write();
        sessions.remove(session_id);
        let mut subscriptions = self.resource_subscriptions.write();
        subscriptions.remove(session_id);
        self.task_manager.remove_tasks_for_session(session_id);
    }

    pub fn subscribers_for_resource(&self, uri: &str) -> Vec<String> {
        let subscriptions = self.resource_subscriptions.read();
        subscriptions
            .iter()
            .filter(|(_, uris)| uris.contains(uri))
            .map(|(session_id, _)| session_id.clone())
            .collect()
    }
}
