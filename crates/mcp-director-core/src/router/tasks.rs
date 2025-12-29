use super::*;

impl Router {
    pub async fn handle_tasks_result(&self, id: Option<Value>, params: Value) -> Result<Option<Value>> {
        let task_id = params
            .get("taskId")
            .and_then(|value| value.as_str())
            .ok_or_else(|| DirectorError::Protocol("Missing taskId".into()))?;

        let task = self
            .task_manager
            .get_task(task_id)
            .ok_or_else(|| DirectorError::NotFound(format!("Task {} not found", task_id)))?;

        let result = match task.status {
            TaskStatus::Pending | TaskStatus::Running => json!({
                "status": task.status,
                "message": "Task is still running"
            }),
            TaskStatus::Completed => json!({
                "status": "completed",
                "result": task.result
            }),
            TaskStatus::Failed => json!({
                "status": "failed",
                "error": task.error
            }),
            TaskStatus::Cancelled => json!({
                "status": "cancelled"
            }),
        };

        Ok(Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": result
        })))
    }

    pub async fn handle_tasks_list(&self, id: Option<Value>, params: Value) -> Result<Option<Value>> {
        self.task_manager.cleanup_old_tasks();
        let status_filter = params.get("status").and_then(|v| v.as_str());
        let page = params
            .get("page")
            .and_then(|v| v.as_u64())
            .unwrap_or(1) as usize;
        let page_size = params
            .get("pageSize")
            .and_then(|v| v.as_u64())
            .unwrap_or(50) as usize;

        let mut tasks = self.task_manager.list_tasks();
        if let Some(status) = status_filter {
            let status = status.to_lowercase();
            tasks.retain(|task| format!("{:?}", task.status).to_lowercase() == status);
        }

        let total = tasks.len();
        let start = page.saturating_sub(1) * page_size;
        let end = std::cmp::min(start + page_size, total);
        let paged = if start < total {
            tasks[start..end].to_vec()
        } else {
            Vec::new()
        };

        Ok(Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "tasks": paged,
                "total": total,
                "page": page,
                "pageSize": page_size
            }
        })))
    }

    pub async fn handle_tasks_cancel(
        &self,
        id: Option<Value>,
        params: Value,
        session_id: Option<&str>,
    ) -> Result<Option<Value>> {
        let task_id = params
            .get("taskId")
            .and_then(|value| value.as_str())
            .ok_or_else(|| DirectorError::Protocol("Missing taskId".into()))?;

        let task = self
            .task_manager
            .get_task(task_id)
            .ok_or_else(|| DirectorError::NotFound(format!("Task {} not found", task_id)))?;

        match task.status {
            TaskStatus::Completed | TaskStatus::Failed | TaskStatus::Cancelled => {
                return Ok(Some(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": {
                        "code": -32602,
                        "message": "Task is already completed"
                    }
                })));
            }
            TaskStatus::Pending | TaskStatus::Running => {}
        }

        self.task_manager.cancel_task(task_id);
        if let Some(request_key) = task.request_key.as_deref() {
            if let Some(active) = self.request_tracker.cancel(request_key) {
                if let Some(backend) = self.pool.get_backend(&active.backend_name) {
                    let _ = backend
                        .cancel_request(active.request_id.as_str(), Some("Task cancelled"))
                        .await;
                }
            }
        } else if let Some(session_id) = session_id {
            if let Some(key) = request_key(Some(session_id), &Value::String(task_id.to_string()))
            {
                let _ = self.request_tracker.cancel(&key);
            }
        }

        Ok(Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {}
        })))
    }
}
