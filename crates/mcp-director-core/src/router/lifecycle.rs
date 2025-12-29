use super::*;

impl Router {
    pub async fn reload_config(&self, config: mcp_director_config::schema::Config) -> Result<()> {
        info!("Reloading configuration...");
        if !is_supported_protocol_version(&config.settings.protocol_version) {
            return Err(DirectorError::Config(format!(
                "Unsupported protocol version {}",
                config.settings.protocol_version
            )));
        }
        let previous_config = { self.last_config.read().clone() };
        {
            let mut last = self.last_config.write();
            *last = Some(config.clone());
        }
        self.task_manager
            .set_completed_task_ttl_secs(config.settings.tasks.completed_task_ttl_secs);

        // 1. Update ProjectManager and ProfileManager
        if let Some(pm) = &self.project_manager {
            pm.update_configs(config.projects.clone());
        }
        if let Some(profile_m) = &self.profile_manager {
            profile_m.update_configs(config.profiles.clone());
        }

        // 2. Identify active servers (all servers are available; filtering is per-connection)
        let active_servers = config.servers.keys().cloned().collect::<Vec<String>>();

        // 3. Reconcile backends
        let current_backends = self.pool.list_backends();
        let current_names: HashSet<String> = current_backends
            .iter()
            .map(|b| b.name().to_string())
            .collect();
        let new_names: HashSet<String> = active_servers.iter().cloned().collect();

        // Backends to remove
        for name in &current_names {
            if !new_names.contains(name) {
                info!("Removing backend: {}", name);
                self.remove_backend(name).await?;
            }
        }

        // Backends to add or update
        for name in &new_names {
            let server_config = config.servers.get(name).ok_or_else(|| {
                DirectorError::Config(format!("Server {} not found in config", name))
            })?;

            let exists = current_names.contains(name);
            let config_changed = previous_config
                .as_ref()
                .and_then(|prev| prev.servers.get(name))
                .map(|prev_config| prev_config != server_config)
                .unwrap_or(false);

            if exists && config_changed {
                info!("Restarting backend: {} (config changed)", name);
                self.remove_backend(name).await?;
                match mcp_director_backends::factory::create_backend(name, server_config).await {
                    Ok(backend) => {
                        self.add_backend_and_initialize(backend).await?;
                    }
                    Err(e) => {
                        error!("Failed to create backend {}: {}", name, e);
                    }
                }
            } else if !exists {
                info!("Adding backend: {}", name);
                match mcp_director_backends::factory::create_backend(name, server_config).await {
                    Ok(backend) => {
                        self.add_backend_and_initialize(backend).await?;
                    }
                    Err(e) => {
                        error!("Failed to create backend {}: {}", name, e);
                    }
                }
            } else {
                debug!("Backend {} already exists, skipping for now", name);
            }
        }

        self.event_bus.emit(DirectorEvent::ConfigReloaded);

        Ok(())
    }

    pub async fn reload_from_file(&self) -> Result<()> {
        let path = {
            let cp = self.config_path.read();
            cp.clone()
        };

        if let Some(path) = path {
            let config = mcp_director_config::loader::load_config(&path)
                .map_err(|e| DirectorError::Config(e.to_string()))?;
            self.reload_config(config).await
        } else {
            Err(DirectorError::Config("Config path not set".to_string()))
        }
    }

    pub fn with_config_path(self, path: std::path::PathBuf) -> Self {
        {
            let mut cp = self.config_path.write();
            *cp = Some(path);
        }
        self
    }

    pub fn with_analytics(mut self, analytics: Arc<Analytics>) -> Self {
        self.analytics = Some(analytics);
        self
    }

    pub fn with_profiles(mut self, profile_manager: Arc<ProfileManager>) -> Self {
        self.profile_manager = Some(profile_manager);
        self
    }

    pub fn with_projects(mut self, project_manager: Arc<ProjectManager>) -> Self {
        self.project_manager = Some(project_manager);
        self
    }

    pub async fn update_config_file(
        &self,
        config: mcp_director_config::schema::Config,
    ) -> Result<()> {
        let path = { self.config_path.read().clone() };

        if let Some(path) = path {
            mcp_director_config::loader::save_config(&path, &config)
                .map_err(|e| DirectorError::Config(e.to_string()))?;
            self.reload_config(config).await?;
            Ok(())
        } else {
            Err(DirectorError::Config("Config path not set".to_string()))
        }
    }

    pub async fn add_project(
        &self,
        name: String,
        project_config: mcp_director_config::schema::ProjectConfig,
    ) -> Result<()> {
        let mut config = self
            .get_config()
            .ok_or_else(|| DirectorError::Config("Config not loaded".to_string()))?;
        config.projects.insert(name, project_config);
        self.update_config_file(config).await
    }

    pub async fn remove_project(&self, name: &str) -> Result<()> {
        let mut config = self
            .get_config()
            .ok_or_else(|| DirectorError::Config("Config not loaded".to_string()))?;
        if config.projects.remove(name).is_some() {
            if config.settings.default_project.as_deref() == Some(name) {
                config.settings.default_project = None;
            }
            self.update_config_file(config).await
        } else {
            Err(DirectorError::Config(format!("Project {} not found", name)))
        }
    }

    pub async fn add_profile(
        &self,
        name: String,
        profile_config: mcp_director_config::schema::ProfileConfig,
    ) -> Result<()> {
        let mut config = self
            .get_config()
            .ok_or_else(|| DirectorError::Config("Config not loaded".to_string()))?;
        config.profiles.insert(name, profile_config);
        self.update_config_file(config).await
    }

    pub async fn remove_profile(&self, name: &str) -> Result<()> {
        let mut config = self
            .get_config()
            .ok_or_else(|| DirectorError::Config("Config not loaded".to_string()))?;
        if config.profiles.remove(name).is_some() {
            self.update_config_file(config).await
        } else {
            Err(DirectorError::Config(format!("Profile {} not found", name)))
        }
    }

    pub fn add_backend(&self, backend: Arc<dyn mcp_director_backends::traits::Backend>) {
        self.pool.add_backend(backend);
    }

    pub async fn add_backend_and_initialize(
        &self,
        backend: Arc<dyn mcp_director_backends::traits::Backend>,
    ) -> Result<()> {
        let name = backend.name().to_string();
        let init_result = match backend.initialize().await {
            Ok(result) => result,
            Err(e) => {
                error!("Failed to initialize backend {}: {}", name, e);
                // We still add it to the pool, so health manager can try to recover it later
                self.pool.add_backend(backend.clone());
                return Ok(());
            }
        };

        self.pool.add_backend(backend.clone());
        backend.set_event_handler(Some(Arc::new(RouterBackendHandler::new(self))));

        let capabilities = init_result
            .get("capabilities")
            .and_then(|caps| caps.as_object());
        let supports_tools = capabilities
            .and_then(|caps| caps.get("tools"))
            .map(|cap| !cap.is_null())
            .unwrap_or(false);
        let supports_resources = capabilities
            .and_then(|caps| caps.get("resources"))
            .map(|cap| !cap.is_null())
            .unwrap_or(false);
        let supports_prompts = capabilities
            .and_then(|caps| caps.get("prompts"))
            .map(|cap| !cap.is_null())
            .unwrap_or(false);

        // Tool discovery
        let registry = self.registry.clone();
        let name_clone = name.clone();
        tokio::spawn(async move {
            // Tools
            if supports_tools {
                if let Ok(tools_val) = backend.send_request("tools/list", json!({})).await {
                    if let Some(tools_list) = tools_val.get("tools").and_then(|v| v.as_array()) {
                        let tools: Vec<AggregatedTool> = tools_list
                            .iter()
                            .map(|t| {
                                let title = t
                                    .get("annotations")
                                    .and_then(|a| a.get("title"))
                                    .or_else(|| t.get("title"))
                                    .and_then(|v| v.as_str())
                                    .map(|s| s.to_string());
                                let icons = t
                                    .get("icons")
                                    .and_then(|icons| {
                                        serde_json::from_value::<Vec<Icon>>(icons.clone()).ok()
                                    })
                                    .and_then(|icons| {
                                        if IconValidator::validate_all(&icons).is_ok() {
                                            Some(icons)
                                        } else {
                                            None
                                        }
                                    });
                                AggregatedTool {
                                    server_name: name_clone.clone(),
                                    original_name: t
                                        .get("name")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or_default()
                                        .to_string(),
                                    name: "".to_string(),
                                    title,
                                    description: t
                                        .get("description")
                                        .and_then(|v| v.as_str())
                                        .map(|s| s.to_string()),
                                    input_schema: t
                                        .get("inputSchema")
                                        .cloned()
                                        .unwrap_or(json!({})),
                                    icons,
                                }
                            })
                            .collect();
                        registry.register_tools(&name_clone, tools);
                    }
                }
            }

            // Resources
            if supports_resources {
                if let Ok(res_val) = backend.send_request("resources/list", json!({})).await {
                    if let Some(res_list) = res_val.get("resources").and_then(|v| v.as_array()) {
                        let resources: Vec<AggregatedResource> = res_list
                            .iter()
                            .map(|r| {
                                let title = r
                                    .get("annotations")
                                    .and_then(|a| a.get("title"))
                                    .or_else(|| r.get("title"))
                                    .and_then(|v| v.as_str())
                                    .map(|s| s.to_string());
                                let icons = r
                                    .get("icons")
                                    .and_then(|icons| {
                                        serde_json::from_value::<Vec<Icon>>(icons.clone()).ok()
                                    })
                                    .and_then(|icons| {
                                        if IconValidator::validate_all(&icons).is_ok() {
                                            Some(icons)
                                        } else {
                                            None
                                        }
                                    });
                                AggregatedResource {
                                    server_name: name_clone.clone(),
                                    original_uri: r
                                        .get("uri")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or_default()
                                        .to_string(),
                                    uri: "".to_string(),
                                    name: r
                                        .get("name")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or_default()
                                        .to_string(),
                                    title,
                                    description: r
                                        .get("description")
                                        .and_then(|v| v.as_str())
                                        .map(|s| s.to_string()),
                                    mime_type: r
                                        .get("mimeType")
                                        .and_then(|v| v.as_str())
                                        .map(|s| s.to_string()),
                                    icons,
                                }
                            })
                            .collect();
                        registry.register_resources(&name_clone, resources);
                    }
                }

                if let Ok(templates_val) =
                    backend.send_request("resources/templates/list", json!({})).await
                {
                    if let Some(templates_list) =
                        templates_val.get("templates").and_then(|v| v.as_array())
                    {
                        let templates: Vec<ResourceTemplate> = templates_list
                            .iter()
                            .map(|t| {
                                let title = t
                                    .get("annotations")
                                    .and_then(|a| a.get("title"))
                                    .or_else(|| t.get("title"))
                                    .and_then(|v| v.as_str())
                                    .map(|s| s.to_string());
                                let icons = t
                                    .get("icons")
                                    .and_then(|icons| {
                                        serde_json::from_value::<Vec<Icon>>(icons.clone()).ok()
                                    })
                                    .and_then(|icons| {
                                        if IconValidator::validate_all(&icons).is_ok() {
                                            Some(icons)
                                        } else {
                                            None
                                        }
                                    });
                                ResourceTemplate {
                                    server_name: name_clone.clone(),
                                    original_uri_template: t
                                        .get("uriTemplate")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or_default()
                                        .to_string(),
                                    uri_template: "".to_string(),
                                    name: t
                                        .get("name")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or_default()
                                        .to_string(),
                                    title,
                                    description: t
                                        .get("description")
                                        .and_then(|v| v.as_str())
                                        .map(|s| s.to_string()),
                                    mime_type: t
                                        .get("mimeType")
                                        .and_then(|v| v.as_str())
                                        .map(|s| s.to_string()),
                                    icons,
                                }
                            })
                            .collect();
                        registry.register_resource_templates(&name_clone, templates);
                    }
                }
            }

            // Prompts
            if supports_prompts {
                if let Ok(prompts_val) = backend.send_request("prompts/list", json!({})).await {
                    if let Some(prompts_list) =
                        prompts_val.get("prompts").and_then(|v| v.as_array())
                    {
                        let prompts: Vec<AggregatedPrompt> = prompts_list
                            .iter()
                            .map(|p| {
                                let title = p
                                    .get("annotations")
                                    .and_then(|a| a.get("title"))
                                    .or_else(|| p.get("title"))
                                    .and_then(|v| v.as_str())
                                    .map(|s| s.to_string());
                                let icons = p
                                    .get("icons")
                                    .and_then(|icons| {
                                        serde_json::from_value::<Vec<Icon>>(icons.clone()).ok()
                                    })
                                    .and_then(|icons| {
                                        if IconValidator::validate_all(&icons).is_ok() {
                                            Some(icons)
                                        } else {
                                            None
                                        }
                                    });
                                AggregatedPrompt {
                                    server_name: name_clone.clone(),
                                    original_name: p
                                        .get("name")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or_default()
                                        .to_string(),
                                    name: "".to_string(),
                                    title,
                                    description: p
                                        .get("description")
                                        .and_then(|v| v.as_str())
                                        .map(|s| s.to_string()),
                                    arguments: p.get("arguments").cloned(),
                                    icons,
                                }
                            })
                            .collect();
                        registry.register_prompts(&name_clone, prompts);
                    }
                }
            }
        });

        Ok(())
    }

    pub async fn remove_backend(&self, name: &str) -> Result<()> {
        if let Some(backend) = self.pool.remove_backend(name) {
            self.registry.unregister_server(name);
            backend.shutdown().await?;
            Ok(())
        } else {
            Err(DirectorError::NotFound(format!(
                "Backend {} not found",
                name
            )))
        }
    }

    pub async fn get_backend_status(&self, name: &str) -> Result<Value> {
        if let Some(backend) = self.pool.get_backend(name) {
            let healthy = backend.is_healthy().await;
            Ok(json!({
                "name": name,
                "status": if healthy { "healthy" } else { "unhealthy" }
            }))
        } else {
            Err(DirectorError::NotFound(format!(
                "Backend {} not found",
                name
            )))
        }
    }
}
