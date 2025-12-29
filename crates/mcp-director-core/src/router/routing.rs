use super::*;

impl Router {
    pub async fn handle_request(
        &self,
        request: Value,
        profile: Option<Arc<ClientProfile>>,
        allowed_servers: Option<Arc<HashSet<String>>>,
    ) -> Result<Option<Value>> {
        self.handle_request_with_session(request, profile, allowed_servers, None)
            .await
    }

    pub async fn handle_request_with_session(
        &self,
        request: Value,
        profile: Option<Arc<ClientProfile>>,
        allowed_servers: Option<Arc<HashSet<String>>>,
        session_id: Option<String>,
    ) -> Result<Option<Value>> {
        let start = std::time::Instant::now();
        let method = request
            .get("method")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_string();
        let params = request.get("params").cloned().unwrap_or(json!({}));
        let request_id = request.get("id");

        if method == "unknown" {
            if let Some(id) = request_id {
                if self.client_request_tracker.resolve(id, request.clone()) {
                    return Ok(None);
                }
            }
        }

        let allowed_servers_ref = allowed_servers.as_deref();
        let result = self
            .do_handle_request(
                request,
                profile.clone(),
                allowed_servers_ref,
                session_id.as_deref(),
            )
            .await;

        let latency = start.elapsed().as_millis();

        if let Some(analytics) = &self.analytics {
            let should_log = profile
                .as_ref()
                .map(|p| p.config.log_requests)
                .unwrap_or(false);
            if !should_log {
                return result;
            }
            let analytics = analytics.clone();
            let profile_name = profile.as_ref().map(|p| p.name.clone());
            let session_id = session_id;
            let method = method;
            let params = params;

            match &result {
                Ok(response) => {
                    let response_clone = response.clone();
                    tokio::spawn(async move {
                        analytics
                            .log_request(RequestLog {
                                session_id: session_id.as_deref(),
                                profile_name: profile_name.as_deref(),
                                method: &method,
                                params: &params,
                                response: response_clone.as_ref(),
                                error: None,
                                latency_ms: latency,
                            })
                            .await;
                    });
                }
                Err(e) => {
                    let err_msg = e.to_string();
                    tokio::spawn(async move {
                        analytics
                            .log_request(RequestLog {
                                session_id: session_id.as_deref(),
                                profile_name: profile_name.as_deref(),
                                method: &method,
                                params: &params,
                                response: None,
                                error: Some(&err_msg),
                                latency_ms: latency,
                            })
                            .await;
                    });
                }
            }
        }

        result
    }

    async fn do_handle_request(
        &self,
        request: Value,
        profile: Option<Arc<ClientProfile>>,
        allowed_servers: Option<&HashSet<String>>,
        session_id: Option<&str>,
    ) -> Result<Option<Value>> {
        let method = request.get("method").and_then(|v| v.as_str());
        let id = request.get("id").cloned();

        if let Some(method) = method {
            let params = request.get("params").cloned().unwrap_or(json!({}));
            match method {
                "ping" => self.handle_ping(id),
                "initialize" => self.handle_initialize(id, params).await,
                "notifications/initialized" => Ok(None),
                "notifications/cancelled" => {
                    self.handle_cancel_notification(params, session_id).await
                }
                "logging/setLevel" => self.handle_logging_set_level(id, params).await,
                "tools/list" => {
                    self.handle_tools_list(id, params, profile, allowed_servers)
                        .await
                }
                "tools/call" => {
                    self.handle_tools_call(id, params, profile, allowed_servers, session_id)
                        .await
                }
                "completion/complete" => {
                    self.handle_completion_complete(id, params, profile, allowed_servers, session_id)
                        .await
                }
                "resources/list" => {
                    self.handle_resources_list(id, params, profile, allowed_servers)
                        .await
                }
                "resources/read" => {
                    self.handle_resources_read(id, params, profile, allowed_servers, session_id)
                        .await
                }
                "resources/subscribe" => {
                    self.handle_resources_subscribe(id, params, session_id)
                        .await
                }
                "resources/templates/list" => {
                    self.handle_resources_templates_list(id, params, profile, allowed_servers)
                        .await
                }
                "prompts/list" => {
                    self.handle_prompts_list(id, params, profile, allowed_servers)
                        .await
                }
                "prompts/get" => {
                    self.handle_prompts_get(id, params, profile, allowed_servers, session_id)
                        .await
                }
                "tasks/result" => self.handle_tasks_result(id, params).await,
                "tasks/list" => self.handle_tasks_list(id, params).await,
                "tasks/cancel" => self.handle_tasks_cancel(id, params, session_id).await,
                _ => {
                    if let Some(id) = id {
                        Ok(Some(json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "error": {
                                "code": -32601,
                                "message": format!("Method not found: {}", method)
                            }
                        })))
                    } else {
                        Ok(None)
                    }
                }
            }
        } else {
            // Probably a response or notification without a method
            Ok(None)
        }
    }

    async fn handle_initialize(&self, id: Option<Value>, params: Value) -> Result<Option<Value>> {
        let protocol_version = match params.get("protocolVersion").and_then(|value| value.as_str())
        {
            Some(version) => version,
            None => {
                return Ok(Some(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": {
                        "code": -32602,
                        "message": "Missing protocolVersion"
                    }
                })));
            }
        };
        if !is_supported_protocol_version(protocol_version) {
            let supported = SUPPORTED_PROTOCOL_VERSIONS.to_vec();
            return Ok(Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {
                    "code": -32602,
                    "message": format!("Unsupported protocol version {}", protocol_version),
                    "data": {
                        "supported": supported
                    }
                }
            })));
        }
        let negotiated_version = negotiate_protocol_version(protocol_version);
        let response = json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "protocolVersion": negotiated_version,
                "capabilities": {
                    "tools": {
                        "listChanged": true
                    },
                    "resources": {
                        "subscribe": true,
                        "listChanged": true
                    },
                    "prompts": {
                        "listChanged": true
                    },
                    "completion": {},
                    "sampling": {},
                    "roots": {},
                    "tasks": {
                        "requests": {
                            "tools": {
                                "call": {}
                            }
                        }
                    }
                },
                "serverInfo": {
                    "name": "mcp-director",
                    "version": "0.1.0"
                }
            }
        });
        Ok(Some(response))
    }

    fn handle_ping(&self, id: Option<Value>) -> Result<Option<Value>> {
        if let Some(id) = id {
            Ok(Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {}
            })))
        } else {
            Ok(None)
        }
    }

    fn is_server_allowed(allowed_servers: Option<&HashSet<String>>, server_name: &str) -> bool {
        allowed_servers.map_or(true, |allowed| allowed.contains(server_name))
    }

    async fn send_backend_request(
        &self,
        backend_name: &str,
        backend: Arc<dyn Backend>,
        method: &str,
        params: Value,
        request_id: Option<&Value>,
        session_id: Option<&str>,
    ) -> Result<Value> {
        self.notification_bus.publish(Notification::BackendRequest {
            backend_name: backend_name.to_string(),
        });
        Self::send_backend_request_with_trackers(BackendRequestContext {
            request_tracker: self.request_tracker.clone(),
            progress_tracker: self.progress_tracker.clone(),
            backend_name,
            backend,
            method,
            params,
            request_id,
            session_id,
        })
        .await
    }

    async fn send_backend_request_with_trackers(
        context: BackendRequestContext<'_>,
    ) -> Result<Value> {
        let BackendRequestContext {
            request_tracker,
            progress_tracker,
            backend_name,
            backend,
            method,
            params,
            request_id,
            session_id,
        } = context;
        let progress_token = extract_progress_token(&params);
        if let (Some(token), Some(session_id)) = (progress_token.as_ref(), session_id) {
            progress_tracker.register(token.clone(), session_id.to_string());
        }

        let request_key = request_id.and_then(|id| request_key(session_id, id));
        let request_id_str = request_id.and_then(request_id_key);
        let cancel_token = if let (Some(key), Some(request_id_str)) =
            (request_key.as_ref(), request_id_str)
        {
            Some(request_tracker.register(
                key.clone(),
                request_id_str,
                backend_name.to_string(),
                session_id.map(|value| value.to_string()),
            ))
        } else {
            None
        };

        let result = if let Some(token) = cancel_token {
            tokio::select! {
                res = backend.send_request(method, params) => res,
                _ = token.cancelled() => {
                    let cancel_id = request_id
                        .and_then(request_id_key)
                        .unwrap_or_default();
                    let _ = backend
                        .cancel_request(cancel_id.as_str(), Some("Cancelled by client"))
                        .await;
                    Err(DirectorError::Protocol("Request cancelled".into()))
                }
            }
        } else {
            backend.send_request(method, params).await
        };

        if let Some(key) = request_key.as_deref() {
            request_tracker.complete(key);
        }
        if let Some(token) = progress_token.as_deref() {
            progress_tracker.unregister(token);
        }

        result
    }

    async fn handle_tools_list(
        &self,
        id: Option<Value>,
        _params: Value,
        profile: Option<Arc<ClientProfile>>,
        allowed_servers: Option<&HashSet<String>>,
    ) -> Result<Option<Value>> {
        let disabled = self.disabled_tools();
        let tools = self.registry.list_tools();
        let tools = tools
            .into_iter()
            .filter(|tool| Self::is_server_allowed(allowed_servers, &tool.server_name))
            .filter(|tool| !disabled.contains(&tool.name))
            .collect::<Vec<_>>();
        let filtered_tools = if let Some(p) = profile {
            tools
                .into_iter()
                .filter(|t| p.is_allowed(&t.name))
                .collect()
        } else {
            tools
        };

        let response = json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "tools": filtered_tools
            }
        });
        Ok(Some(response))
    }

    async fn handle_tools_call(
        &self,
        id: Option<Value>,
        params: Value,
        profile: Option<Arc<ClientProfile>>,
        allowed_servers: Option<&HashSet<String>>,
        session_id: Option<&str>,
    ) -> Result<Option<Value>> {
        let name = params
            .get("name")
            .and_then(|v| v.as_str())
            .ok_or_else(|| DirectorError::Protocol("Missing tool name".into()))?;
        let disabled = self.disabled_tools();

        if disabled.contains(name) {
            if let Some(id) = id {
                return Ok(Some(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": {
                        "code": -32602,
                        "message": format!("Tool disabled: {}", name)
                    }
                })));
            }
            return Ok(None);
        }

        // Profile check
        if let Some(p) = profile {
            if !p.is_allowed(name) {
                if let Some(id) = id {
                    return Ok(Some(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {
                            "code": -32602,
                            "message": format!(
                                "Access denied or rate limit exceeded for tool: {}",
                                name
                            )
                        }
                    })));
                } else {
                    return Ok(None);
                }
            }
        }

        let task_metadata_value = params.get("task").cloned();
        let task_metadata = if let Some(task_value) = &task_metadata_value {
            serde_json::from_value::<TaskMetadata>(task_value.clone())
                .unwrap_or_else(|_| TaskMetadata::default())
        } else {
            TaskMetadata::default()
        };

        if let Some((server_name, original_name)) = self.registry.resolve_tool(name) {
            if !Self::is_server_allowed(allowed_servers, &server_name) {
                if let Some(id) = id {
                    return Ok(Some(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {
                            "code": -32602,
                            "message": format!("Tool not available in current project: {}", name)
                        }
                    })));
                }
                return Ok(None);
            }
            let backend = self.pool.get_backend(&server_name).ok_or_else(|| {
                DirectorError::NotFound(format!("Backend not found: {}", server_name))
            })?;

            let mut backend_params = params.clone();
            if let Some(obj) = backend_params.as_object_mut() {
                obj.insert("name".to_string(), json!(original_name));
                obj.remove("task");
            }

            if task_metadata_value.is_some() {
                let task_id = Uuid::new_v4().to_string();
                let request_key = request_key(session_id, &Value::String(task_id.clone()));
                let task_params = params;
                self.task_manager.create_task_with_id(
                    task_id.clone(),
                    TaskDetails {
                        method: "tools/call".to_string(),
                        params: task_params,
                        metadata: task_metadata,
                        backend_name: Some(server_name.clone()),
                        session_id: session_id.map(|value| value.to_string()),
                        request_key,
                    },
                );

                self.notification_bus.publish(Notification::BackendRequest {
                    backend_name: server_name.clone(),
                });

                let request_id_value = Value::String(task_id.clone());
                let request_tracker = self.request_tracker.clone();
                let progress_tracker = self.progress_tracker.clone();
                let backend_name = server_name.clone();
                let task_manager = self.task_manager.clone();
                let session_id_owned = session_id.map(|value| value.to_string());
                let task_id_for_spawn = task_id.clone();
                tokio::spawn(async move {
                    task_manager.set_running(&task_id_for_spawn);
                    let result = Router::send_backend_request_with_trackers(BackendRequestContext {
                        request_tracker,
                        progress_tracker,
                        backend_name: &backend_name,
                        backend,
                        method: "tools/call",
                        params: backend_params,
                        request_id: Some(&request_id_value),
                        session_id: session_id_owned.as_deref(),
                    })
                    .await;
                    match result {
                        Ok(value) => task_manager.set_result(&task_id_for_spawn, value),
                        Err(err) => task_manager.set_error(
                            &task_id_for_spawn,
                            json!({"code": -32603, "message": err.to_string()}),
                        ),
                    }
                });

                if let Some(id) = id {
                    return Ok(Some(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": { "taskId": task_id }
                    })));
                }
                return Ok(None);
            }

            let result = self
                .send_backend_request(
                    &server_name,
                    backend,
                    "tools/call",
                    backend_params,
                    id.as_ref(),
                    session_id,
                )
                .await?;

            let response = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": result
            });
            return Ok(Some(response));
        }

        if let Some(id) = id {
            Ok(Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {
                    "code": -32602,
                    "message": format!("Tool not found: {}", name)
                }
            })))
        } else {
            Ok(None)
        }
    }

    async fn handle_resources_list(
        &self,
        id: Option<Value>,
        _params: Value,
        _profile: Option<Arc<ClientProfile>>,
        allowed_servers: Option<&HashSet<String>>,
    ) -> Result<Option<Value>> {
        let resources = self.registry.list_resources();
        let resources = resources
            .into_iter()
            .filter(|resource| Self::is_server_allowed(allowed_servers, &resource.server_name))
            .collect::<Vec<_>>();
        let response = json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "resources": resources
            }
        });
        Ok(Some(response))
    }

    async fn handle_resources_read(
        &self,
        id: Option<Value>,
        params: Value,
        _profile: Option<Arc<ClientProfile>>,
        allowed_servers: Option<&HashSet<String>>,
        session_id: Option<&str>,
    ) -> Result<Option<Value>> {
        let uri = params
            .get("uri")
            .and_then(|v| v.as_str())
            .ok_or_else(|| DirectorError::Protocol("Missing resource uri".into()))?;

        if let Some((server_name, original_uri)) = self.registry.resolve_resource(uri) {
            if !Self::is_server_allowed(allowed_servers, &server_name) {
                if let Some(id) = id {
                    return Ok(Some(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {
                            "code": -32602,
                            "message": format!(
                                "Resource not available in current project: {}",
                                uri
                            )
                        }
                    })));
                }
                return Ok(None);
            }
            if let Some(backend) = self.pool.get_backend(&server_name) {
                let result = self
                    .send_backend_request(
                        &server_name,
                        backend,
                        "resources/read",
                        json!({ "uri": original_uri }),
                        id.as_ref(),
                        session_id,
                    )
                    .await?;

                let response = json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": result
                });
                return Ok(Some(response));
            } else {
                return Err(DirectorError::NotFound(format!(
                    "Backend not found: {}",
                    server_name
                )));
            }
        }

        if let Some(id) = id {
            Ok(Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {
                    "code": -32602,
                    "message": format!("Resource not found: {}", uri)
                }
            })))
        } else {
            Ok(None)
        }
    }

    async fn handle_resources_subscribe(
        &self,
        id: Option<Value>,
        params: Value,
        session_id: Option<&str>,
    ) -> Result<Option<Value>> {
        let uri = params
            .get("uri")
            .and_then(|v| v.as_str())
            .ok_or_else(|| DirectorError::Protocol("Missing resource uri".into()))?;
        let session_id = session_id.ok_or_else(|| {
            DirectorError::Protocol("resources/subscribe requires a session".into())
        })?;

        let mut subscriptions = self.resource_subscriptions.write();
        subscriptions
            .entry(session_id.to_string())
            .or_default()
            .insert(uri.to_string());

        Ok(Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {}
        })))
    }

    async fn handle_resources_templates_list(
        &self,
        id: Option<Value>,
        _params: Value,
        _profile: Option<Arc<ClientProfile>>,
        allowed_servers: Option<&HashSet<String>>,
    ) -> Result<Option<Value>> {
        let templates = self.registry.list_resource_templates();
        let templates = templates
            .into_iter()
            .filter(|template| Self::is_server_allowed(allowed_servers, &template.server_name))
            .collect::<Vec<_>>();

        Ok(Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": { "templates": templates }
        })))
    }

    async fn handle_prompts_list(
        &self,
        id: Option<Value>,
        _params: Value,
        _profile: Option<Arc<ClientProfile>>,
        allowed_servers: Option<&HashSet<String>>,
    ) -> Result<Option<Value>> {
        let prompts = self.registry.list_prompts();
        let prompts = prompts
            .into_iter()
            .filter(|prompt| Self::is_server_allowed(allowed_servers, &prompt.server_name))
            .collect::<Vec<_>>();
        let response = json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "prompts": prompts
            }
        });
        Ok(Some(response))
    }

    async fn handle_prompts_get(
        &self,
        id: Option<Value>,
        params: Value,
        _profile: Option<Arc<ClientProfile>>,
        allowed_servers: Option<&HashSet<String>>,
        session_id: Option<&str>,
    ) -> Result<Option<Value>> {
        let name = params
            .get("name")
            .and_then(|v| v.as_str())
            .ok_or_else(|| DirectorError::Protocol("Missing prompt name".into()))?;
        let arguments = params.get("arguments").cloned().unwrap_or(json!({}));

        if let Some((server_name, original_name)) = self.registry.resolve_prompt(name) {
            if !Self::is_server_allowed(allowed_servers, &server_name) {
                if let Some(id) = id {
                    return Ok(Some(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {
                            "code": -32602,
                            "message": format!(
                                "Prompt not available in current project: {}",
                                name
                            )
                        }
                    })));
                }
                return Ok(None);
            }
            if let Some(backend) = self.pool.get_backend(&server_name) {
                let result = self
                    .send_backend_request(
                        &server_name,
                        backend,
                        "prompts/get",
                        json!({
                            "name": original_name,
                            "arguments": arguments
                        }),
                        id.as_ref(),
                        session_id,
                    )
                    .await?;

                let response = json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": result
                });
                return Ok(Some(response));
            } else {
                return Err(DirectorError::NotFound(format!(
                    "Backend not found: {}",
                    server_name
                )));
            }
        }

        if let Some(id) = id {
            Ok(Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {
                    "code": -32602,
                    "message": format!("Prompt not found: {}", name)
                }
            })))
        } else {
            Ok(None)
        }
    }

    async fn handle_completion_complete(
        &self,
        id: Option<Value>,
        params: Value,
        profile: Option<Arc<ClientProfile>>,
        allowed_servers: Option<&HashSet<String>>,
        session_id: Option<&str>,
    ) -> Result<Option<Value>> {
        let ref_obj = params
            .get("ref")
            .and_then(|value| value.as_object())
            .ok_or_else(|| DirectorError::Protocol("Missing ref".into()))?;

        if let Some(tool_name) = ref_obj.get("name").and_then(|v| v.as_str()) {
            if let Some(p) = profile {
                if !p.is_allowed(tool_name) {
                    return Ok(Some(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {
                            "code": -32602,
                            "message": format!("Access denied for tool: {}", tool_name)
                        }
                    })));
                }
            }
            let (server_name, original_name) = self
                .registry
                .resolve_tool(tool_name)
                .ok_or_else(|| DirectorError::NotFound("Tool not found".into()))?;

            if !Self::is_server_allowed(allowed_servers, &server_name) {
                return Ok(Some(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": {
                        "code": -32602,
                        "message": format!(
                            "Tool not available in current project: {}",
                            tool_name
                        )
                    }
                })));
            }

            let backend = self.pool.get_backend(&server_name).ok_or_else(|| {
                DirectorError::NotFound(format!("Backend not found: {}", server_name))
            })?;

            let mut params_clone = params.clone();
            if let Some(ref_mut) = params_clone.get_mut("ref").and_then(|v| v.as_object_mut()) {
                ref_mut.insert("name".to_string(), json!(original_name));
            }

            let result = self
                .send_backend_request(
                    &server_name,
                    backend,
                    "completion/complete",
                    params_clone,
                    id.as_ref(),
                    session_id,
                )
                .await?;

            return Ok(Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": result
            })));
        }

        if let Some(template_uri) = ref_obj.get("uriTemplate").and_then(|v| v.as_str()) {
            let (server_name, original_template) = self
                .registry
                .resolve_resource_template(template_uri)
                .ok_or_else(|| DirectorError::NotFound("Template not found".into()))?;

            if !Self::is_server_allowed(allowed_servers, &server_name) {
                return Ok(Some(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": {
                        "code": -32602,
                        "message": format!(
                            "Template not available in current project: {}",
                            template_uri
                        )
                    }
                })));
            }

            let backend = self.pool.get_backend(&server_name).ok_or_else(|| {
                DirectorError::NotFound(format!("Backend not found: {}", server_name))
            })?;

            let mut params_clone = params.clone();
            if let Some(ref_mut) = params_clone.get_mut("ref").and_then(|v| v.as_object_mut()) {
                ref_mut.insert("uriTemplate".to_string(), json!(original_template));
            }

            let result = self
                .send_backend_request(
                    &server_name,
                    backend,
                    "completion/complete",
                    params_clone,
                    id.as_ref(),
                    session_id,
                )
                .await?;

            return Ok(Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": result
            })));
        }

        Ok(Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": -32602,
                "message": "Unsupported ref type for completion"
            }
        })))
    }

    async fn handle_logging_set_level(
        &self,
        id: Option<Value>,
        params: Value,
    ) -> Result<Option<Value>> {
        let level = params
            .get("level")
            .and_then(|value| value.as_str())
            .ok_or_else(|| DirectorError::Protocol("Missing level".into()))?;

        mcp_director_shared::logging::set_log_level(level)
            .map_err(DirectorError::Protocol)?;

        for backend in self.pool.list_backends() {
            let _ = backend
                .send_notification("logging/setLevel", json!({ "level": level }))
                .await;
        }

        Ok(Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {}
        })))
    }

    async fn handle_cancel_notification(
        &self,
        params: Value,
        session_id: Option<&str>,
    ) -> Result<Option<Value>> {
        let request_id_value = params.get("requestId").ok_or_else(|| {
            DirectorError::Protocol("Missing requestId in cancellation".into())
        })?;
        let request_key = request_key(session_id, request_id_value)
            .ok_or_else(|| DirectorError::Protocol("Invalid requestId".into()))?;
        let reason = params.get("reason").and_then(|value| value.as_str());

        if let Some(active) = self.request_tracker.cancel(&request_key) {
            if let Some(backend) = self.pool.get_backend(&active.backend_name) {
                let _ = backend
                    .cancel_request(active.request_id.as_str(), reason)
                    .await;
            }
        }

        Ok(None)
    }
}

pub(crate) struct RouterBackendHandler {
    notification_bus: Arc<NotificationBus>,
    progress_tracker: Arc<ProgressTracker>,
    client_request_tracker: Arc<ClientRequestTracker>,
    active_sessions: Arc<RwLock<HashSet<String>>>,
    request_timeout: Duration,
}

impl RouterBackendHandler {
    pub(crate) fn new(router: &Router) -> Self {
        Self {
            notification_bus: router.notification_bus.clone(),
            progress_tracker: router.progress_tracker.clone(),
            client_request_tracker: router.client_request_tracker.clone(),
            active_sessions: router.active_sessions.clone(),
            request_timeout: Duration::from_secs(120),
        }
    }

    fn select_session(&self) -> Option<String> {
        let sessions = self.active_sessions.read();
        sessions.iter().next().cloned()
    }

    async fn forward_request(&self, method: &str, params: Value) -> Result<Value> {
        let session_id = self
            .select_session()
            .ok_or_else(|| DirectorError::Protocol("No active client session".into()))?;

        let client_id = Uuid::new_v4().to_string();
        let id_value = Value::String(client_id.clone());
        let request = json!({
            "jsonrpc": "2.0",
            "id": client_id,
            "method": method,
            "params": params
        });

        let rx = self
            .client_request_tracker
            .register(&id_value)
            .ok_or_else(|| DirectorError::Protocol("Invalid request id".into()))?;

        self.notification_bus
            .publish(Notification::JsonRpc {
                session_id: Some(session_id),
                message: request,
            });

        let response = timeout(self.request_timeout, rx)
            .await
            .map_err(|_| DirectorError::Protocol("Client request timed out".into()))?
            .map_err(|_| DirectorError::Protocol("Client response channel closed".into()))?;

        if let Some(result) = response.get("result") {
            return Ok(result.clone());
        }
        if let Some(error) = response.get("error") {
            return Err(DirectorError::Protocol(format!(
                "Client returned error: {}",
                error
            )));
        }

        Err(DirectorError::Protocol("Invalid client response".into()))
    }
}

#[async_trait::async_trait]
impl BackendEventHandler for RouterBackendHandler {
    async fn handle_notification(&self, _backend: &str, method: &str, params: Value) {
        match method {
            "notifications/progress" => {
                if let Some(token) = params.get("progressToken").and_then(|v| v.as_str()) {
                    if let Some(session_id) = self.progress_tracker.session_for(token) {
                        let progress = params.get("progress").and_then(|v| v.as_f64());
                        let total = params.get("total").and_then(|v| v.as_f64());
                        self.notification_bus.publish(Notification::Progress {
                            session_id,
                            progress_token: token.to_string(),
                            progress,
                            total,
                        });
                    }
                }
            }
            "notifications/message" => {
                let level = params
                    .get("level")
                    .and_then(|v| v.as_str())
                    .unwrap_or("info")
                    .to_string();
                let logger = params
                    .get("logger")
                    .and_then(|v| v.as_str())
                    .map(|value| value.to_string());
                let data = params.get("data").cloned().unwrap_or(json!(null));
                self.notification_bus.publish(Notification::LoggingMessage {
                    level,
                    logger,
                    data,
                });
            }
            _ => {}
        }
    }

    async fn handle_request(
        &self,
        _backend: &str,
        _id: Value,
        method: &str,
        params: Value,
    ) -> Result<Value> {
        match method {
            "elicitation/create" | "sampling/createMessage" | "roots/list" => {
                self.forward_request(method, params).await
            }
            _ => Err(DirectorError::Protocol(format!(
                "Unsupported backend request: {}",
                method
            ))),
        }
    }
}
