use crate::client_registry::get_stdio_client;
use crate::http::{insert_www_authenticate, now_ms, HttpContext};
use axum::{
    body::Body,
    extract::Query,
    extract::State,
    http::{header, HeaderMap, HeaderValue, Method, Request, StatusCode},
    middleware::{from_fn_with_state, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
    Json, Router as AxumRouter,
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use bcrypt::{hash, verify};
use serde::Deserialize;
use serde_json::{json, Value};
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;
use tracing::warn;

#[cfg(test)]
use crate::auth::AuthState;
use crate::auth::AdminSession;

const CLIENT_INACTIVITY_TIMEOUT_MS: u64 = 15 * 60 * 1000;
const CLIENT_CLEANUP_INTERVAL_SECS: u64 = 60;
const ADMIN_SESSION_TTL_MS: u64 = 12 * 60 * 60 * 1000;
const SESSION_COOKIE_NAME: &str = "mcp_director_session";
const CSRF_COOKIE_NAME: &str = "mcp_director_csrf";
const CSRF_HEADER_NAME: &str = "x-csrf-token";

/// Converts a Config to a JSON Value, removing sensitive fields like password_hash.
/// This should be used when returning config data in API responses.
fn sanitize_config_for_response(config: &mcp_director_config::schema::Config) -> Value {
    let mut json = serde_json::to_value(config).unwrap_or_else(|_| json!({}));

    // Remove password_hash from auth settings
    if let Some(settings) = json.get_mut("settings") {
        if let Some(auth) = settings.get_mut("auth") {
            if let Some(obj) = auth.as_object_mut() {
                obj.remove("password_hash");
                // Indicate whether a password is set without revealing the hash
                obj.insert(
                    "password_configured".to_string(),
                    json!(!config.settings.auth.password_hash.is_empty()),
                );
            }
        }
    }

    // Remove tokens from profile auth configs
    if let Some(profiles) = json.get_mut("profiles") {
        if let Some(profiles_obj) = profiles.as_object_mut() {
            for (_name, profile) in profiles_obj.iter_mut() {
                if let Some(auth) = profile.get_mut("auth") {
                    if let Some(auth_obj) = auth.as_object_mut() {
                        if auth_obj.contains_key("token") {
                            auth_obj.remove("token");
                            auth_obj.insert("token_configured".to_string(), json!(true));
                        }
                    }
                }
            }
        }
    }

    json
}

pub fn create_api_router(context: Arc<HttpContext>) -> AxumRouter<Arc<HttpContext>> {
    let protected = AxumRouter::<Arc<HttpContext>>::new()
        .route("/servers", get(list_servers).post(add_server))
        .route("/servers/{name}", delete(remove_server))
        .route("/servers/{name}/status", get(get_server_status))
        .route("/tools", get(list_tools))
        .route("/catalog", get(get_catalog))
        .route("/profiles", get(list_profiles).post(add_profile))
        .route("/profiles/{name}", delete(remove_profile))
        .route("/projects", get(list_projects).post(add_project))
        .route("/projects/{name}", delete(remove_project))
        .route("/clients", get(list_clients))
        .route("/config", get(get_config).post(update_config))
        .route("/config/reload", post(reload_config))
        .route("/auth/enable", post(enable_auth))
        .route_layer(from_fn_with_state(context.clone(), require_admin));

    AxumRouter::<Arc<HttpContext>>::new()
        .route("/login", post(login_handler))
        .merge(protected)
}

async fn require_admin(
    State(context): State<Arc<HttpContext>>,
    request: Request<Body>,
    next: Next,
) -> Response {
    if request.method() == Method::OPTIONS {
        return next.run(request).await;
    }
    if !auth_enabled(&context) {
        return next.run(request).await;
    }

    if admin_authorized(&context, request.headers()) {
        return next.run(request).await;
    }

    if let Some(session_token) = cookie_value(request.headers(), SESSION_COOKIE_NAME) {
        if let Some(session) = context
            .auth_state
            .get_admin_session(&session_token, now_ms())
            .await
        {
            if is_state_changing(request.method()) {
                if let Err(response) = validate_csrf(request.headers(), &session) {
                    return response;
                }
            }
            return next.run(request).await;
        }
    }

    let mut response = (
        StatusCode::UNAUTHORIZED,
        Json(json!({"status": "error", "message": "Unauthorized"})),
    )
        .into_response();
    insert_www_authenticate(response.headers_mut(), &context, request.headers());
    response
}

fn auth_enabled(context: &HttpContext) -> bool {
    context
        .router
        .get_config()
        .map(|config| config.settings.auth.enabled)
        .unwrap_or(false)
}

fn verify_admin_credentials(context: &HttpContext, username: &str, password: &str) -> bool {
    let config = match context.router.get_config() {
        Some(config) => config,
        None => return false,
    };
    let auth = config.settings.auth;
    if username != auth.username {
        return false;
    }
    verify(password, &auth.password_hash).unwrap_or(false)
}

pub(crate) fn admin_authorized(context: &HttpContext, headers: &HeaderMap) -> bool {
    let credentials = parse_basic_auth(headers);
    let (username, password) = match credentials {
        Some(value) => value,
        None => return false,
    };
    verify_admin_credentials(context, &username, &password)
}

pub(crate) fn parse_basic_auth(headers: &HeaderMap) -> Option<(String, String)> {
    let header_value = headers.get(axum::http::header::AUTHORIZATION)?;
    let header_str = header_value.to_str().ok()?;
    let encoded = header_str.strip_prefix("Basic ")?;
    let decoded = STANDARD.decode(encoded.as_bytes()).ok()?;
    let decoded_str = String::from_utf8(decoded).ok()?;
    let (username, password) = decoded_str.split_once(':')?;
    Some((username.to_string(), password.to_string()))
}

fn is_state_changing(method: &Method) -> bool {
    matches!(
        *method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    )
}

fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    for header_value in headers.get_all(header::COOKIE).iter() {
        let cookies = match header_value.to_str() {
            Ok(value) => value,
            Err(_) => continue,
        };
        for part in cookies.split(';') {
            let mut iter = part.trim().splitn(2, '=');
            let key = match iter.next() {
                Some(value) => value.trim(),
                None => continue,
            };
            let value = match iter.next() {
                Some(value) => value.trim(),
                None => continue,
            };
            if key == name {
                return Some(value.to_string());
            }
        }
    }
    None
}

fn validate_csrf(headers: &HeaderMap, session: &AdminSession) -> Result<(), Response> {
    let header_value = headers
        .get(CSRF_HEADER_NAME)
        .and_then(|value| value.to_str().ok());
    if header_value != Some(session.csrf_token.as_str()) {
        return Err(
            (
                StatusCode::FORBIDDEN,
                Json(json!({"status": "error", "message": "Invalid CSRF token"})),
            )
                .into_response(),
        );
    }
    Ok(())
}

#[derive(Deserialize)]
struct LoginRequest {
    username: String,
    password: String,
}

#[derive(Deserialize)]
struct AuthEnableRequest {
    username: String,
    password: String,
}

fn request_is_secure(headers: &HeaderMap) -> bool {
    headers
        .get("x-forwarded-proto")
        .and_then(|value| value.to_str().ok())
        .map(|value| value.eq_ignore_ascii_case("https"))
        .unwrap_or(false)
        || headers
            .get("x-forwarded-ssl")
            .and_then(|value| value.to_str().ok())
            .map(|value| value.eq_ignore_ascii_case("on"))
            .unwrap_or(false)
}

fn build_cookie(
    name: &str,
    value: &str,
    max_age_secs: u64,
    http_only: bool,
    secure: bool,
) -> String {
    let mut cookie = format!(
        "{}={}; Path=/; SameSite=Strict; Max-Age={}",
        name, value, max_age_secs
    );
    if http_only {
        cookie.push_str("; HttpOnly");
    }
    if secure {
        cookie.push_str("; Secure");
    }
    cookie
}

fn append_set_cookie(headers: &mut HeaderMap, value: String) {
    if let Ok(header_value) = HeaderValue::from_str(&value) {
        headers.append(header::SET_COOKIE, header_value);
    } else {
        warn!("Failed to set cookie header");
    }
}

fn resolve_catalog_path(context: &HttpContext) -> PathBuf {
    if let Some(config_path) = context.router.get_config_path() {
        if let Some(parent) = config_path.parent() {
            return parent.join("mcp-catalog.json");
        }
    }
    PathBuf::from("config/mcp-catalog.json")
}

pub(crate) fn spawn_client_cleanup(context: Arc<HttpContext>) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(CLIENT_CLEANUP_INTERVAL_SECS));
        loop {
            ticker.tick().await;
            let now = now_ms();
            let mut sessions = context.sessions.write().await;
            sessions.retain(|_, info| {
                now.saturating_sub(info.last_request_ms) <= CLIENT_INACTIVITY_TIMEOUT_MS
            });
            let mut http_clients = context.http_clients.write().await;
            http_clients.retain(|_, info| {
                now.saturating_sub(info.last_request_ms) <= CLIENT_INACTIVITY_TIMEOUT_MS
            });
        }
    });
}

async fn login_handler(
    State(context): State<Arc<HttpContext>>,
    headers: HeaderMap,
    Json(payload): Json<LoginRequest>,
) -> Response {
    if !auth_enabled(&context) {
        return Json(json!({"status": "ok"})).into_response();
    }

    if !verify_admin_credentials(&context, &payload.username, &payload.password) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({"status": "error", "message": "Unauthorized"})),
        )
            .into_response();
    }

    let session_token = Uuid::new_v4().to_string();
    let csrf_token = Uuid::new_v4().to_string();
    let expires_at = now_ms().saturating_add(ADMIN_SESSION_TTL_MS);
    context
        .auth_state
        .store_admin_session(
            session_token.clone(),
            AdminSession {
                csrf_token: csrf_token.clone(),
                expires_at,
            },
        )
        .await;

    let secure = request_is_secure(&headers);
    let max_age_secs = ADMIN_SESSION_TTL_MS / 1000;
    let session_cookie =
        build_cookie(SESSION_COOKIE_NAME, &session_token, max_age_secs, true, secure);
    let csrf_cookie =
        build_cookie(CSRF_COOKIE_NAME, &csrf_token, max_age_secs, false, secure);

    let mut response = Json(json!({"status": "ok"})).into_response();
    append_set_cookie(response.headers_mut(), session_cookie);
    append_set_cookie(response.headers_mut(), csrf_cookie);
    response
}

async fn enable_auth(
    State(context): State<Arc<HttpContext>>,
    Json(payload): Json<AuthEnableRequest>,
) -> Json<Value> {
    let username = payload.username.trim();
    if username.is_empty() {
        return Json(json!({"status": "error", "message": "Username is required"}));
    }
    if payload.password.is_empty() {
        return Json(json!({"status": "error", "message": "Password is required"}));
    }
    let mut config = match context.router.get_config() {
        Some(config) => config,
        None => return Json(json!({"status": "error", "message": "Config not loaded"})),
    };
    let password_hash = match hash(&payload.password, bcrypt::DEFAULT_COST) {
        Ok(hash) => hash,
        Err(e) => {
            return Json(json!({
                "status": "error",
                "message": format!("Failed to hash password: {}", e)
            }));
        }
    };
    config.settings.auth.enabled = true;
    config.settings.auth.username = username.to_string();
    config.settings.auth.password_hash = password_hash;

    match context.router.update_config_file(config.clone()).await {
        Ok(_) => {
            let sanitized = sanitize_config_for_response(&config);
            Json(json!({"status": "ok", "config": sanitized}))
        }
        Err(e) => Json(json!({"status": "error", "message": e.to_string()})),
    }
}

async fn add_project(
    State(context): State<Arc<HttpContext>>,
    Json(payload): Json<Value>,
) -> Json<Value> {
    let name = payload.get("name").and_then(|v| v.as_str());
    let config_val = payload.get("config");

    if let (Some(name), Some(config_val)) = (name, config_val) {
        match serde_json::from_value::<mcp_director_config::schema::ProjectConfig>(
            config_val.clone(),
        ) {
            Ok(config) => match context.router.add_project(name.to_string(), config).await {
                Ok(_) => Json(json!({"status": "ok"})),
                Err(e) => Json(json!({"status": "error", "message": e.to_string()})),
            },
            Err(e) => Json(json!({"status": "error", "message": format!("Invalid config: {}", e)})),
        }
    } else {
        Json(json!({"status": "error", "message": "Missing name or config"}))
    }
}

async fn remove_project(
    State(context): State<Arc<HttpContext>>,
    axum::extract::Path(name): axum::extract::Path<String>,
) -> Json<Value> {
    match context.router.remove_project(&name).await {
        Ok(_) => Json(json!({"status": "ok"})),
        Err(e) => Json(json!({"status": "error", "message": e.to_string()})),
    }
}

async fn add_profile(
    State(context): State<Arc<HttpContext>>,
    Json(payload): Json<Value>,
) -> Json<Value> {
    let name = payload.get("name").and_then(|v| v.as_str());
    let config_val = payload.get("config");

    if let (Some(name), Some(config_val)) = (name, config_val) {
        match serde_json::from_value::<mcp_director_config::schema::ProfileConfig>(
            config_val.clone(),
        ) {
            Ok(config) => match context.router.add_profile(name.to_string(), config).await {
                Ok(_) => Json(json!({"status": "ok"})),
                Err(e) => Json(json!({"status": "error", "message": e.to_string()})),
            },
            Err(e) => Json(json!({"status": "error", "message": format!("Invalid config: {}", e)})),
        }
    } else {
        Json(json!({"status": "error", "message": "Missing name or config"}))
    }
}

async fn remove_profile(
    State(context): State<Arc<HttpContext>>,
    axum::extract::Path(name): axum::extract::Path<String>,
) -> Json<Value> {
    match context.router.remove_profile(&name).await {
        Ok(_) => Json(json!({"status": "ok"})),
        Err(e) => Json(json!({"status": "error", "message": e.to_string()})),
    }
}

async fn get_catalog(State(context): State<Arc<HttpContext>>) -> Json<Value> {
    let path = resolve_catalog_path(&context);
    match tokio::fs::read_to_string(&path).await {
        Ok(content) => match serde_json::from_str::<Value>(&content) {
            Ok(catalog) => Json(json!({"status": "ok", "catalog": catalog})),
            Err(e) => {
                Json(json!({"status": "error", "message": format!("Invalid catalog JSON: {}", e)}))
            }
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => Json(json!({
            "status": "ok",
            "catalog": {
                "schemaVersion": "1.0",
                "servers": []
            }
        })),
        Err(e) => {
            Json(json!({"status": "error", "message": format!("Failed to read catalog: {}", e)}))
        }
    }
}

async fn get_config(State(context): State<Arc<HttpContext>>) -> Json<Value> {
    match context.router.get_config() {
        Some(config) => {
            let sanitized = sanitize_config_for_response(&config);
            Json(json!({"status": "ok", "config": sanitized}))
        }
        None => Json(json!({"status": "error", "message": "Config not loaded"})),
    }
}

async fn update_config(
    State(context): State<Arc<HttpContext>>,
    Json(payload): Json<mcp_director_config::schema::Config>,
) -> Json<Value> {
    match context.router.update_config_file(payload).await {
        Ok(_) => Json(json!({"status": "ok"})),
        Err(e) => Json(json!({"status": "error", "message": e.to_string()})),
    }
}

async fn list_servers(State(context): State<Arc<HttpContext>>) -> Json<Value> {
    let servers = context.router.list_backends();
    Json(json!({"servers": servers}))
}

async fn reload_config(State(context): State<Arc<HttpContext>>) -> Json<Value> {
    match context.router.reload_from_file().await {
        Ok(_) => Json(json!({"status": "ok", "message": "Reload signal processed"})),
        Err(e) => Json(json!({"status": "error", "message": e.to_string()})),
    }
}

async fn add_server(
    State(context): State<Arc<HttpContext>>,
    Query(query): Query<PersistQuery>,
    Json(payload): Json<Value>,
) -> Json<Value> {
    let name = payload.get("name").and_then(|v| v.as_str());
    let config_val = payload.get("config");
    let persist = query.persist.unwrap_or(true);

    if let (Some(name), Some(config_val)) = (name, config_val) {
        let server_config = match serde_json::from_value::<mcp_director_config::schema::ServerConfig>(
            config_val.clone(),
        ) {
            Ok(config) => config,
            Err(e) => {
                return Json(
                    json!({"status": "error", "message": format!("Invalid config: {}", e)}),
                )
            }
        };

        if !persist {
            if context.router.list_backends().iter().any(|b| b == name) {
                return Json(json!({"status": "ok", "message": "Server already running"}));
            }

            match mcp_director_backends::factory::create_backend(name, &server_config).await {
                Ok(backend) => match context.router.add_backend_and_initialize(backend).await {
                    Ok(_) => Json(json!({"status": "ok"})),
                    Err(e) => Json(json!({
                        "status": "error",
                        "message": format!("Initialization failed: {}", e)
                    })),
                },
                Err(e) => Json(json!({"status": "error", "message": e.to_string()})),
            }
        } else {
            let mut config = match context.router.get_config() {
                Some(config) => config,
                None => {
                    return Json(json!({
                        "status": "error",
                        "message": "Config not loaded"
                    }))
                }
            };

            config
                .servers
                .insert(name.to_string(), server_config.clone());

            match context.router.update_config_file(config).await {
                Ok(_) => Json(json!({"status": "ok"})),
                Err(e) => Json(json!({"status": "error", "message": e.to_string()})),
            }
        }
    } else {
        Json(json!({"status": "error", "message": "Missing name or config"}))
    }
}

async fn remove_server(
    State(context): State<Arc<HttpContext>>,
    Query(query): Query<PersistQuery>,
    axum::extract::Path(name): axum::extract::Path<String>,
) -> Json<Value> {
    let persist = query.persist.unwrap_or(true);

    if !persist {
        match context.router.remove_backend(&name).await {
            Ok(_) => Json(json!({"status": "ok"})),
            Err(e) => Json(json!({"status": "error", "message": e.to_string()})),
        }
    } else {
        let mut config = match context.router.get_config() {
            Some(config) => config,
            None => {
                return Json(json!({
                    "status": "error",
                    "message": "Config not loaded"
                }))
            }
        };

        if config.servers.remove(&name).is_none() {
            return Json(json!({"status": "error", "message": "Server not found"}));
        }

        match context.router.update_config_file(config).await {
            Ok(_) => Json(json!({"status": "ok"})),
            Err(e) => Json(json!({"status": "error", "message": e.to_string()})),
        }
    }
}

async fn get_server_status(
    State(context): State<Arc<HttpContext>>,
    axum::extract::Path(name): axum::extract::Path<String>,
) -> Json<Value> {
    match context.router.get_backend_status(&name).await {
        Ok(status) => Json(status),
        Err(e) => Json(json!({"status": "error", "message": e.to_string()})),
    }
}

#[derive(Deserialize)]
struct PersistQuery {
    persist: Option<bool>,
}

#[derive(Deserialize)]
struct ToolsQuery {
    include_disabled: Option<bool>,
}

async fn list_tools(
    State(context): State<Arc<HttpContext>>,
    Query(query): Query<ToolsQuery>,
) -> Json<Value> {
    let include_disabled = query.include_disabled.unwrap_or(false);
    let disabled = context.router.disabled_tools();
    let tools = context.router.list_tools();
    let tools = tools
        .into_iter()
        .filter(|tool| include_disabled || !disabled.contains(&tool.name))
        .map(|tool| {
            let is_disabled = disabled.contains(&tool.name);
            let mut value = serde_json::to_value(&tool).unwrap_or_else(|_| json!({}));
            if let Some(obj) = value.as_object_mut() {
                obj.insert("server_name".to_string(), json!(tool.server_name));
                obj.insert("disabled".to_string(), json!(is_disabled));
            }
            value
        })
        .collect::<Vec<_>>();
    Json(json!({"tools": tools}))
}

async fn list_profiles(State(context): State<Arc<HttpContext>>) -> Json<Value> {
    let profiles = context.router.list_profiles();
    Json(json!({"profiles": profiles}))
}

async fn list_projects(State(context): State<Arc<HttpContext>>) -> Json<Value> {
    let projects = context.router.list_projects();
    Json(json!({"projects": projects}))
}

async fn list_clients(State(context): State<Arc<HttpContext>>) -> Json<Value> {
    let now = now_ms();
    let mut sessions = context.sessions.write().await;
    sessions
        .retain(|_, info| now.saturating_sub(info.last_request_ms) <= CLIENT_INACTIVITY_TIMEOUT_MS);
    let mut http_clients = context.http_clients.write().await;
    http_clients
        .retain(|_, info| now.saturating_sub(info.last_request_ms) <= CLIENT_INACTIVITY_TIMEOUT_MS);

    let mut clients: Vec<Value> = sessions
        .iter()
        .map(|(id, info)| {
            json!({
                "id": id,
                "endpoint": info.endpoint,
                "params": info.params,
                "profile": info.profile.as_ref().map(|p| p.name.clone()),
                "project": info.project,
                "last_request_ms": info.last_request_ms,
            })
        })
        .collect();

    clients.extend(http_clients.values().map(|info| {
        json!({
            "id": info.id,
            "endpoint": info.endpoint,
            "params": info.params,
            "profile": info.profile,
            "project": info.project,
            "last_request_ms": info.last_request_ms,
        })
    }));

    if let Some(info) = get_stdio_client() {
        if now.saturating_sub(info.last_request_ms) <= CLIENT_INACTIVITY_TIMEOUT_MS {
            clients.push(json!({
                "id": info.id,
                "endpoint": info.endpoint,
                "params": info.params,
                "profile": info.profile,
                "project": info.project,
                "last_request_ms": info.last_request_ms,
            }));
        }
    }

    Json(json!({ "status": "ok", "clients": clients }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::extract::{Path, Query, State};
    use crate::client_registry::record_stdio_client;
    use crate::http::{HttpClientInfo, SessionInfo};
    use mcp_director_backends::pool::BackendPool;
    use mcp_director_config::loader::{load_config, save_config};
    use mcp_director_core::profiles::ProfileManager;
    use mcp_director_core::projects::ProjectManager;
    use mcp_director_core::registry::Registry;
    use mcp_director_core::router::Router;
    use mcp_director_shared::events::EventBus;
    use std::time::{SystemTime, UNIX_EPOCH};
    use crate::metrics::MetricsRegistry;

    async fn setup_context() -> Arc<HttpContext> {
        let _event_bus = Arc::new(EventBus::new());
        let registry = Arc::new(Registry::new(
            mcp_director_protocol::namespace::NamespaceStrategy::Prefix,
        ));
        let pool = Arc::new(BackendPool::new());
        let mut router = Router::new(registry, pool);

        let profile_manager = Arc::new(ProfileManager::new(std::collections::HashMap::new()));
        let project_manager = Arc::new(ProjectManager::new(std::collections::HashMap::new()));

        router = router
            .with_profiles(profile_manager)
            .with_projects(project_manager);

        Arc::new(HttpContext {
            router: Arc::new(router),
            sessions: tokio::sync::RwLock::new(std::collections::HashMap::new()),
            http_clients: tokio::sync::RwLock::new(std::collections::HashMap::new()),
            auth_state: Arc::new(AuthState::new()),
            metrics: Arc::new(MetricsRegistry::new()),
            rate_limiter: None,
        })
    }

    async fn setup_context_with_config() -> (Arc<HttpContext>, std::path::PathBuf) {
        let _event_bus = Arc::new(EventBus::new());
        let registry = Arc::new(Registry::new(
            mcp_director_protocol::namespace::NamespaceStrategy::Prefix,
        ));
        let pool = Arc::new(BackendPool::new());
        let mut router = Router::new(registry, pool);

        let profile_manager = Arc::new(ProfileManager::new(std::collections::HashMap::new()));
        let project_manager = Arc::new(ProjectManager::new(std::collections::HashMap::new()));

        router = router
            .with_profiles(profile_manager)
            .with_projects(project_manager);

        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let config_path = std::env::temp_dir().join(format!("config_api_{}.yaml", unique));
        let config = mcp_director_config::schema::Config::default();
        save_config(&config_path, &config).unwrap();

        let router = router.with_config_path(config_path.clone());
        router.reload_config(config).await.unwrap();

        let context = Arc::new(HttpContext {
            router: Arc::new(router),
            sessions: tokio::sync::RwLock::new(std::collections::HashMap::new()),
            http_clients: tokio::sync::RwLock::new(std::collections::HashMap::new()),
            auth_state: Arc::new(AuthState::new()),
            metrics: Arc::new(MetricsRegistry::new()),
            rate_limiter: None,
        });

        (context, config_path)
    }

    #[tokio::test]
    async fn test_list_endpoints() {
        let ctx = setup_context().await;

        let res = list_servers(State(ctx.clone())).await;
        assert!(res.0.get("servers").is_some());

        let res = list_tools(
            State(ctx.clone()),
            Query(ToolsQuery {
                include_disabled: None,
            }),
        )
        .await;
        assert!(res.0.get("tools").is_some());

        let res = list_profiles(State(ctx.clone())).await;
        assert!(res.0.get("profiles").is_some());

        let res = list_projects(State(ctx.clone())).await;
        assert!(res.0.get("projects").is_some());

        let res = list_clients(State(ctx.clone())).await;
        assert!(res.0.get("clients").is_some());
    }

    #[tokio::test]
    async fn test_list_clients_includes_stdio_and_http() {
        let ctx = setup_context().await;
        let now = now_ms();
        ctx.sessions.write().await.insert(
            "sse-1".to_string(),
            SessionInfo {
                tx: tokio::sync::mpsc::unbounded_channel().0,
                profile: None,
                project: None,
                allowed_servers: None,
                endpoint: "/sse".to_string(),
                params: std::collections::HashMap::new(),
                last_request_ms: now,
                protocol_version: None,
            },
        );
        ctx.http_clients.write().await.insert(
            "http-1".to_string(),
            HttpClientInfo {
                id: "http-1".to_string(),
                endpoint: "/mcp".to_string(),
                params: std::collections::HashMap::new(),
                profile: None,
                project: None,
                last_request_ms: now,
            },
        );
        record_stdio_client(None, None);

        let res = list_clients(State(ctx)).await;
        let clients = res.0.get("clients").and_then(|v| v.as_array()).unwrap();
        let ids: Vec<String> = clients
            .iter()
            .filter_map(|client| client.get("id").and_then(|v| v.as_str()).map(|v| v.to_string()))
            .collect();
        assert!(ids.contains(&"sse-1".to_string()));
        assert!(ids.contains(&"http-1".to_string()));
        assert!(ids.contains(&"stdio".to_string()));
    }

    #[tokio::test]
    async fn test_list_clients_cleans_inactive() {
        let ctx = setup_context().await;
        let stale = now_ms().saturating_sub(CLIENT_INACTIVITY_TIMEOUT_MS + 1);
        ctx.sessions.write().await.insert(
            "stale-session".to_string(),
            SessionInfo {
                tx: tokio::sync::mpsc::unbounded_channel().0,
                profile: None,
                project: None,
                allowed_servers: None,
                endpoint: "/sse".to_string(),
                params: std::collections::HashMap::new(),
                last_request_ms: stale,
                protocol_version: None,
            },
        );
        ctx.http_clients.write().await.insert(
            "stale-http".to_string(),
            HttpClientInfo {
                id: "stale-http".to_string(),
                endpoint: "/mcp".to_string(),
                params: std::collections::HashMap::new(),
                profile: None,
                project: None,
                last_request_ms: stale,
            },
        );

        let res = list_clients(State(ctx.clone())).await;
        let clients = res.0.get("clients").and_then(|v| v.as_array()).unwrap();
        assert!(clients.iter().all(|client| {
            client.get("id") != Some(&json!("stale-session"))
                && client.get("id") != Some(&json!("stale-http"))
        }));
        assert!(ctx.sessions.read().await.is_empty());
        assert!(ctx.http_clients.read().await.is_empty());
    }

    #[tokio::test]
    async fn test_config_endpoints() {
        let ctx = setup_context().await;

        let res = get_config(State(ctx.clone())).await;
        assert!(res.0.get("status").is_some());

        let res = reload_config(State(ctx.clone())).await;
        assert_eq!(res.0.get("status").unwrap(), "error");
    }

    #[tokio::test]
    async fn test_enable_auth_updates_config() {
        let (ctx, config_path) = setup_context_with_config().await;
        let res = enable_auth(
            State(ctx.clone()),
            Json(AuthEnableRequest {
                username: "admin".to_string(),
                password: "secret".to_string(),
            }),
        )
        .await;
        assert_eq!(res.0.get("status").unwrap(), "ok");

        let updated = load_config(&config_path).unwrap();
        assert!(updated.settings.auth.enabled);
        assert_eq!(updated.settings.auth.username, "admin");
        assert!(bcrypt::verify("secret", &updated.settings.auth.password_hash).unwrap());

        let _ = std::fs::remove_file(&config_path);
    }

    #[tokio::test]
    async fn test_server_status_error() {
        let ctx = setup_context().await;
        let res = get_server_status(State(ctx.clone()), Path("nonexistent".to_string())).await;
        assert_eq!(res.0.get("status").unwrap(), "error");
    }

    #[tokio::test]
    async fn test_remove_server_error() {
        let ctx = setup_context().await;
        let res = remove_server(
            State(ctx.clone()),
            Query(PersistQuery { persist: None }),
            Path("nonexistent".to_string()),
        )
        .await;
        assert_eq!(res.0.get("status").unwrap(), "error");
    }

    #[tokio::test]
    async fn test_project_endpoints_error() {
        let ctx = setup_context().await;

        let res = remove_project(State(ctx.clone()), Path("nonexistent".to_string())).await;
        assert_eq!(res.0.get("status").unwrap(), "error");
    }

    #[tokio::test]
    async fn test_profile_endpoints_error() {
        let ctx = setup_context().await;

        let res = remove_profile(State(ctx.clone()), Path("nonexistent".to_string())).await;
        assert_eq!(res.0.get("status").unwrap(), "error");
    }

    #[tokio::test]
    async fn test_add_server_invalid_payload() {
        let ctx = setup_context().await;
        let res = add_server(
            State(ctx.clone()),
            Query(PersistQuery { persist: None }),
            Json(json!({})),
        )
        .await;
        assert_eq!(res.0.get("status").unwrap(), "error");
    }

    #[tokio::test]
    async fn test_add_remove_server_updates_config() {
        let (ctx, config_path) = setup_context_with_config().await;

        let res = add_server(
            State(ctx.clone()),
            Query(PersistQuery { persist: None }),
            Json(json!({
                "name": "demo",
                "config": {
                    "transport": "http",
                    "url": "http://localhost:9999"
                }
            })),
        )
        .await;
        assert_eq!(res.0.get("status").unwrap(), "ok");

        let updated = load_config(&config_path).unwrap();
        assert!(updated.servers.contains_key("demo"));

        let res = remove_server(
            State(ctx.clone()),
            Query(PersistQuery { persist: None }),
            Path("demo".to_string()),
        )
        .await;
        assert_eq!(res.0.get("status").unwrap(), "ok");

        let updated = load_config(&config_path).unwrap();
        assert!(!updated.servers.contains_key("demo"));

        let _ = std::fs::remove_file(&config_path);
    }
}
