use axum::http::{header, HeaderMap, HeaderName, HeaderValue, Method, Request, StatusCode};
use axum::{
    body::Bytes,
    extract::{Form, Path, Query, State},
    middleware::{from_fn, Next},
    response::{
        sse::{Event, Sse},
        Html, IntoResponse, Redirect, Response,
    },
    routing::{get, post},
    Json, Router as AxumRouter,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use futures::stream::{Stream, StreamExt};
use mcp_director_core::notifications::Notification;
use mcp_director_core::profiles::ClientProfile;
use mcp_director_core::router::Router;
use mcp_director_shared::error::Result;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tokio::sync::{mpsc, Mutex, RwLock};
use tokio::time::{Duration, Instant};
use tower_http::cors::{AllowHeaders, AllowMethods, AllowOrigin, Any, CorsLayer};
use tower_http::limit::RequestBodyLimitLayer;
use tracing::{debug, error, info, warn, Instrument};
use uuid::Uuid;

use crate::api::{create_api_router, spawn_client_cleanup};
use crate::metrics::MetricsRegistry;
use mcp_director_config::schema::{is_supported_protocol_version, Config};
use crate::auth::{
    AccessToken, AuthState, AuthorizationCode, ClientRegistration, PendingAuthorization,
    DEFAULT_SCOPES, DEFAULT_SCOPE,
};

const OPENAPI_SPEC: &str = include_str!("../../../docs/openapi.yaml");
type ResponseResult<T> = std::result::Result<T, Box<Response>>;

pub struct SessionInfo {
    pub tx: mpsc::UnboundedSender<Event>,
    pub profile: Option<Arc<ClientProfile>>,
    pub project: Option<String>,
    pub allowed_servers: Option<Arc<HashSet<String>>>,
    pub endpoint: String,
    pub params: HashMap<String, String>,
    pub last_request_ms: u64,
    pub protocol_version: Option<String>,
}

pub struct HttpClientInfo {
    pub id: String,
    pub endpoint: String,
    pub params: HashMap<String, String>,
    pub profile: Option<String>,
    pub project: Option<String>,
    pub last_request_ms: u64,
}

pub struct HttpContext {
    pub router: Arc<Router>,
    pub sessions: RwLock<HashMap<String, SessionInfo>>,
    pub http_clients: RwLock<HashMap<String, HttpClientInfo>>,
    pub auth_state: Arc<AuthState>,
    pub metrics: Arc<MetricsRegistry>,
    pub(crate) rate_limiter: Option<Arc<RateLimiter>>,
}

pub struct HttpTransport {
    addr: String,
}

struct RateLimitEntry {
    window_start: Instant,
    count: u64,
}

pub(crate) struct RateLimiter {
    limit_per_minute: u64,
    entries: Mutex<HashMap<String, RateLimitEntry>>,
}

/// Time after which stale rate limit entries are cleaned up (5 minutes)
const RATE_LIMIT_ENTRY_TTL_SECS: u64 = 300;
/// Interval for running the rate limiter cleanup task (1 minute)
const RATE_LIMIT_CLEANUP_INTERVAL_SECS: u64 = 60;

impl RateLimiter {
    fn new(limit_per_minute: u64) -> Self {
        Self {
            limit_per_minute,
            entries: Mutex::new(HashMap::new()),
        }
    }

    async fn allow(&self, key: &str) -> bool {
        let now = Instant::now();
        let mut entries = self.entries.lock().await;
        let entry = entries.entry(key.to_string()).or_insert(RateLimitEntry {
            window_start: now,
            count: 0,
        });

        if now.duration_since(entry.window_start).as_secs() >= 60 {
            entry.window_start = now;
            entry.count = 0;
        }

        if entry.count >= self.limit_per_minute {
            return false;
        }

        entry.count += 1;
        true
    }

    /// Removes entries that haven't been accessed for the specified duration.
    /// This prevents memory leaks from accumulating entries for unique IPs.
    async fn cleanup_stale(&self, max_age: Duration) {
        let now = Instant::now();
        let mut entries = self.entries.lock().await;
        let before_count = entries.len();
        entries.retain(|_, entry| now.duration_since(entry.window_start) < max_age);
        let removed = before_count - entries.len();
        if removed > 0 {
            debug!("Rate limiter cleanup: removed {} stale entries", removed);
        }
    }
}

/// Spawns a background task that periodically cleans up stale rate limiter entries.
fn spawn_rate_limiter_cleanup(rate_limiter: Arc<RateLimiter>) {
    tokio::spawn(async move {
        let cleanup_interval = Duration::from_secs(RATE_LIMIT_CLEANUP_INTERVAL_SECS);
        let max_entry_age = Duration::from_secs(RATE_LIMIT_ENTRY_TTL_SECS);

        loop {
            tokio::time::sleep(cleanup_interval).await;
            rate_limiter.cleanup_stale(max_entry_age).await;
        }
    });
}

struct SessionContext {
    profile: Option<Arc<ClientProfile>>,
    project: Option<String>,
    allowed_servers: Option<Arc<HashSet<String>>>,
}

pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn sanitize_params(params: &HashMap<String, String>) -> HashMap<String, String> {
    params
        .iter()
        .filter_map(|(key, value)| {
            let trimmed = value.trim();
            if trimmed.is_empty() || key == "token" {
                None
            } else {
                Some((key.clone(), trimmed.to_string()))
            }
        })
        .collect()
}

const AUTH_CODE_TTL_MS: u64 = 10 * 60 * 1000;
const ACCESS_TOKEN_TTL_MS: u64 = 60 * 60 * 1000;
const CONSENT_TTL_MS: u64 = 10 * 60 * 1000;

fn default_profile_name(config: &mcp_director_config::schema::Config) -> Option<String> {
    if config.profiles.contains_key("default") {
        Some("default".to_string())
    } else if config.profiles.len() == 1 {
        config.profiles.keys().next().cloned()
    } else {
        None
    }
}

fn header_first_value(value: &HeaderValue) -> Option<&str> {
    value.to_str().ok().map(|val| val.split(',').next().unwrap_or(val).trim())
}

fn forwarded_param(headers: &HeaderMap, key: &str) -> Option<String> {
    let forwarded = headers.get("forwarded")?;
    let forwarded = forwarded.to_str().ok()?;
    for segment in forwarded.split(',') {
        for part in segment.split(';') {
            let part = part.trim();
            if let Some(value) = part.strip_prefix(key) {
                let value = value.trim_start_matches('=').trim_matches('"');
                if !value.is_empty() {
                    return Some(value.to_string());
                }
            }
        }
    }
    None
}

fn client_ip(headers: &HeaderMap) -> String {
    headers
        .get("x-forwarded-for")
        .and_then(header_first_value)
        .map(|value| value.to_string())
        .or_else(|| forwarded_param(headers, "for"))
        .unwrap_or_else(|| "unknown".to_string())
}

async fn enforce_rate_limit(context: &HttpContext, headers: &HeaderMap) -> ResponseResult<()> {
    if let Some(rate_limiter) = &context.rate_limiter {
        let key = client_ip(headers);
        if !rate_limiter.allow(&key).await {
            return Err(Box::new(
                (
                    StatusCode::TOO_MANY_REQUESTS,
                    Json(json!({
                        "status": "error",
                        "message": "Rate limit exceeded"
                    })),
                )
                    .into_response(),
            ));
        }
    }
    Ok(())
}

fn base_url(context: &HttpContext, headers: &HeaderMap) -> String {
    let proto = headers
        .get("x-forwarded-proto")
        .and_then(header_first_value)
        .map(|value| value.to_string())
        .or_else(|| forwarded_param(headers, "proto"))
        .unwrap_or_else(|| "http".to_string());

    let host = headers
        .get("x-forwarded-host")
        .and_then(header_first_value)
        .map(|value| value.to_string())
        .or_else(|| forwarded_param(headers, "host"))
        .or_else(|| {
            headers
                .get(header::HOST)
                .and_then(header_first_value)
                .map(|value| value.to_string())
        })
        .or_else(|| {
            context.router.get_config().map(|config| {
                format!("{}:{}", config.settings.http.host, config.settings.http.port)
            })
        })
        .unwrap_or_else(|| "127.0.0.1:3000".to_string());

    format!("{}://{}", proto, host)
}

fn canonical_resource(base_url: &str, path: Option<&str>) -> String {
    let base = base_url.trim_end_matches('/');
    match path {
        Some(path) if !path.trim().is_empty() => {
            format!("{}/{}", base, path.trim_start_matches('/'))
        }
        _ => format!("{}/mcp", base),
    }
}

fn resource_metadata_url_for_endpoint(base_url: &str, endpoint_path: &str) -> String {
    let base = base_url.trim_end_matches('/');
    let path = endpoint_path.trim_start_matches('/');
    format!("{}/.well-known/oauth-protected-resource/{}", base, path)
}

fn default_resource_metadata_url(context: &HttpContext, headers: &HeaderMap) -> String {
    let base = base_url(context, headers);
    resource_metadata_url_for_endpoint(&base, "mcp")
}

fn www_authenticate_value(context: &HttpContext, headers: &HeaderMap) -> Option<HeaderValue> {
    let resource_metadata = default_resource_metadata_url(context, headers);
    let value = format!(
        "Bearer resource_metadata=\"{}\", scope=\"{}\"",
        resource_metadata, DEFAULT_SCOPE
    );
    HeaderValue::from_str(&value).ok()
}

pub(crate) fn insert_www_authenticate(
    response_headers: &mut HeaderMap,
    context: &HttpContext,
    request_headers: &HeaderMap,
) {
    if let Some(value) = www_authenticate_value(context, request_headers) {
        response_headers.insert(header::WWW_AUTHENTICATE, value);
    }
}

fn sse_error_response(
    context: &HttpContext,
    request_headers: &HeaderMap,
    status: StatusCode,
    message: String,
) -> Response {
    let mut response = (status, message).into_response();
    if status == StatusCode::UNAUTHORIZED {
        insert_www_authenticate(response.headers_mut(), context, request_headers);
    }
    response
}

fn parse_cors_methods(methods: &[String]) -> Vec<Method> {
    let mut parsed = Vec::new();
    for method in methods {
        match Method::from_bytes(method.as_bytes()) {
            Ok(value) => parsed.push(value),
            Err(_) => warn!("Ignoring invalid CORS method: {}", method),
        }
    }
    parsed
}

fn parse_cors_headers(headers: &[String]) -> Vec<HeaderName> {
    let mut parsed = Vec::new();
    for header in headers {
        match HeaderName::from_bytes(header.as_bytes()) {
            Ok(value) => parsed.push(value),
            Err(_) => warn!("Ignoring invalid CORS header: {}", header),
        }
    }
    parsed
}

fn build_cors_layer(config: Option<&Config>) -> Option<CorsLayer> {
    let settings = config.map(|config| &config.settings.http)?;

    let methods = parse_cors_methods(&settings.allowed_methods);
    let headers = parse_cors_headers(&settings.allowed_headers);

    let mut layer = if settings.allowed_origins.is_empty() {
        CorsLayer::new().allow_origin(Any)
    } else {
        let origins: Vec<HeaderValue> = settings
            .allowed_origins
            .iter()
            .filter_map(|origin| match HeaderValue::from_str(origin) {
                Ok(value) => Some(value),
                Err(_) => {
                    warn!("Ignoring invalid CORS origin: {}", origin);
                    None
                }
            })
            .collect();
        if origins.is_empty() {
            warn!("CORS origins are configured but none are valid; falling back to none");
            return None;
        }
        CorsLayer::new()
            .allow_origin(AllowOrigin::list(origins))
            .allow_credentials(true)
    };

    if !methods.is_empty() {
        layer = layer.allow_methods(AllowMethods::list(methods));
    }

    if !headers.is_empty() {
        layer = layer.allow_headers(AllowHeaders::list(headers));
    }

    Some(layer)
}

fn origin_allowed(origin: &str, allowed: &[String]) -> bool {
    if allowed.is_empty() {
        return true;
    }
    allowed.iter().any(|allowed| {
        origin == allowed || origin.ends_with(&format!(".{}", allowed))
    })
}

fn validate_origin(context: &HttpContext, headers: &HeaderMap) -> ResponseResult<()> {
    let config = context.router.get_config();
    let allowed = config
        .as_ref()
        .map(|config| config.settings.http.allowed_origins.as_slice())
        .unwrap_or(&[]);
    if let Some(origin) = headers.get(header::ORIGIN) {
        let origin_str = match origin.to_str() {
            Ok(value) => value,
            Err(_) => {
                return Err(Box::new(jsonrpc_error_response(
                    StatusCode::FORBIDDEN,
                    Value::Null,
                    -32600,
                    "Invalid Origin header".to_string(),
                )));
            }
        };
        if !origin_allowed(origin_str, allowed) {
            return Err(Box::new(jsonrpc_error_response(
                StatusCode::FORBIDDEN,
                Value::Null,
                -32600,
                "Invalid Origin header".to_string(),
            )));
        }
    }
    Ok(())
}

fn normalize_resource(resource: &str) -> String {
    resource.trim_end_matches('/').to_ascii_lowercase()
}

fn resource_allowed(resource: &str, base_url: &str) -> bool {
    let resource = normalize_resource(resource);
    let base = normalize_resource(base_url);
    resource == base || resource == format!("{}/mcp", base)
}

fn hash_token_id(token: &str) -> String {
    let digest = Sha256::digest(token.as_bytes());
    let mut value = String::with_capacity(24);
    for byte in digest.iter().take(12) {
        value.push_str(&format!("{:02x}", byte));
    }
    value
}

fn http_client_id(
    params: &HashMap<String, String>,
    headers: &HeaderMap,
    profile: Option<&str>,
) -> String {
    if let Some(token) = extract_bearer_token(headers) {
        return format!("http-bearer-{}", hash_token_id(&token));
    }
    if let Some(token) = params
        .get("token")
        .map(|token| token.trim())
        .filter(|token| !token.is_empty())
    {
        return format!("http-token-{}", hash_token_id(token));
    }
    if let Some(profile) = profile {
        return format!("http-profile-{}", profile);
    }
    "http-anonymous".to_string()
}

async fn record_http_client(
    context: &HttpContext,
    params: &HashMap<String, String>,
    headers: &HeaderMap,
    session_context: &SessionContext,
) {
    let now = now_ms();
    let profile_name = session_context
        .profile
        .as_ref()
        .map(|profile| profile.name.clone());
    let profile_ref = profile_name.as_deref();
    let client_id = http_client_id(params, headers, profile_ref);
    let sanitized_params = sanitize_params(params);
    let mut clients = context.http_clients.write().await;
    let entry = clients.entry(client_id.clone()).or_insert_with(|| HttpClientInfo {
        id: client_id.clone(),
        endpoint: "/mcp".to_string(),
        params: sanitized_params.clone(),
        profile: profile_name.clone(),
        project: session_context.project.clone(),
        last_request_ms: now,
    });
    entry.last_request_ms = now;
    entry.params = sanitized_params;
    entry.profile = profile_name;
    entry.project = session_context.project.clone();
}

async fn request_id_middleware(request: Request<axum::body::Body>, next: Next) -> Response {
    let request_id = Uuid::new_v4().to_string();
    let span = tracing::info_span!(
        "http_request",
        request_id = %request_id,
        method = %request.method(),
        path = %request.uri().path()
    );
    let mut response = next.run(request).instrument(span).await;
    if let Ok(value) = HeaderValue::from_str(&request_id) {
        response.headers_mut().insert("x-request-id", value);
    }
    response
}

fn build_notification_message(notification: &Notification) -> Option<(Option<String>, Value)> {
    match notification {
        Notification::ToolsListChanged => Some((None, json!({
            "jsonrpc": "2.0",
            "method": "notifications/tools/list_changed"
        }))),
        Notification::ResourcesListChanged => Some((None, json!({
            "jsonrpc": "2.0",
            "method": "notifications/resources/list_changed"
        }))),
        Notification::PromptsListChanged => Some((None, json!({
            "jsonrpc": "2.0",
            "method": "notifications/prompts/list_changed"
        }))),
        Notification::ResourceUpdated { uri } => Some((None, json!({
            "jsonrpc": "2.0",
            "method": "notifications/resources/updated",
            "params": { "uri": uri }
        }))),
        Notification::Progress {
            session_id,
            progress_token,
            progress,
            total,
        } => Some((Some(session_id.clone()), json!({
            "jsonrpc": "2.0",
            "method": "notifications/progress",
            "params": {
                "progressToken": progress_token,
                "progress": progress,
                "total": total
            }
        }))),
        Notification::LoggingMessage { level, logger, data } => Some((None, json!({
            "jsonrpc": "2.0",
            "method": "notifications/message",
            "params": {
                "level": level,
                "logger": logger,
                "data": data
            }
        }))),
        Notification::JsonRpc { session_id, message } => {
            Some((session_id.clone(), message.clone()))
        }
        Notification::BackendRequest { .. } => None,
    }
}

fn spawn_notification_dispatcher(context: Arc<HttpContext>) {
    let mut rx = context.router.notifications().subscribe();
    tokio::spawn(async move {
        loop {
            let notification = match rx.recv().await {
                Ok(notification) => notification,
                Err(_) => break,
            };

            if let Notification::BackendRequest { backend_name } = &notification {
                context.metrics.increment_backend_requests(backend_name);
                continue;
            }

            let (target_session, message) = match build_notification_message(&notification) {
                Some(payload) => payload,
                None => continue,
            };

            if let Some(session_id) = target_session {
                send_to_session(&context, &session_id, message).await;
                continue;
            }

            if let Notification::ResourceUpdated { uri } = &notification {
                let subscribers = context.router.subscribers_for_resource(uri);
                for session_id in subscribers {
                    send_to_session(&context, &session_id, message.clone()).await;
                }
                continue;
            }

            let session_ids = {
                let sessions = context.sessions.read().await;
                sessions.keys().cloned().collect::<Vec<_>>()
            };
            for session_id in session_ids {
                send_to_session(&context, &session_id, message.clone()).await;
            }
        }
    });
}

async fn send_to_session(context: &Arc<HttpContext>, session_id: &str, message: Value) {
    let tx = {
        let sessions = context.sessions.read().await;
        sessions.get(session_id).map(|session| session.tx.clone())
    };

    if let Some(tx) = tx {
        let event = Event::default().json_data(message).unwrap_or_else(|_| {
            Event::default().data("{\"jsonrpc\":\"2.0\",\"method\":\"notifications/error\"}")
        });
        if tx.send(event).is_err() {
            let mut sessions = context.sessions.write().await;
            sessions.remove(session_id);
            context.router.unregister_session(session_id);
            let session_count = sessions.len() as u64;
            context.metrics.set_active_sessions(session_count);
        }
    }
}

async fn graceful_shutdown(context: Arc<HttpContext>, timeout: Duration) {
    info!("Starting graceful shutdown");

    let session_ids = {
        let sessions = context.sessions.read().await;
        sessions.keys().cloned().collect::<Vec<_>>()
    };
    for session_id in session_ids {
        send_to_session(
            &context,
            &session_id,
            json!({
                "jsonrpc": "2.0",
                "method": "notifications/shutdown",
                "params": { "message": "Server is shutting down" }
            }),
        )
        .await;
    }

    let tracker = context.router.request_tracker();
    let deadline = Instant::now() + timeout;
    while !tracker.is_empty() && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    for request_key in tracker.list_keys() {
        if let Some(active) = tracker.cancel(&request_key) {
            if let Some(backend) = context.router.get_backend(&active.backend_name) {
                let _ = backend
                    .cancel_request(active.request_id.as_str(), Some("Server shutdown"))
                    .await;
            }
        }
    }

    info!("Graceful shutdown complete");
}

impl HttpTransport {
    pub fn new(addr: &str) -> Self {
        Self {
            addr: addr.to_string(),
        }
    }

    pub async fn run(
        &self,
        router: Arc<Router>,
        fallback_router: Option<AxumRouter>,
    ) -> Result<()> {
        let config = router.get_config();
        let metrics = Arc::new(MetricsRegistry::new());
        let rate_limiter = config
            .as_ref()
            .and_then(|config| config.settings.http.rate_limit.as_ref())
            .map(|settings| Arc::new(RateLimiter::new(settings.requests_per_minute)));

        // Spawn cleanup task for rate limiter if it's configured
        if let Some(ref limiter) = rate_limiter {
            spawn_rate_limiter_cleanup(limiter.clone());
        }

        let context = Arc::new(HttpContext {
            router,
            sessions: RwLock::new(HashMap::new()),
            http_clients: RwLock::new(HashMap::new()),
            auth_state: Arc::new(AuthState::new()),
            metrics: metrics.clone(),
            rate_limiter,
        });

        spawn_notification_dispatcher(context.clone());
        spawn_client_cleanup(context.clone());

        let mut app = AxumRouter::new()
            .route("/sse", get(sse_handler))
            .route("/mcp", post(mcp_post_handler).get(mcp_get_handler))
            .route("/authorize", get(authorize_get).post(authorize_post))
            .route("/token", post(token_handler))
            .route("/register", post(register_handler))
            .route("/metrics", get(metrics_handler))
            .route("/health", get(health_handler))
            .route("/api-docs", get(openapi_handler))
            .route(
                "/.well-known/oauth-protected-resource",
                get(protected_resource_metadata),
            )
            .route(
                "/.well-known/oauth-protected-resource/{*path}",
                get(protected_resource_metadata_with_path),
            )
            .route(
                "/.well-known/oauth-authorization-server",
                get(authorization_server_metadata),
            )
            .route(
                "/.well-known/openid-configuration",
                get(openid_configuration),
            )
            .nest("/api", create_api_router(context.clone()))
            .with_state(context.clone())
            .layer(from_fn(request_id_middleware));

        if let Some(cors_layer) = build_cors_layer(config.as_ref()) {
            app = app.layer(cors_layer);
        }

        if let Some(max_body_bytes) = config
            .as_ref()
            .map(|config| config.settings.http.max_body_bytes)
        {
            app = app.layer(RequestBodyLimitLayer::new(max_body_bytes));
        }

        if let Some(fallback) = fallback_router {
            app = app.merge(fallback);
        }

        info!("HTTP transport listening on {}", self.addr);
        let listener = tokio::net::TcpListener::bind(&self.addr).await?;
        let shutdown_context = context;
        let shutdown = async move {
            let _ = tokio::signal::ctrl_c().await;
            graceful_shutdown(shutdown_context, Duration::from_secs(5)).await;
        };
        axum::serve(listener, app)
            .with_graceful_shutdown(shutdown)
            .await?;

        Ok(())
    }
}

#[derive(Deserialize)]
struct RegistrationRequest {
    client_id: Option<String>,
    redirect_uris: Vec<String>,
    client_name: Option<String>,
    grant_types: Option<Vec<String>>,
    response_types: Option<Vec<String>>,
    token_endpoint_auth_method: Option<String>,
}

#[derive(Deserialize)]
struct AuthorizeQuery {
    response_type: String,
    client_id: String,
    redirect_uri: Option<String>,
    scope: Option<String>,
    state: Option<String>,
    code_challenge: Option<String>,
    code_challenge_method: Option<String>,
    resource: Option<String>,
}

#[derive(Deserialize)]
struct AuthorizeDecision {
    consent_id: String,
    decision: String,
}

#[derive(Deserialize)]
struct TokenRequest {
    grant_type: String,
    code: Option<String>,
    redirect_uri: Option<String>,
    client_id: Option<String>,
    code_verifier: Option<String>,
    resource: Option<String>,
}

fn oauth_error_response(status: StatusCode, error: &str, description: &str) -> Response {
    let payload = json!({
        "error": error,
        "error_description": description
    });
    (status, Json(payload)).into_response()
}

fn escape_html(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn authorize_page(
    client_label: &str,
    redirect_uri: &str,
    scope: &str,
    resource: &str,
    consent_id: &str,
) -> Html<String> {
    let client_label = escape_html(client_label);
    let redirect_uri = escape_html(redirect_uri);
    let scope = escape_html(scope);
    let resource = escape_html(resource);
    let consent_id = escape_html(consent_id);
    Html(format!(
        "<!DOCTYPE html>\
         <html lang=\"en\">\
         <head>\
           <meta charset=\"utf-8\" />\
           <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\" />\
           <title>Authorize MCP Director</title>\
           <style>\
             body {{ font-family: \"Space Grotesk\", \"Sora\", \"Segoe UI\", sans-serif; background: radial-gradient(1200px circle at 10% 10%, #e2e8f0 0%, #f8fafc 35%, #dbeafe 100%); color: #0f172a; display: flex; min-height: 100vh; align-items: center; justify-content: center; margin: 0; }}\
             .card {{ background: #ffffff; padding: 32px; border-radius: 16px; width: min(560px, 92vw); box-shadow: 0 24px 60px rgba(15, 23, 42, 0.18); }}\
             h1 {{ font-size: 22px; margin: 0 0 12px; }}\
             p {{ margin: 8px 0; line-height: 1.5; color: #475569; }}\
             .meta {{ margin: 16px 0; padding: 12px; border-radius: 12px; background: #f1f5f9; font-size: 13px; }}\
             .meta span {{ display: block; color: #64748b; margin-bottom: 4px; }}\
             .actions {{ display: flex; gap: 12px; margin-top: 24px; }}\
             button {{ border: none; padding: 10px 18px; border-radius: 10px; font-weight: 600; cursor: pointer; }}\
             .approve {{ background: #2563eb; color: #f8fafc; }}\
             .deny {{ background: transparent; color: #1f2937; border: 1px solid #94a3b8; }}\
           </style>\
         </head>\
         <body>\
           <div class=\"card\">\
             <h1>Authorize MCP Director</h1>\
             <p><strong>{}</strong> is requesting access.</p>\
             <div class=\"meta\">\
               <span>Redirect URI</span>\
               <div>{}</div>\
             </div>\
             <div class=\"meta\">\
               <span>Requested scope</span>\
               <div>{}</div>\
             </div>\
             <div class=\"meta\">\
               <span>Resource</span>\
               <div>{}</div>\
             </div>\
             <form method=\"post\" action=\"/authorize\">\
               <input type=\"hidden\" name=\"consent_id\" value=\"{}\" />\
               <div class=\"actions\">\
                 <button class=\"approve\" type=\"submit\" name=\"decision\" value=\"approve\">Allow</button>\
                 <button class=\"deny\" type=\"submit\" name=\"decision\" value=\"deny\">Deny</button>\
               </div>\
             </form>\
           </div>\
         </body>\
         </html>",
        client_label, redirect_uri, scope, resource, consent_id
    ))
}

fn encode_query_value(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                encoded.push(byte as char);
            }
            _ => encoded.push_str(&format!("%{:02X}", byte)),
        }
    }
    encoded
}

fn jsonrpc_error_response(status: StatusCode, id: Value, code: i64, message: String) -> Response {
    let mut response = Json(json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message
        }
    }))
    .into_response();
    *response.status_mut() = status;
    response
}

async fn mcp_get_handler(
    State(context): State<Arc<HttpContext>>,
    Query(params): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    if let Err(response) = validate_origin(&context, &headers) {
        return *response;
    }
    if let Err(response) = enforce_rate_limit(&context, &headers).await {
        return *response;
    }
    debug!(
        "MCP GET request headers: {:?} params: {:?}",
        headers, params
    );
    let mut response = Json(json!({
        "status": "error",
        "message": "GET is not supported on this MCP endpoint. Use POST or /sse."
    }))
    .into_response();
    *response.status_mut() = StatusCode::METHOD_NOT_ALLOWED;
    response.headers_mut().insert(
        header::ALLOW,
        HeaderValue::from_static("POST, OPTIONS"),
    );
    response
}

async fn metrics_handler(
    State(context): State<Arc<HttpContext>>,
    headers: HeaderMap,
) -> Response {
    if let Err(response) = validate_origin(&context, &headers) {
        return *response;
    }
    if let Err(response) = enforce_rate_limit(&context, &headers).await {
        return *response;
    }
    let body = context.metrics.render();
    Response::builder()
        .status(StatusCode::OK)
        .header("Content-Type", "text/plain; version=0.0.4")
        .body(body.into())
        .unwrap()
}

async fn health_handler(
    State(context): State<Arc<HttpContext>>,
    headers: HeaderMap,
) -> Response {
    if let Err(response) = validate_origin(&context, &headers) {
        return *response;
    }
    if let Err(response) = enforce_rate_limit(&context, &headers).await {
        return *response;
    }
    let mut backends = serde_json::Map::new();
    let mut all_healthy = true;

    for backend_name in context.router.list_backends() {
        let status = match context.router.get_backend_status(&backend_name).await {
            Ok(status) => status
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("unhealthy")
                .to_string(),
            Err(_) => "unhealthy".to_string(),
        };
        if status != "healthy" {
            all_healthy = false;
        }
        backends.insert(backend_name, json!(status));
    }

    let database_status = match context.router.analytics_health().await {
        Some(true) => "healthy",
        Some(false) => {
            all_healthy = false;
            "unhealthy"
        }
        None => "disabled",
    };

    let body = json!({
        "status": if all_healthy { "healthy" } else { "unhealthy" },
        "backends": backends,
        "database": database_status
    });

    let status_code = if all_healthy {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (status_code, Json(body)).into_response()
}

async fn openapi_handler(
    State(context): State<Arc<HttpContext>>,
    headers: HeaderMap,
) -> Response {
    if let Err(response) = validate_origin(&context, &headers) {
        return *response;
    }
    if let Err(response) = enforce_rate_limit(&context, &headers).await {
        return *response;
    }
    Response::builder()
        .status(StatusCode::OK)
        .header("Content-Type", "application/yaml")
        .body(OPENAPI_SPEC.into())
        .unwrap()
}

fn append_query_param(mut base: String, key: &str, value: &str) -> String {
    let separator = if base.contains('?') { '&' } else { '?' };
    base.push(separator);
    base.push_str(key);
    base.push('=');
    base.push_str(&encode_query_value(value));
    base
}

async fn protected_resource_metadata(
    State(context): State<Arc<HttpContext>>,
    headers: HeaderMap,
) -> Response {
    if let Err(response) = validate_origin(&context, &headers) {
        return *response;
    }
    if let Err(response) = enforce_rate_limit(&context, &headers).await {
        return *response;
    }
    let base = base_url(&context, &headers);
    let resource = canonical_resource(&base, None);
    let scopes: Vec<&str> = DEFAULT_SCOPES.to_vec();
    let payload = json!({
        "resource": resource,
        "authorization_servers": [base],
        "scopes_supported": scopes
    });
    Json(payload).into_response()
}

async fn protected_resource_metadata_with_path(
    State(context): State<Arc<HttpContext>>,
    Path(path): Path<String>,
    headers: HeaderMap,
) -> Response {
    if let Err(response) = validate_origin(&context, &headers) {
        return *response;
    }
    if let Err(response) = enforce_rate_limit(&context, &headers).await {
        return *response;
    }
    let base = base_url(&context, &headers);
    let resource = canonical_resource(&base, Some(&path));
    let scopes: Vec<&str> = DEFAULT_SCOPES.to_vec();
    let payload = json!({
        "resource": resource,
        "authorization_servers": [base],
        "scopes_supported": scopes
    });
    Json(payload).into_response()
}

async fn authorization_server_metadata(
    State(context): State<Arc<HttpContext>>,
    headers: HeaderMap,
) -> Response {
    if let Err(response) = validate_origin(&context, &headers) {
        return *response;
    }
    if let Err(response) = enforce_rate_limit(&context, &headers).await {
        return *response;
    }
    let base = base_url(&context, &headers);
    let issuer = base.clone();
    let authorization_endpoint = format!("{}/authorize", base);
    let token_endpoint = format!("{}/token", base);
    let registration_endpoint = format!("{}/register", base);
    let scopes: Vec<&str> = DEFAULT_SCOPES.to_vec();
    let payload = json!({
        "issuer": issuer,
        "authorization_endpoint": authorization_endpoint,
        "token_endpoint": token_endpoint,
        "registration_endpoint": registration_endpoint,
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code"],
        "token_endpoint_auth_methods_supported": ["none"],
        "code_challenge_methods_supported": ["S256"],
        "scopes_supported": scopes
    });
    Json(payload).into_response()
}

async fn openid_configuration(
    State(context): State<Arc<HttpContext>>,
    headers: HeaderMap,
) -> Response {
    if let Err(response) = validate_origin(&context, &headers) {
        return *response;
    }
    if let Err(response) = enforce_rate_limit(&context, &headers).await {
        return *response;
    }
    let base = base_url(&context, &headers);
    let issuer = base.clone();
    let authorization_endpoint = format!("{}/authorize", base);
    let token_endpoint = format!("{}/token", base);
    let registration_endpoint = format!("{}/register", base);
    let payload = json!({
        "issuer": issuer,
        "authorization_endpoint": authorization_endpoint,
        "token_endpoint": token_endpoint,
        "registration_endpoint": registration_endpoint,
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["none"]
    });
    Json(payload).into_response()
}

async fn register_handler(
    State(context): State<Arc<HttpContext>>,
    headers: HeaderMap,
    Json(payload): Json<RegistrationRequest>,
) -> Response {
    if let Err(response) = validate_origin(&context, &headers) {
        return *response;
    }
    if let Err(response) = enforce_rate_limit(&context, &headers).await {
        return *response;
    }
    let mut payload = payload;
    if let Some(client_id) = payload
        .client_id
        .as_deref()
        .filter(|id| id.starts_with("http"))
    {
        match crate::auth::fetch_client_metadata(client_id).await {
            Ok(metadata) => {
                payload.redirect_uris = metadata.redirect_uris;
                payload.client_name = metadata.client_name;
                payload.grant_types = metadata.grant_types;
                payload.response_types = metadata.response_types;
                payload.token_endpoint_auth_method = metadata.token_endpoint_auth_method;
            }
            Err(err) => {
                return oauth_error_response(
                    StatusCode::BAD_REQUEST,
                    "invalid_client_metadata",
                    &err,
                );
            }
        }
    }

    if payload.redirect_uris.is_empty() {
        return oauth_error_response(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "redirect_uris is required",
        );
    }
    if let Some(grant_types) = payload.grant_types.as_ref() {
        if !grant_types.iter().any(|grant| grant == "authorization_code") {
            return oauth_error_response(
                StatusCode::BAD_REQUEST,
                "invalid_client_metadata",
                "grant_types must include authorization_code",
            );
        }
    }
    if let Some(response_types) = payload.response_types.as_ref() {
        if !response_types.iter().any(|response| response == "code") {
            return oauth_error_response(
                StatusCode::BAD_REQUEST,
                "invalid_client_metadata",
                "response_types must include code",
            );
        }
    }
    if let Some(method) = payload.token_endpoint_auth_method.as_deref() {
        if method != "none" {
            return oauth_error_response(
                StatusCode::BAD_REQUEST,
                "invalid_client_metadata",
                "token_endpoint_auth_method must be none",
            );
        }
    }

    let client_id = payload
        .client_id
        .clone()
        .filter(|id| id.starts_with("http"))
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    let client = ClientRegistration {
        client_id: client_id.clone(),
        redirect_uris: payload.redirect_uris.clone(),
        client_name: payload.client_name.clone(),
        created_at: now_ms(),
    };
    context.auth_state.register_client(client).await;

    let response = json!({
        "client_id": client_id,
        "client_id_issued_at": now_ms() / 1000,
        "client_name": payload.client_name,
        "redirect_uris": payload.redirect_uris,
        "grant_types": payload.grant_types.unwrap_or_else(|| vec!["authorization_code".to_string()]),
        "response_types": payload.response_types.unwrap_or_else(|| vec!["code".to_string()]),
        "token_endpoint_auth_method": "none"
    });

    (StatusCode::CREATED, Json(response)).into_response()
}

async fn authorize_get(
    State(context): State<Arc<HttpContext>>,
    Query(query): Query<AuthorizeQuery>,
    headers: HeaderMap,
) -> Response {
    if let Err(response) = validate_origin(&context, &headers) {
        return *response;
    }
    if let Err(response) = enforce_rate_limit(&context, &headers).await {
        return *response;
    }
    if query.response_type != "code" {
        return oauth_error_response(
            StatusCode::BAD_REQUEST,
            "unsupported_response_type",
            "response_type must be code",
        );
    }

    let client = match context.auth_state.get_client(&query.client_id).await {
        Some(client) => client,
        None => {
            return oauth_error_response(
                StatusCode::BAD_REQUEST,
                "invalid_client",
                "client_id is not registered",
            );
        }
    };

    let redirect_uri = query.redirect_uri.clone().or_else(|| {
        if client.redirect_uris.len() == 1 {
            client.redirect_uris.first().cloned()
        } else {
            None
        }
    });
    let redirect_uri = match redirect_uri {
        Some(uri) => uri,
        None => {
            return oauth_error_response(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "redirect_uri is required",
            );
        }
    };
    if !client.redirect_uris.iter().any(|uri| uri == &redirect_uri) {
        return oauth_error_response(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "redirect_uri is not registered",
        );
    }

    let code_challenge = match query.code_challenge {
        Some(value) => value,
        None => {
            return oauth_error_response(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "code_challenge is required",
            );
        }
    };
    let code_challenge_method = match query.code_challenge_method {
        Some(value) if value == "S256" => value,
        _ => {
            return oauth_error_response(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "code_challenge_method must be S256",
            );
        }
    };

    let resource = match query.resource {
        Some(value) => value,
        None => {
            return oauth_error_response(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "resource is required",
            );
        }
    };
    let base = base_url(&context, &headers);
    if !resource_allowed(&resource, &base) {
        return oauth_error_response(
            StatusCode::BAD_REQUEST,
            "invalid_target",
            "resource does not match this server",
        );
    }

    let scope = query.scope.unwrap_or_else(|| DEFAULT_SCOPE.to_string());
    let consent_id = Uuid::new_v4().to_string();
    let pending = PendingAuthorization {
        client_id: client.client_id.clone(),
        redirect_uri: redirect_uri.clone(),
        state: query.state.clone(),
        scope: scope.clone(),
        resource: resource.clone(),
        code_challenge,
        code_challenge_method,
        expires_at: now_ms().saturating_add(CONSENT_TTL_MS),
    };
    context
        .auth_state
        .store_pending(consent_id.clone(), pending)
        .await;

    let client_label = client.client_name.unwrap_or(client.client_id);
    authorize_page(
        &client_label,
        &redirect_uri,
        &scope,
        &resource,
        &consent_id,
    )
    .into_response()
}

async fn authorize_post(
    State(context): State<Arc<HttpContext>>,
    headers: HeaderMap,
    Form(form): Form<AuthorizeDecision>,
) -> Response {
    if let Err(response) = validate_origin(&context, &headers) {
        return *response;
    }
    if let Err(response) = enforce_rate_limit(&context, &headers).await {
        return *response;
    }
    let pending = match context
        .auth_state
        .take_pending(&form.consent_id, now_ms())
        .await
    {
        Some(pending) => pending,
        None => {
            return oauth_error_response(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "authorization request expired",
            );
        }
    };

    let PendingAuthorization {
        client_id,
        redirect_uri,
        state,
        scope,
        resource,
        code_challenge,
        code_challenge_method,
        ..
    } = pending;

    if form.decision != "approve" {
        let mut redirect = append_query_param(redirect_uri.clone(), "error", "access_denied");
        if let Some(state) = state.clone() {
            redirect = append_query_param(redirect, "state", &state);
        }
        return Redirect::temporary(&redirect).into_response();
    }

    let code = Uuid::new_v4().to_string();
    let entry = AuthorizationCode {
        client_id,
        redirect_uri: redirect_uri.clone(),
        scope: scope.clone(),
        resource: resource.clone(),
        code_challenge,
        code_challenge_method,
        expires_at: now_ms().saturating_add(AUTH_CODE_TTL_MS),
    };
    context.auth_state.store_code(code.clone(), entry).await;

    let mut redirect = append_query_param(redirect_uri, "code", &code);
    if let Some(state) = state {
        redirect = append_query_param(redirect, "state", &state);
    }
    Redirect::temporary(&redirect).into_response()
}

async fn token_handler(
    State(context): State<Arc<HttpContext>>,
    headers: HeaderMap,
    Form(form): Form<TokenRequest>,
) -> Response {
    if let Err(response) = validate_origin(&context, &headers) {
        return *response;
    }
    if let Err(response) = enforce_rate_limit(&context, &headers).await {
        return *response;
    }
    if form.grant_type != "authorization_code" {
        return oauth_error_response(
            StatusCode::BAD_REQUEST,
            "unsupported_grant_type",
            "grant_type must be authorization_code",
        );
    }

    let code = match form.code {
        Some(value) => value,
        None => {
            return oauth_error_response(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "code is required",
            );
        }
    };
    let client_id = match form.client_id {
        Some(value) => value,
        None => {
            return oauth_error_response(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "client_id is required",
            );
        }
    };
    let redirect_uri = match form.redirect_uri {
        Some(value) => value,
        None => {
            return oauth_error_response(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "redirect_uri is required",
            );
        }
    };
    let code_verifier = match form.code_verifier {
        Some(value) => value,
        None => {
            return oauth_error_response(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "code_verifier is required",
            );
        }
    };
    let resource = match form.resource {
        Some(value) => value,
        None => {
            return oauth_error_response(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "resource is required",
            );
        }
    };

    let entry = match context.auth_state.take_code(&code, now_ms()).await {
        Some(entry) => entry,
        None => {
            return oauth_error_response(
                StatusCode::BAD_REQUEST,
                "invalid_grant",
                "authorization code is invalid or expired",
            );
        }
    };

    if entry.client_id != client_id || entry.redirect_uri != redirect_uri {
        return oauth_error_response(
            StatusCode::BAD_REQUEST,
            "invalid_grant",
            "authorization code does not match client or redirect_uri",
        );
    }
    if entry.resource != resource {
        return oauth_error_response(
            StatusCode::BAD_REQUEST,
            "invalid_grant",
            "authorization code does not match resource",
        );
    }

    let base = base_url(&context, &headers);
    if !resource_allowed(&resource, &base) {
        return oauth_error_response(
            StatusCode::BAD_REQUEST,
            "invalid_target",
            "resource does not match this server",
        );
    }

    let verifier_hash = Sha256::digest(code_verifier.as_bytes());
    let computed_challenge = URL_SAFE_NO_PAD.encode(verifier_hash);
    if entry.code_challenge_method != "S256" || entry.code_challenge != computed_challenge {
        return oauth_error_response(
            StatusCode::BAD_REQUEST,
            "invalid_grant",
            "code_verifier does not match",
        );
    }

    let token = Uuid::new_v4().to_string();
    let expires_at = now_ms().saturating_add(ACCESS_TOKEN_TTL_MS);
    let scope = entry.scope.clone();
    let resource = entry.resource.clone();
    let access = AccessToken {
        client_id,
        scope: scope.clone(),
        resource,
        expires_at,
    };
    context.auth_state.store_token(token.clone(), access).await;

    let mut response = Json(json!({
        "access_token": token,
        "token_type": "Bearer",
        "expires_in": ACCESS_TOKEN_TTL_MS / 1000,
        "scope": scope
    }))
    .into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
        .headers_mut()
        .insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
    response
}

async fn sse_handler(
    State(context): State<Arc<HttpContext>>,
    Query(params): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> std::result::Result<
    Sse<impl Stream<Item = core::result::Result<Event, std::convert::Infallible>>>,
    Response,
> {
    validate_origin(&context, &headers).map_err(|response| *response)?;
    enforce_rate_limit(&context, &headers)
        .await
        .map_err(|response| *response)?;
    let _protocol_version =
        validate_protocol_version(&headers).map_err(|response| *response)?;

    let session_id = Uuid::new_v4().to_string();
    let (tx, rx) = mpsc::unbounded_channel();

    let session = match resolve_session_context(&context, &params, &headers).await {
        Ok(session) => session,
        Err((status, message)) => {
            return Err(sse_error_response(&context, &headers, status, message));
        }
    };
    let now_ms = now_ms();
    let sanitized_params = sanitize_params(&params);
    context.sessions.write().await.insert(
        session_id.clone(),
        SessionInfo {
            tx: tx.clone(),
            profile: session.profile.clone(),
            project: session.project.clone(),
            allowed_servers: session.allowed_servers.clone(),
            endpoint: "/sse".to_string(),
            params: sanitized_params,
            last_request_ms: now_ms,
            protocol_version: None,
        },
    );
    context.router.register_session(session_id.clone());
    let session_count = context.sessions.read().await.len() as u64;
    context.metrics.set_active_sessions(session_count);

    debug!(
        "New SSE session: {} with profile: {:?} project: {:?}",
        session_id,
        session.profile.as_ref().map(|p| p.name.as_str()),
        session.project.as_deref()
    );

    // Send endpoint for POST requests according to MCP specification
    let endpoint_event = Event::default()
        .event("endpoint")
        .data(format!("/mcp?sessionId={}", session_id));

    let _ = tx.send(endpoint_event);

    let stream = tokio_stream::wrappers::UnboundedReceiverStream::new(rx).map(Ok);

    Ok(Sse::new(stream))
}

async fn resolve_session_context(
    context: &HttpContext,
    params: &HashMap<String, String>,
    headers: &HeaderMap,
) -> std::result::Result<SessionContext, (StatusCode, String)> {
    let config = context.router.get_config();
    let auth_enabled = config
        .as_ref()
        .map(|config| config.settings.auth.enabled)
        .unwrap_or(false);

    let mut profile_name = params.get("profile").and_then(|name| {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    });
    if profile_name.is_none() {
        if let Some(config) = config.as_ref() {
            if auth_enabled {
                profile_name = default_profile_name(config);
            }
        }
    }
    if auth_enabled && profile_name.is_none() {
        return Err((StatusCode::UNAUTHORIZED, "Profile is required".to_string()));
    }

    let profile = if let Some(name) = profile_name.as_deref() {
        Some(
            context
                .router
                .get_profile(name)
                .ok_or_else(|| (StatusCode::NOT_FOUND, format!("Profile {} not found", name)))?,
        )
    } else {
        None
    };

    let bearer_token = extract_bearer_token(headers);
    let mut oauth_valid = false;
    if auth_enabled {
        if let Some(token) = bearer_token.as_deref() {
            if validate_access_token(context, token, headers).await.is_some() {
                oauth_valid = true;
            }
        }
    }

    if auth_enabled && !oauth_valid {
        if let Some(profile) = &profile {
            if profile
                .config
                .auth
                .as_ref()
                .map(|auth| auth.enabled)
                .unwrap_or(false)
            {
                let expected = profile
                    .config
                    .auth
                    .as_ref()
                    .and_then(|auth| auth.token.as_deref())
                    .unwrap_or("");
                let provided = params
                    .get("token")
                    .map(|token| token.trim().to_string())
                    .or_else(|| bearer_token.clone());
                // Use constant-time comparison to prevent timing attacks
                let is_valid = !expected.is_empty()
                    && provided
                        .as_deref()
                        .map(|token| {
                            bool::from(token.as_bytes().ct_eq(expected.as_bytes()))
                        })
                        .unwrap_or(false);
                if !is_valid {
                    return Err((
                        StatusCode::UNAUTHORIZED,
                        "Invalid profile token".to_string(),
                    ));
                }
            }
        }
    }

    let project_name = params.get("project").and_then(|name| {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    });

    if let Some(profile) = &profile {
        if project_name.is_none() && !profile.config.allow_all_servers {
            return Err((
                StatusCode::FORBIDDEN,
                "Profile requires a project selection".to_string(),
            ));
        }
        if let Some(project_name) = project_name.as_deref() {
            if !profile.config.allow_all_servers
                && !profile
                    .config
                    .allowed_projects
                    .iter()
                    .any(|project| project == project_name)
            {
                return Err((
                    StatusCode::FORBIDDEN,
                    format!("Profile does not allow project {}", project_name),
                ));
            }
        }
    }

    let allowed_servers = if let Some(project_name) = project_name.as_deref() {
        let project = context
            .router
            .get_project_config(project_name)
            .ok_or_else(|| {
                (
                    StatusCode::NOT_FOUND,
                    format!("Project {} not found", project_name),
                )
            })?;
        Some(Arc::new(
            project.servers.into_iter().collect::<HashSet<_>>(),
        ))
    } else {
        None
    };

    Ok(SessionContext {
        profile,
        project: project_name,
        allowed_servers,
    })
}

async fn validate_access_token(
    context: &HttpContext,
    token: &str,
    headers: &HeaderMap,
) -> Option<AccessToken> {
    let entry = context.auth_state.get_token(token, now_ms()).await?;
    let base = base_url(context, headers);
    if resource_allowed(&entry.resource, &base) {
        Some(entry)
    } else {
        None
    }
}

fn extract_bearer_token(headers: &HeaderMap) -> Option<String> {
    let header_value = headers.get(axum::http::header::AUTHORIZATION)?;
    let header_str = header_value.to_str().ok()?;
    header_str
        .strip_prefix("Bearer ")
        .map(|token| token.trim().to_string())
}

fn extract_request_id(request: &Value) -> Value {
    match request {
        Value::Object(map) => map.get("id").cloned().unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

fn extract_protocol_version_header(headers: &HeaderMap) -> Option<String> {
    headers
        .get("MCP-Protocol-Version")
        .and_then(|value| value.to_str().ok())
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn validate_protocol_version(headers: &HeaderMap) -> ResponseResult<Option<String>> {
    match extract_protocol_version_header(headers) {
        Some(version) if is_supported_protocol_version(&version) => Ok(Some(version)),
        Some(version) => Err(Box::new(jsonrpc_error_response(
            StatusCode::BAD_REQUEST,
            Value::Null,
            -32600,
            format!("Unsupported MCP-Protocol-Version {}", version),
        ))),
        None => {
            warn!("Missing MCP-Protocol-Version header");
            Ok(None)
        }
    }
}

fn extract_protocol_version_param(request: &Value) -> Option<String> {
    request
        .get("params")
        .and_then(|params| params.get("protocolVersion"))
        .and_then(|value| value.as_str())
        .map(|value| value.to_string())
}

async fn mcp_post_handler(
    State(context): State<Arc<HttpContext>>,
    Query(params): Query<HashMap<String, String>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let start = Instant::now();
    if let Err(response) = validate_origin(&context, &headers) {
        return *response;
    }
    if let Err(response) = enforce_rate_limit(&context, &headers).await {
        return *response;
    }
    let header_version = match validate_protocol_version(&headers) {
        Ok(version) => version,
        Err(response) => return *response,
    };

    let body_str = std::str::from_utf8(&body).ok().map(|val| val.to_string());
    debug!(
        "MCP POST request headers: {:?} params: {:?} body: {:?}",
        headers, params, body_str
    );

    let request: Value = match serde_json::from_slice(&body) {
        Ok(value) => value,
        Err(err) => {
            return jsonrpc_error_response(
                StatusCode::BAD_REQUEST,
                Value::Null,
                -32700,
                format!("Parse error: {}", err),
            );
        }
    };
    if !request.is_object() {
        return jsonrpc_error_response(
            StatusCode::BAD_REQUEST,
            Value::Null,
            -32600,
            "Invalid Request".to_string(),
        );
    }

    let session_id = params.get("sessionId");
    let request_id = extract_request_id(&request);
    let method = request.get("method").and_then(|value| value.as_str());
    let is_notification = method.is_some() && request.get("id").is_none();
    let is_response =
        method.is_none() && (request.get("result").is_some() || request.get("error").is_some());

    let mut session_protocol_version = None;
    let session_context = if let Some(sid) = session_id {
        let mut sessions = context.sessions.write().await;
        sessions.get_mut(sid).map(|info| {
            info.last_request_ms = now_ms();
            session_protocol_version = info.protocol_version.clone();
            SessionContext {
                profile: info.profile.clone(),
                project: info.project.clone(),
                allowed_servers: info.allowed_servers.clone(),
            }
        })
    } else {
        None
    };

    if method == Some("initialize") {
        let requested_version = match extract_protocol_version_param(&request) {
            Some(version) => version,
            None => {
                return jsonrpc_error_response(
                    StatusCode::BAD_REQUEST,
                    request_id,
                    -32602,
                    "Missing protocolVersion".to_string(),
                );
            }
        };
        if !is_supported_protocol_version(&requested_version) {
            return jsonrpc_error_response(
                StatusCode::BAD_REQUEST,
                request_id,
                -32602,
                format!("Unsupported protocol version {}", requested_version),
            );
        }
        if let Some(header_version) = header_version.as_deref() {
            if header_version != requested_version {
                if header_version == "2025-03-26" {
                    warn!(
                        "MCP-Protocol-Version header {} does not match requested {}, using requested version",
                        header_version, requested_version
                    );
                } else {
                    return jsonrpc_error_response(
                        StatusCode::BAD_REQUEST,
                        request_id,
                        -32602,
                        format!(
                            "MCP-Protocol-Version header mismatch ({} != {})",
                            header_version, requested_version
                        ),
                    );
                }
            }
        }
        if let Some(session_version) = session_protocol_version.as_deref() {
            if session_version != requested_version {
                return jsonrpc_error_response(
                    StatusCode::BAD_REQUEST,
                    request_id,
                    -32602,
                    format!(
                        "Session protocolVersion mismatch ({} != {})",
                        session_version, requested_version
                    ),
                );
            }
        }
        if let Some(sid) = session_id {
            let mut sessions = context.sessions.write().await;
            if let Some(info) = sessions.get_mut(sid) {
                info.protocol_version = Some(requested_version);
            }
        }
    } else if let Some(session_version) = session_protocol_version.as_deref() {
        if let Some(header_version) = header_version.as_deref() {
            if header_version != session_version {
                if header_version == "2025-03-26" {
                    warn!(
                        "MCP-Protocol-Version header {} does not match session {}, using session version",
                        header_version, session_version
                    );
                } else {
                    return jsonrpc_error_response(
                        StatusCode::BAD_REQUEST,
                        request_id,
                        -32602,
                        format!(
                            "MCP-Protocol-Version header mismatch ({} != {})",
                            header_version, session_version
                        ),
                    );
                }
            }
        } else {
            warn!(
                "Missing MCP-Protocol-Version header, using session protocolVersion {}",
                session_version
            );
        }
    } else if session_context.is_some() && !is_notification && !is_response {
        return jsonrpc_error_response(
            StatusCode::BAD_REQUEST,
            request_id,
            -32602,
            "Missing initialize protocolVersion for session".to_string(),
        );
    }
    let session_context = match session_context {
        Some(info) => Ok(info),
        None => resolve_session_context(&context, &params, &headers).await,
    };

    let sid_clone = session_id.cloned();

    let session_context = match session_context {
        Ok(ctx) => ctx,
        Err((status, message)) => {
            let mut response = jsonrpc_error_response(
                status,
                request_id,
                status.as_u16() as i64,
                message,
            );
            if status == StatusCode::UNAUTHORIZED {
                insert_www_authenticate(response.headers_mut(), &context, &headers);
            }
            return response;
        }
    };

    if session_id.is_none() {
        record_http_client(&context, &params, &headers, &session_context).await;
    }

    let (response, success) = match context
        .router
        .handle_request_with_session(
            request,
            session_context.profile,
            session_context.allowed_servers,
            sid_clone,
        )
        .await
    {
        Ok(Some(response)) => {
            debug!("MCP response body: {}", response);
            (Json(response).into_response(), true)
        }
        Ok(None) => {
            if is_notification || is_response {
                (StatusCode::ACCEPTED.into_response(), true)
            } else {
                (Json(json!({"jsonrpc": "2.0", "result": null})).into_response(), true)
            }
        }
        Err(e) => {
            error!("Router error: {}", e);
            (
                jsonrpc_error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                request_id,
                -32603,
                e.to_string(),
                ),
                false,
            )
        }
    };
    context
        .metrics
        .record_request(start.elapsed().as_millis() as u64, success);
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::create_api_router;
    use axum::extract::Query;
    use axum::body::Body;
    use axum::http::Request;
    use base64::engine::general_purpose::STANDARD;
    use bcrypt::hash;
    use http_body_util::BodyExt;
    use mcp_director_backends::pool::BackendPool;
    use mcp_director_config::schema::{ProfileAuthConfig, ProfileConfig};
    use mcp_director_core::profiles::ProfileManager;
    use mcp_director_core::projects::ProjectManager;
    use mcp_director_core::registry::Registry;
    use mcp_director_core::router::Router;
    use mcp_director_shared::events::EventBus;
    use tower::ServiceExt;

    async fn response_json(response: Response) -> Value {
        let body = response.into_body().collect().await.unwrap().to_bytes();
        serde_json::from_slice(&body).unwrap()
    }

    async fn setup_context() -> Arc<HttpContext> {
        let _event_bus = Arc::new(EventBus::new());
        let registry = Arc::new(Registry::new(
            mcp_director_protocol::namespace::NamespaceStrategy::Prefix,
        ));
        let pool = Arc::new(BackendPool::new());
        let router = Arc::new(Router::new(registry, pool));

        Arc::new(HttpContext {
            router,
            sessions: RwLock::new(HashMap::new()),
            http_clients: RwLock::new(HashMap::new()),
            auth_state: Arc::new(AuthState::new()),
            metrics: Arc::new(MetricsRegistry::new()),
            rate_limiter: None,
        })
    }

    async fn setup_context_with_profiles(
        profiles: HashMap<String, ProfileConfig>,
        auth_enabled: bool,
    ) -> Arc<HttpContext> {
        let _event_bus = Arc::new(EventBus::new());
        let registry = Arc::new(Registry::new(
            mcp_director_protocol::namespace::NamespaceStrategy::Prefix,
        ));
        let pool = Arc::new(BackendPool::new());
        let profile_manager = Arc::new(ProfileManager::new(profiles.clone()));
        let router = Router::new(registry, pool).with_profiles(profile_manager);
        let mut config = mcp_director_config::schema::Config::default();
        config.settings.auth.enabled = auth_enabled;
        config.profiles = profiles;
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

    async fn setup_context_with_config(
        config: mcp_director_config::schema::Config,
        rate_limiter: Option<Arc<RateLimiter>>,
    ) -> Arc<HttpContext> {
        let _event_bus = Arc::new(EventBus::new());
        let registry = Arc::new(Registry::new(
            mcp_director_protocol::namespace::NamespaceStrategy::Prefix,
        ));
        let pool = Arc::new(BackendPool::new());
        let profile_manager = Arc::new(ProfileManager::new(config.profiles.clone()));
        let project_manager = Arc::new(ProjectManager::new(config.projects.clone()));
        let router = Router::new(registry, pool)
            .with_profiles(profile_manager)
            .with_projects(project_manager);
        router.reload_config(config).await.unwrap();

        Arc::new(HttpContext {
            router: Arc::new(router),
            sessions: RwLock::new(HashMap::new()),
            http_clients: RwLock::new(HashMap::new()),
            auth_state: Arc::new(AuthState::new()),
            metrics: Arc::new(MetricsRegistry::new()),
            rate_limiter,
        })
    }

    async fn setup_context_with_rate_limit(limit: u64) -> Arc<HttpContext> {
        let config = mcp_director_config::schema::Config::default();
        setup_context_with_config(config, Some(Arc::new(RateLimiter::new(limit)))).await
    }

    #[tokio::test]
    async fn test_sse_handler() {
        let ctx = setup_context().await;
        let params = HashMap::new();
        let _response = sse_handler(State(ctx.clone()), Query(params), HeaderMap::new())
            .await
            .unwrap();

        let sessions = ctx.sessions.read().await;
        assert_eq!(sessions.len(), 1);
    }

    #[tokio::test]
    async fn test_mcp_post_handler_no_session() {
        let ctx = setup_context().await;
        let params = HashMap::new();
        let request = json!({
            "jsonrpc": "2.0",
            "method": "initialize",
            "id": 1,
            "params": {
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "1.0"}
            }
        });

        let mut headers = HeaderMap::new();
        headers.insert(
            "MCP-Protocol-Version",
            HeaderValue::from_static("2025-11-25"),
        );
        let res = mcp_post_handler(
            State(ctx),
            Query(params),
            headers,
            Bytes::from(serde_json::to_vec(&request).unwrap()),
        )
        .await;
        let body = response_json(res).await;
        assert!(body.get("result").is_some());
    }

    #[tokio::test]
    async fn test_mcp_post_handler_initialize_without_header() {
        let ctx = setup_context().await;
        let params = HashMap::new();
        let request = json!({
            "jsonrpc": "2.0",
            "method": "initialize",
            "id": 1,
            "params": {
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "1.0"}
            }
        });

        let res = mcp_post_handler(
            State(ctx),
            Query(params),
            HeaderMap::new(),
            Bytes::from(serde_json::to_vec(&request).unwrap()),
        )
        .await;
        let body = response_json(res).await;
        assert!(body.get("result").is_some());
    }

    #[tokio::test]
    async fn test_mcp_post_handler_initialize_with_legacy_header_mismatch() {
        let ctx = setup_context().await;
        let params = HashMap::new();
        let request = json!({
            "jsonrpc": "2.0",
            "method": "initialize",
            "id": 1,
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "1.0"}
            }
        });

        let mut headers = HeaderMap::new();
        headers.insert(
            "MCP-Protocol-Version",
            HeaderValue::from_static("2025-03-26"),
        );
        let res = mcp_post_handler(
            State(ctx),
            Query(params),
            headers,
            Bytes::from(serde_json::to_vec(&request).unwrap()),
        )
        .await;
        let body = response_json(res).await;
        assert!(body.get("result").is_some());
    }

    #[tokio::test]
    async fn test_mcp_post_handler_session_with_legacy_header_mismatch() {
        let ctx = setup_context().await;

        // First, create a session via sse_handler
        let params = HashMap::new();
        let _sse_res = sse_handler(State(ctx.clone()), Query(params), HeaderMap::new())
            .await
            .unwrap();

        let session_id = {
            let sessions = ctx.sessions.read().await;
            sessions.keys().next().unwrap().clone()
        };

        let mut params = HashMap::new();
        params.insert("sessionId".to_string(), session_id);
        let request = json!({
            "jsonrpc": "2.0",
            "method": "initialize",
            "id": 1,
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "1.0"}
            }
        });

        let mut headers = HeaderMap::new();
        headers.insert(
            "MCP-Protocol-Version",
            HeaderValue::from_static("2025-03-26"),
        );
        let res = mcp_post_handler(
            State(ctx.clone()),
            Query(params.clone()),
            headers.clone(),
            Bytes::from(serde_json::to_vec(&request).unwrap()),
        )
        .await;
        let body = response_json(res).await;
        assert!(body.get("result").is_some());

        let tools_request = json!({
            "jsonrpc": "2.0",
            "method": "tools/list",
            "id": 2,
            "params": {}
        });
        let res = mcp_post_handler(
            State(ctx),
            Query(params),
            headers,
            Bytes::from(serde_json::to_vec(&tools_request).unwrap()),
        )
        .await;
        let body = response_json(res).await;
        assert!(body.get("result").is_some());
    }

    #[tokio::test]
    async fn test_mcp_post_handler_with_session() {
        let ctx = setup_context().await;

        // First, create a session via sse_handler
        let params = HashMap::new();
        let _sse_res = sse_handler(State(ctx.clone()), Query(params), HeaderMap::new())
            .await
            .unwrap();

        let session_id = {
            let sessions = ctx.sessions.read().await;
            sessions.keys().next().unwrap().clone()
        };

        let mut params = HashMap::new();
        params.insert("sessionId".to_string(), session_id);
        let request = json!({
            "jsonrpc": "2.0",
            "method": "initialize",
            "id": 1,
            "params": {
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "1.0"}
            }
        });

        let mut headers = HeaderMap::new();
        headers.insert(
            "MCP-Protocol-Version",
            HeaderValue::from_static("2025-11-25"),
        );
        let res = mcp_post_handler(
            State(ctx),
            Query(params),
            headers,
            Bytes::from(serde_json::to_vec(&request).unwrap()),
        )
        .await;
        let body = response_json(res).await;
        assert!(body.get("result").is_some());
    }

    #[tokio::test]
    async fn test_sse_handler_requires_token() {
        let mut profiles = HashMap::new();
        profiles.insert(
            "restricted".to_string(),
            ProfileConfig {
                tools_whitelist: vec!["*".to_string()],
                tools_blacklist: vec![],
                log_requests: false,
                rate_limit: None,
                time_restriction: None,
                auth: Some(ProfileAuthConfig {
                    enabled: true,
                    token: Some("secret".to_string()),
                }),
                allowed_projects: vec![],
                allow_all_servers: true,
            },
        );

        let ctx = setup_context_with_profiles(profiles, true).await;
        let mut params = HashMap::new();
        params.insert("profile".to_string(), "restricted".to_string());

        let res = sse_handler(State(ctx), Query(params), HeaderMap::new()).await;
        assert!(res.is_err());
        let err = res.err().unwrap();
        assert_eq!(err.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn test_sse_handler_missing_profile_when_auth_enabled() {
        let ctx = setup_context_with_profiles(HashMap::new(), true).await;
        let params = HashMap::new();

        let res = sse_handler(State(ctx), Query(params), HeaderMap::new()).await;
        assert!(res.is_err());
        let err = res.err().unwrap();
        assert_eq!(err.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn test_sse_handler_invalid_token() {
        let mut profiles = HashMap::new();
        profiles.insert(
            "restricted".to_string(),
            ProfileConfig {
                tools_whitelist: vec!["*".to_string()],
                tools_blacklist: vec![],
                log_requests: false,
                rate_limit: None,
                time_restriction: None,
                auth: Some(ProfileAuthConfig {
                    enabled: true,
                    token: Some("secret".to_string()),
                }),
                allowed_projects: vec![],
                allow_all_servers: true,
            },
        );

        let ctx = setup_context_with_profiles(profiles, true).await;
        let mut params = HashMap::new();
        params.insert("profile".to_string(), "restricted".to_string());
        params.insert("token".to_string(), "wrong".to_string());

        let res = sse_handler(State(ctx), Query(params), HeaderMap::new()).await;
        assert!(res.is_err());
        let err = res.err().unwrap();
        assert_eq!(err.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn test_admin_auth_missing_header() {
        let mut config = mcp_director_config::schema::Config::default();
        config.settings.auth.enabled = true;
        config.settings.auth.username = "admin".to_string();
        config.settings.auth.password_hash =
            hash("secret", bcrypt::DEFAULT_COST).unwrap();
        let ctx = setup_context_with_config(config, None).await;
        let app = create_api_router(ctx.clone()).with_state(ctx);

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/servers")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn test_admin_auth_invalid_header() {
        let mut config = mcp_director_config::schema::Config::default();
        config.settings.auth.enabled = true;
        config.settings.auth.username = "admin".to_string();
        config.settings.auth.password_hash =
            hash("secret", bcrypt::DEFAULT_COST).unwrap();
        let ctx = setup_context_with_config(config, None).await;
        let app = create_api_router(ctx.clone()).with_state(ctx);

        let credentials = STANDARD.encode("admin:wrong");
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/servers")
                    .header(header::AUTHORIZATION, format!("Basic {}", credentials))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn test_admin_auth_valid_header() {
        let mut config = mcp_director_config::schema::Config::default();
        config.settings.auth.enabled = true;
        config.settings.auth.username = "admin".to_string();
        config.settings.auth.password_hash =
            hash("secret", bcrypt::DEFAULT_COST).unwrap();
        let ctx = setup_context_with_config(config, None).await;
        let app = create_api_router(ctx.clone()).with_state(ctx);

        let credentials = STANDARD.encode("admin:secret");
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/servers")
                    .header(header::AUTHORIZATION, format!("Basic {}", credentials))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_rate_limit_rejection() {
        let ctx = setup_context_with_rate_limit(1).await;
        let params = HashMap::new();
        let request = json!({
            "jsonrpc": "2.0",
            "method": "initialize",
            "id": 1,
            "params": {
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "1.0"}
            }
        });
        let mut headers = HeaderMap::new();
        headers.insert(
            "MCP-Protocol-Version",
            HeaderValue::from_static("2025-11-25"),
        );

        let res = mcp_post_handler(
            State(ctx.clone()),
            Query(params.clone()),
            headers.clone(),
            Bytes::from(serde_json::to_vec(&request).unwrap()),
        )
        .await;
        assert_eq!(res.status(), StatusCode::OK);

        let res = mcp_post_handler(
            State(ctx),
            Query(params),
            headers,
            Bytes::from(serde_json::to_vec(&request).unwrap()),
        )
        .await;
        assert_eq!(res.status(), StatusCode::TOO_MANY_REQUESTS);
    }

    #[tokio::test]
    async fn test_max_body_bytes_rejected() {
        let ctx = setup_context().await;
        let app = AxumRouter::new()
            .route("/mcp", post(mcp_post_handler))
            .with_state(ctx)
            .layer(RequestBodyLimitLayer::new(10));

        let body = vec![b'a'; 32];
        let request = Request::builder()
            .method("POST")
            .uri("/mcp")
            .header("MCP-Protocol-Version", "2025-11-25")
            .body(Body::from(body))
            .unwrap();
        let response = app.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    }

    #[tokio::test]
    async fn test_mcp_post_handler_notification_returns_accepted() {
        let ctx = setup_context().await;
        let params = HashMap::new();
        let request = json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        });
        let mut headers = HeaderMap::new();
        headers.insert(
            "MCP-Protocol-Version",
            HeaderValue::from_static("2025-11-25"),
        );
        let res = mcp_post_handler(
            State(ctx),
            Query(params),
            headers,
            Bytes::from(serde_json::to_vec(&request).unwrap()),
        )
        .await;
        assert_eq!(res.status(), StatusCode::ACCEPTED);
    }

    #[tokio::test]
    async fn test_mcp_post_handler_response_returns_accepted() {
        let ctx = setup_context().await;
        let params = HashMap::new();
        let request = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": {}
        });
        let mut headers = HeaderMap::new();
        headers.insert(
            "MCP-Protocol-Version",
            HeaderValue::from_static("2025-11-25"),
        );
        let res = mcp_post_handler(
            State(ctx),
            Query(params),
            headers,
            Bytes::from(serde_json::to_vec(&request).unwrap()),
        )
        .await;
        assert_eq!(res.status(), StatusCode::ACCEPTED);
    }

    #[tokio::test]
    async fn test_sse_session_cleanup_on_send_failure() {
        let ctx = setup_context().await;
        let session_id = "session-cleanup".to_string();
        let (tx, rx) = mpsc::unbounded_channel();
        drop(rx);
        ctx.sessions.write().await.insert(
            session_id.clone(),
            SessionInfo {
                tx,
                profile: None,
                project: None,
                allowed_servers: None,
                endpoint: "/sse".to_string(),
                params: HashMap::new(),
                last_request_ms: now_ms(),
                protocol_version: None,
            },
        );
        ctx.router.register_session(session_id.clone());
        ctx.metrics.set_active_sessions(1);

        send_to_session(&ctx, &session_id, json!({"jsonrpc": "2.0"})).await;

        let sessions = ctx.sessions.read().await;
        assert!(sessions.is_empty());
        let metrics = ctx.metrics.render();
        assert!(metrics.contains("mcp_active_sessions 0"));
    }

    #[tokio::test]
    async fn test_mcp_post_handler_tracks_http_clients() {
        let ctx = setup_context().await;
        let params = HashMap::new();
        let request = json!({
            "jsonrpc": "2.0",
            "method": "initialize",
            "id": 1,
            "params": {
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "1.0"}
            }
        });
        let mut headers = HeaderMap::new();
        headers.insert(
            "MCP-Protocol-Version",
            HeaderValue::from_static("2025-11-25"),
        );
        let _ = mcp_post_handler(
            State(ctx.clone()),
            Query(params),
            headers,
            Bytes::from(serde_json::to_vec(&request).unwrap()),
        )
        .await;
        let clients = ctx.http_clients.read().await;
        assert!(clients.contains_key("http-anonymous"));
    }

    #[tokio::test]
    async fn test_mcp_post_handler_metrics_success_error() {
        let ctx = setup_context().await;

        let params = HashMap::new();
        let _ = sse_handler(State(ctx.clone()), Query(params), HeaderMap::new())
            .await
            .unwrap();
        let session_id = {
            let sessions = ctx.sessions.read().await;
            sessions.keys().next().unwrap().clone()
        };

        let mut params = HashMap::new();
        params.insert("sessionId".to_string(), session_id.clone());
        let init_request = json!({
            "jsonrpc": "2.0",
            "method": "initialize",
            "id": 1,
            "params": {
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "1.0"}
            }
        });
        let mut headers = HeaderMap::new();
        headers.insert(
            "MCP-Protocol-Version",
            HeaderValue::from_static("2025-11-25"),
        );
        let _ = mcp_post_handler(
            State(ctx.clone()),
            Query(params.clone()),
            headers.clone(),
            Bytes::from(serde_json::to_vec(&init_request).unwrap()),
        )
        .await;

        let error_request = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "resources/read",
            "params": {}
        });
        let response = mcp_post_handler(
            State(ctx.clone()),
            Query(params),
            headers,
            Bytes::from(serde_json::to_vec(&error_request).unwrap()),
        )
        .await;
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);

        let metrics = ctx.metrics.render();
        assert!(metrics.contains("mcp_requests_total 2"));
        assert!(metrics.contains("mcp_request_errors_total 1"));
    }

    #[test]
    fn test_http_transport_new() {
        let transport = HttpTransport::new("127.0.0.1:8080");
        assert_eq!(transport.addr, "127.0.0.1:8080");
    }

    // ===================
    // Helper Function Tests
    // ===================

    #[test]
    fn test_sanitize_params_removes_empty() {
        let mut params = HashMap::new();
        params.insert("key1".to_string(), "value1".to_string());
        params.insert("key2".to_string(), "".to_string());
        params.insert("key3".to_string(), "   ".to_string());

        let result = sanitize_params(&params);
        assert_eq!(result.len(), 1);
        assert_eq!(result.get("key1"), Some(&"value1".to_string()));
    }

    #[test]
    fn test_sanitize_params_removes_token() {
        let mut params = HashMap::new();
        params.insert("profile".to_string(), "default".to_string());
        params.insert("token".to_string(), "secret123".to_string());

        let result = sanitize_params(&params);
        assert_eq!(result.len(), 1);
        assert!(result.get("token").is_none());
    }

    #[test]
    fn test_sanitize_params_trims_whitespace() {
        let mut params = HashMap::new();
        params.insert("key".to_string(), "  value  ".to_string());

        let result = sanitize_params(&params);
        assert_eq!(result.get("key"), Some(&"value".to_string()));
    }

    #[test]
    fn test_header_first_value_simple() {
        let value = HeaderValue::from_static("192.168.1.1");
        assert_eq!(header_first_value(&value), Some("192.168.1.1"));
    }

    #[test]
    fn test_header_first_value_comma_separated() {
        let value = HeaderValue::from_static("192.168.1.1, 10.0.0.1, 8.8.8.8");
        assert_eq!(header_first_value(&value), Some("192.168.1.1"));
    }

    #[test]
    fn test_header_first_value_with_spaces() {
        let value = HeaderValue::from_static("  192.168.1.1  , 10.0.0.1");
        assert_eq!(header_first_value(&value), Some("192.168.1.1"));
    }

    #[test]
    fn test_client_ip_from_x_forwarded_for() {
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", HeaderValue::from_static("203.0.113.1"));

        assert_eq!(client_ip(&headers), "203.0.113.1");
    }

    #[test]
    fn test_client_ip_from_x_forwarded_for_multiple() {
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", HeaderValue::from_static("203.0.113.1, 10.0.0.1"));

        assert_eq!(client_ip(&headers), "203.0.113.1");
    }

    #[test]
    fn test_client_ip_from_forwarded() {
        let mut headers = HeaderMap::new();
        headers.insert("forwarded", HeaderValue::from_static("for=198.51.100.1"));

        assert_eq!(client_ip(&headers), "198.51.100.1");
    }

    #[test]
    fn test_client_ip_unknown() {
        let headers = HeaderMap::new();
        assert_eq!(client_ip(&headers), "unknown");
    }

    #[test]
    fn test_forwarded_param_for() {
        let mut headers = HeaderMap::new();
        headers.insert("forwarded", HeaderValue::from_static("for=198.51.100.1;proto=https"));

        assert_eq!(forwarded_param(&headers, "for"), Some("198.51.100.1".to_string()));
    }

    #[test]
    fn test_forwarded_param_proto() {
        let mut headers = HeaderMap::new();
        headers.insert("forwarded", HeaderValue::from_static("for=198.51.100.1;proto=https"));

        assert_eq!(forwarded_param(&headers, "proto"), Some("https".to_string()));
    }

    #[test]
    fn test_forwarded_param_quoted() {
        let mut headers = HeaderMap::new();
        headers.insert("forwarded", HeaderValue::from_static("for=\"[::1]\""));

        assert_eq!(forwarded_param(&headers, "for"), Some("[::1]".to_string()));
    }

    #[test]
    fn test_forwarded_param_not_found() {
        let mut headers = HeaderMap::new();
        headers.insert("forwarded", HeaderValue::from_static("for=198.51.100.1"));

        assert_eq!(forwarded_param(&headers, "host"), None);
    }

    #[test]
    fn test_now_ms_returns_reasonable_value() {
        let now = now_ms();
        // Should be after Unix epoch and before year 3000
        assert!(now > 1_000_000_000_000); // After 2001
        assert!(now < 33_000_000_000_000); // Before year 3000
    }

    #[tokio::test]
    async fn test_rate_limiter_allows_within_limit() {
        let limiter = RateLimiter::new(10);
        for _ in 0..10 {
            assert!(limiter.allow("client1").await);
        }
    }

    #[tokio::test]
    async fn test_rate_limiter_blocks_over_limit() {
        let limiter = RateLimiter::new(5);
        for _ in 0..5 {
            assert!(limiter.allow("client1").await);
        }
        assert!(!limiter.allow("client1").await);
    }

    #[tokio::test]
    async fn test_rate_limiter_different_clients() {
        let limiter = RateLimiter::new(3);
        for _ in 0..3 {
            assert!(limiter.allow("client1").await);
        }
        assert!(!limiter.allow("client1").await);

        // Different client should have its own limit
        assert!(limiter.allow("client2").await);
    }

    #[test]
    fn test_default_profile_name_single_profile() {
        let mut config = mcp_director_config::schema::Config::default();
        config.profiles.insert("myprofile".to_string(), ProfileConfig::default());

        assert_eq!(default_profile_name(&config), Some("myprofile".to_string()));
    }

    #[test]
    fn test_default_profile_name_default_exists() {
        let mut config = mcp_director_config::schema::Config::default();
        config.profiles.insert("default".to_string(), ProfileConfig::default());
        config.profiles.insert("other".to_string(), ProfileConfig::default());

        assert_eq!(default_profile_name(&config), Some("default".to_string()));
    }

    #[test]
    fn test_default_profile_name_multiple_no_default() {
        let mut config = mcp_director_config::schema::Config::default();
        config.profiles.insert("profile1".to_string(), ProfileConfig::default());
        config.profiles.insert("profile2".to_string(), ProfileConfig::default());

        assert_eq!(default_profile_name(&config), None);
    }

    #[test]
    fn test_default_profile_name_empty() {
        let config = mcp_director_config::schema::Config::default();
        assert_eq!(default_profile_name(&config), None);
    }

    // ===================
    // enforce_rate_limit Tests
    // ===================

    #[tokio::test]
    async fn test_enforce_rate_limit_no_limiter() {
        let ctx = setup_context().await;
        let headers = HeaderMap::new();

        let result = enforce_rate_limit(&ctx, &headers).await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_enforce_rate_limit_within_limit() {
        let ctx = setup_context_with_rate_limit(100).await;
        let headers = HeaderMap::new();

        let result = enforce_rate_limit(&ctx, &headers).await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_enforce_rate_limit_exceeded() {
        let ctx = setup_context_with_rate_limit(2).await;
        let headers = HeaderMap::new();

        // First two should pass
        assert!(enforce_rate_limit(&ctx, &headers).await.is_ok());
        assert!(enforce_rate_limit(&ctx, &headers).await.is_ok());

        // Third should fail
        assert!(enforce_rate_limit(&ctx, &headers).await.is_err());
    }
}
