//! Runs the MCP Director server and optional transports.

use axum::{
    http::{header, StatusCode, Uri},
    response::IntoResponse,
    Router as AxumRouter,
};
use clap::Args;
use crate::commands::banner;
use mcp_director_backends::health::HealthManager;
use mcp_director_backends::pool::BackendPool;
use mcp_director_config::loader::load_config;
use mcp_director_config::schema::Config;
use mcp_director_config::sqlite::Database;
use mcp_director_config::watcher::ConfigWatcher;
use mcp_director_core::analytics::Analytics;
use mcp_director_core::profiles::ClientProfile;
use mcp_director_core::profiles::ProfileManager;
use mcp_director_core::projects::ProjectManager;
use mcp_director_core::registry::Registry;
use mcp_director_core::router::Router;
use mcp_director_shared::logging::init_logging;
use mcp_director_transport::http::HttpTransport;
use mcp_director_transport::client_registry::record_stdio_client;
use mcp_director_transport::stdio::StdioTransport;
use rust_embed::RustEmbed;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tracing::{error, info, warn};

const HEALTH_CHECK_INTERVAL_SECS: u64 = 30;

#[derive(RustEmbed)]
#[folder = "../mcp-director-web/build"]
struct Assets;

async fn static_handler(uri: Uri) -> impl IntoResponse {
    let mut path = uri.path().trim_start_matches('/').to_string();
    if path.is_empty() {
        path = "index.html".to_string();
    }
    match Assets::get(&path) {
        Some(content) => {
            let mime = mime_guess::from_path(&path).first_or_octet_stream();
            ([(header::CONTENT_TYPE, mime.as_ref())], content.data).into_response()
        }
        None => {
            if path.contains('.') {
                return StatusCode::NOT_FOUND.into_response();
            }
            // Fallback to index.html for SPA routing
            match Assets::get("index.html") {
                Some(content) => {
                    ([(header::CONTENT_TYPE, "text/html")], content.data).into_response()
                }
                None => StatusCode::NOT_FOUND.into_response(),
            }
        }
    }
}

/// CLI arguments for the serve command.
#[derive(Args)]
pub struct ServeArgs {
    #[arg(skip)]
    pub config: PathBuf,

    #[arg(short, long)]
    pub log_level: Option<String>,

    #[arg(short, long)]
    pub quiet: bool,

    #[arg(short, long)]
    pub project: Option<String>,

    #[arg(long)]
    pub profile: Option<String>,

    #[arg(long)]
    pub lang: Option<String>,

    #[arg(long)]
    pub no_web: bool,

    #[arg(long)]
    pub no_stdio: bool,
}

struct StdioContext {
    project: Option<String>,
    profile: Option<Arc<ClientProfile>>,
    allowed_servers: Option<Arc<HashSet<String>>>,
}

fn validate_stdio_context(
    config: &Config,
    project_manager: &ProjectManager,
    profile_manager: &ProfileManager,
    project: Option<String>,
    profile: Option<String>,
) -> anyhow::Result<StdioContext> {
    let stdio_project = project.or_else(|| config.settings.default_project.clone());
    let stdio_profile = if let Some(profile_name) = profile.as_deref() {
        Some(
            profile_manager
                .get_profile(profile_name)
                .ok_or_else(|| anyhow::anyhow!("Profile {} not found", profile_name))?,
        )
    } else {
        profile_manager.get_profile("default")
    };
    if config.settings.auth.enabled && stdio_profile.is_none() {
        return Err(anyhow::anyhow!("Profile is required when auth is enabled"));
    }
    if let Some(profile) = &stdio_profile {
        if stdio_project.is_none() && !profile.config.allow_all_servers {
            return Err(anyhow::anyhow!("Profile requires a project selection"));
        }
        if let Some(project_name) = stdio_project.as_deref() {
            if !profile.config.allow_all_servers
                && !profile
                    .config
                    .allowed_projects
                    .iter()
                    .any(|project| project == project_name)
            {
                return Err(anyhow::anyhow!(
                    "Profile does not allow project {}",
                    project_name
                ));
            }
        }
    }
    let stdio_allowed_servers = if let Some(project_name) = stdio_project.as_deref() {
        let project = project_manager
            .get_project_config(project_name)
            .ok_or_else(|| anyhow::anyhow!("Project {} not found", project_name))?;
        // Shared across async handlers, avoid cloning the server set per request.
        Some(Arc::new(project.servers.into_iter().collect::<HashSet<_>>()))
    } else {
        None
    };

    Ok(StdioContext {
        project: stdio_project,
        profile: stdio_profile,
        allowed_servers: stdio_allowed_servers,
    })
}

async fn setup_router(
    config_path: &Path,
    config: &Config,
    registry: Arc<Registry>,
    pool: Arc<BackendPool>,
    profile_manager: Arc<ProfileManager>,
    project_manager: Arc<ProjectManager>,
    analytics: Arc<Analytics>,
) -> anyhow::Result<Arc<Router>> {
    let router = Router::new(registry, pool)
        .with_config_path(config_path.to_path_buf())
        .with_profiles(profile_manager)
        .with_projects(project_manager)
        .with_analytics(analytics);
    router.reload_config(config.clone()).await?;
    Ok(Arc::new(router))
}

fn spawn_health_check(pool: Arc<BackendPool>, router: Arc<Router>) {
    let health_manager = Arc::new(HealthManager::new(pool).with_event_bus(router.events()));
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(
            HEALTH_CHECK_INTERVAL_SECS,
        ));
        loop {
            interval.tick().await;
            health_manager.check_and_recover().await;
        }
    });
}

fn spawn_http_transport(
    router: Arc<Router>,
    config: &Config,
    web_enabled: bool,
) -> anyhow::Result<()> {
    if !config.settings.http.enabled {
        return Ok(());
    }
    if config.settings.http.localhost_only && config.settings.http.host != "127.0.0.1" {
        return Err(anyhow::anyhow!(
            "localhost_only requires http.host = 127.0.0.1"
        ));
    }
    if config.settings.http.host == "0.0.0.0" {
        warn!("HTTP host is 0.0.0.0; consider setting localhost_only or 127.0.0.1");
    }
    let http_router = router.clone();
    let addr = format!("{}:{}", config.settings.http.host, config.settings.http.port);

    let fallback_router = build_fallback_router(web_enabled);

    tokio::spawn(async move {
        let transport = HttpTransport::new(&addr);
        if let Err(e) = transport.run(http_router, fallback_router).await {
            error!("HTTP transport error: {}", e);
        }
    });
    Ok(())
}

fn build_fallback_router(web_enabled: bool) -> Option<AxumRouter> {
    if web_enabled {
        Some(AxumRouter::new().fallback(static_handler))
    } else {
        None
    }
}

fn print_startup_banner(
    log_level: &str,
    config: &Config,
    web_enabled: bool,
    stdio_enabled: bool,
    stdio_project: Option<&str>,
) {
    banner::print_banner(
        log_level,
        config,
        web_enabled,
        stdio_enabled,
        stdio_project,
    );
}

async fn run_stdio_transport(
    router: Arc<Router>,
    stdio_profile: Option<Arc<ClientProfile>>,
    stdio_project: Option<String>,
    stdio_allowed_servers: Option<Arc<HashSet<String>>>,
) -> anyhow::Result<()> {
    record_stdio_client(
        stdio_profile.as_ref().map(|profile| profile.name.clone()),
        stdio_project.clone(),
    );
    let transport = StdioTransport::new();
    let stdio_profile = stdio_profile.clone();
    let stdio_allowed_servers = stdio_allowed_servers.clone();
    let stdio_project = stdio_project.clone();
    transport
        .run_loop(|line| {
            let router = router.clone();
            let profile = stdio_profile.clone();
            let allowed_servers = stdio_allowed_servers.clone();
            let stdio_project = stdio_project.clone();
            async move {
                record_stdio_client(
                    profile.as_ref().map(|profile| profile.name.clone()),
                    stdio_project.clone(),
                );
                match serde_json::from_str(&line) {
                    Ok(request) => match router
                        .handle_request(request, profile, allowed_servers)
                        .await
                    {
                        Ok(Some(response)) => serde_json::to_string(&response).ok(),
                        Ok(None) => None,
                        Err(e) => {
                            error!("Router error: {}", e);
                            None
                        }
                    },
                    Err(e) => {
                        error!("JSON parse error: {}", e);
                        None
                    }
                }
            }
        })
        .await?;
    Ok(())
}

/// Executes the serve command, starting transports and background tasks.
///
/// # Errors
///
/// Returns an error if configuration validation fails or transports cannot start.
pub async fn execute(args: ServeArgs) -> anyhow::Result<()> {
    let ServeArgs {
        config: config_path,
        log_level: log_level_override,
        quiet,
        project,
        profile,
        lang,
        no_web,
        no_stdio,
    } = args;

    if let Some(lang) = &lang {
        rust_i18n::set_locale(lang);
    }

    let config = load_config(&config_path)?;

    let log_level = if quiet {
        "off".to_string()
    } else {
        log_level_override.unwrap_or_else(|| config.settings.log_level.clone())
    };
    init_logging(&log_level);

    let registry = Arc::new(Registry::new(config.settings.namespace_strategy));
    let pool = Arc::new(BackendPool::new());
    let project_manager = Arc::new(ProjectManager::new(config.projects.clone()));
    let profile_manager = Arc::new(ProfileManager::new(config.profiles.clone()));

    // DB and Analytics initialization
    let db = Database::new("sqlite:mcp-director.db").await?;
    let analytics = Arc::new(Analytics::new(db.pool().clone()));

    let stdio_context = validate_stdio_context(
        &config,
        project_manager.as_ref(),
        profile_manager.as_ref(),
        project,
        profile,
    )?;
    let router = setup_router(
        &config_path,
        &config,
        registry.clone(),
        pool.clone(),
        profile_manager.clone(),
        project_manager.clone(),
        analytics.clone(),
    )
    .await?;

    // Watcher setup (kept alive for the duration of serve).
    let _config_watcher = {
        let config_path_for_watcher = config_path.clone();
        let router_for_watcher = router.clone();
        ConfigWatcher::new(&config_path, move || {
            info!("Hot reload triggered!");
            let config_path = config_path_for_watcher.clone();
            let router = router_for_watcher.clone();
            tokio::spawn(async move {
                match load_config(&config_path) {
                    Ok(new_config) => {
                        if let Err(e) = router.reload_config(new_config).await {
                            error!("Reload error: {}", e);
                        }
                    }
                    Err(e) => error!("Failed to load new config: {}", e),
                }
            });
        })?
    };

    let web_enabled = !no_web && config.settings.web.enabled;
    let stdio_enabled = config.settings.stdio.enabled && !no_stdio;

    spawn_health_check(pool.clone(), router.clone());
    spawn_http_transport(router.clone(), &config, web_enabled)?;
    print_startup_banner(
        &log_level,
        &config,
        web_enabled,
        stdio_enabled,
        stdio_context.project.as_deref(),
    );

    // STDIO transport launch
    if stdio_enabled {
        run_stdio_transport(
            router.clone(),
            stdio_context.profile,
            stdio_context.project,
            stdio_context.allowed_servers,
        )
        .await?;
    } else {
        tokio::signal::ctrl_c().await?;
        info!("Shutting down...");
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::response::IntoResponse;
    use mcp_director_config::schema::{Config, ProfileConfig, ProjectConfig};
    use mcp_director_core::profiles::ProfileManager;
    use mcp_director_core::projects::ProjectManager;
    use mcp_director_core::registry::Registry;
    use mcp_director_backends::pool::BackendPool;
    use mcp_director_protocol::namespace::NamespaceStrategy;
    use std::collections::HashMap;

    #[tokio::test]
    async fn test_static_handler_index() {
        let response = static_handler(Uri::from_static("/")).await.into_response();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            "text/html"
        );
    }

    #[tokio::test]
    async fn test_static_handler_missing_asset() {
        let response = static_handler(Uri::from_static("/missing.js")).await.into_response();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn test_static_handler_spa_fallback() {
        let response = static_handler(Uri::from_static("/some/route")).await.into_response();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            "text/html"
        );
    }

    #[test]
    fn test_validate_stdio_context_requires_profile_when_auth_enabled() {
        let mut config = Config::default();
        config.settings.auth.enabled = true;
        config.profiles.clear();
        let project_manager = ProjectManager::new(config.projects.clone());
        let profile_manager = ProfileManager::new(config.profiles.clone());

        let err = validate_stdio_context(
            &config,
            &project_manager,
            &profile_manager,
            None,
            None,
        )
        .err()
        .expect("expected validation error");
        assert!(err.to_string().contains("Profile is required"));
    }

    #[test]
    fn test_validate_stdio_context_requires_project_for_restricted_profile() {
        let mut config = Config::default();
        let mut profile = ProfileConfig::default();
        profile.allow_all_servers = false;
        config.profiles.insert("default".to_string(), profile);
        let project_manager = ProjectManager::new(config.projects.clone());
        let profile_manager = ProfileManager::new(config.profiles.clone());

        let err = validate_stdio_context(
            &config,
            &project_manager,
            &profile_manager,
            None,
            None,
        )
        .err()
        .expect("expected validation error");
        assert!(err.to_string().contains("project selection"));
    }

    #[test]
    fn test_validate_stdio_context_rejects_forbidden_project() {
        let mut config = Config::default();
        let mut profile = ProfileConfig::default();
        profile.allow_all_servers = false;
        profile.allowed_projects = vec!["allowed".to_string()];
        config.profiles.insert("default".to_string(), profile);
        config.projects.insert(
            "blocked".to_string(),
            ProjectConfig {
                servers: vec![],
                overrides: HashMap::new(),
            },
        );
        let project_manager = ProjectManager::new(config.projects.clone());
        let profile_manager = ProfileManager::new(config.profiles.clone());

        let err = validate_stdio_context(
            &config,
            &project_manager,
            &profile_manager,
            Some("blocked".to_string()),
            None,
        )
        .err()
        .expect("expected validation error");
        assert!(err.to_string().contains("does not allow project"));
    }

    #[test]
    fn test_spawn_http_transport_localhost_only_error() {
        let mut config = Config::default();
        config.settings.http.enabled = true;
        config.settings.http.localhost_only = true;
        config.settings.http.host = "0.0.0.0".to_string();
        let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
        let pool = Arc::new(BackendPool::new());
        let router = Arc::new(Router::new(registry, pool));

        let err = spawn_http_transport(router, &config, false).unwrap_err();
        assert!(err.to_string().contains("localhost_only"));
    }

    #[test]
    fn test_build_fallback_router_disabled_when_no_web() {
        assert!(build_fallback_router(false).is_none());
        assert!(build_fallback_router(true).is_some());
    }

    #[test]
    fn test_validate_stdio_context_profile_not_found() {
        let config = Config::default();
        let project_manager = ProjectManager::new(config.projects.clone());
        let profile_manager = ProfileManager::new(HashMap::new());

        let err = validate_stdio_context(
            &config,
            &project_manager,
            &profile_manager,
            None,
            Some("nonexistent".to_string()),
        )
        .err()
        .expect("expected validation error");
        assert!(err.to_string().contains("Profile nonexistent not found"));
    }

    #[test]
    fn test_validate_stdio_context_project_not_found() {
        let mut config = Config::default();
        let mut profile = ProfileConfig::default();
        profile.allow_all_servers = false;
        profile.allowed_projects = vec!["myproject".to_string()];
        config.profiles.insert("default".to_string(), profile);
        let project_manager = ProjectManager::new(HashMap::new());
        let profile_manager = ProfileManager::new(config.profiles.clone());

        let err = validate_stdio_context(
            &config,
            &project_manager,
            &profile_manager,
            Some("myproject".to_string()),
            None,
        )
        .err()
        .expect("expected validation error");
        assert!(err.to_string().contains("Project myproject not found"));
    }

    #[test]
    fn test_validate_stdio_context_allow_all_servers_success() {
        let mut config = Config::default();
        let mut profile = ProfileConfig::default();
        profile.allow_all_servers = true;
        config.profiles.insert("default".to_string(), profile);
        let project_manager = ProjectManager::new(HashMap::new());
        let profile_manager = ProfileManager::new(config.profiles.clone());

        let result = validate_stdio_context(
            &config,
            &project_manager,
            &profile_manager,
            None,
            None,
        );
        assert!(result.is_ok());
        let ctx = result.unwrap();
        assert!(ctx.project.is_none());
        assert!(ctx.profile.is_some());
        assert!(ctx.allowed_servers.is_none());
    }

    #[test]
    fn test_validate_stdio_context_with_allowed_project() {
        let mut config = Config::default();
        let mut profile = ProfileConfig::default();
        profile.allow_all_servers = false;
        profile.allowed_projects = vec!["myproject".to_string()];
        config.profiles.insert("default".to_string(), profile);
        config.projects.insert(
            "myproject".to_string(),
            ProjectConfig {
                servers: vec!["server1".to_string(), "server2".to_string()],
                overrides: HashMap::new(),
            },
        );
        let project_manager = ProjectManager::new(config.projects.clone());
        let profile_manager = ProfileManager::new(config.profiles.clone());

        let result = validate_stdio_context(
            &config,
            &project_manager,
            &profile_manager,
            Some("myproject".to_string()),
            None,
        );
        assert!(result.is_ok());
        let ctx = result.unwrap();
        assert_eq!(ctx.project, Some("myproject".to_string()));
        assert!(ctx.profile.is_some());
        let allowed = ctx.allowed_servers.unwrap();
        assert!(allowed.contains("server1"));
        assert!(allowed.contains("server2"));
    }

    #[test]
    fn test_validate_stdio_context_uses_default_project() {
        let mut config = Config::default();
        config.settings.default_project = Some("default-proj".to_string());
        let mut profile = ProfileConfig::default();
        profile.allow_all_servers = true;
        config.profiles.insert("default".to_string(), profile);
        config.projects.insert(
            "default-proj".to_string(),
            ProjectConfig {
                servers: vec!["srv".to_string()],
                overrides: HashMap::new(),
            },
        );
        let project_manager = ProjectManager::new(config.projects.clone());
        let profile_manager = ProfileManager::new(config.profiles.clone());

        let result = validate_stdio_context(
            &config,
            &project_manager,
            &profile_manager,
            None, // no explicit project
            None,
        );
        assert!(result.is_ok());
        let ctx = result.unwrap();
        assert_eq!(ctx.project, Some("default-proj".to_string()));
    }

    #[test]
    fn test_validate_stdio_context_explicit_profile_overrides_default() {
        let mut config = Config::default();
        let mut default_profile = ProfileConfig::default();
        default_profile.allow_all_servers = true;
        let mut custom_profile = ProfileConfig::default();
        custom_profile.allow_all_servers = true;
        config.profiles.insert("default".to_string(), default_profile);
        config.profiles.insert("custom".to_string(), custom_profile);
        let project_manager = ProjectManager::new(HashMap::new());
        let profile_manager = ProfileManager::new(config.profiles.clone());

        let result = validate_stdio_context(
            &config,
            &project_manager,
            &profile_manager,
            None,
            Some("custom".to_string()),
        );
        assert!(result.is_ok());
        let ctx = result.unwrap();
        assert_eq!(ctx.profile.as_ref().map(|p| p.name.as_str()), Some("custom"));
    }

    #[test]
    fn test_validate_stdio_context_no_profile_no_auth() {
        let mut config = Config::default();
        config.settings.auth.enabled = false;
        config.profiles.clear();
        let project_manager = ProjectManager::new(HashMap::new());
        let profile_manager = ProfileManager::new(HashMap::new());

        let result = validate_stdio_context(
            &config,
            &project_manager,
            &profile_manager,
            None,
            None,
        );
        assert!(result.is_ok());
        let ctx = result.unwrap();
        assert!(ctx.profile.is_none());
    }

    #[test]
    fn test_spawn_http_transport_disabled() {
        let mut config = Config::default();
        config.settings.http.enabled = false;
        let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
        let pool = Arc::new(BackendPool::new());
        let router = Arc::new(Router::new(registry, pool));

        let result = spawn_http_transport(router, &config, false);
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_spawn_http_transport_localhost_only_valid() {
        let mut config = Config::default();
        config.settings.http.enabled = true;
        config.settings.http.localhost_only = true;
        config.settings.http.host = "127.0.0.1".to_string();
        let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
        let pool = Arc::new(BackendPool::new());
        let router = Arc::new(Router::new(registry, pool));

        // This spawns a task but doesn't fail validation
        let result = spawn_http_transport(router, &config, false);
        assert!(result.is_ok());
    }

    #[test]
    fn test_stdio_context_struct() {
        let ctx = StdioContext {
            project: Some("test".to_string()),
            profile: None,
            allowed_servers: None,
        };
        assert_eq!(ctx.project.as_deref(), Some("test"));
    }

    #[test]
    fn test_serve_args_defaults() {
        let args = ServeArgs {
            config: PathBuf::from("config.yaml"),
            log_level: None,
            quiet: false,
            project: None,
            profile: None,
            lang: None,
            no_web: false,
            no_stdio: false,
        };
        assert!(!args.quiet);
        assert!(!args.no_web);
        assert!(!args.no_stdio);
    }
}
