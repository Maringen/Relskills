mod graph;
mod nl;

use axum::{
    body::Body,
    extract::{FromRequestParts, Json, Path as AxumPath, State},
    http::{header, request::Parts, HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Router,
};
use axum_server::tls_rustls::RustlsConfig;
use serde::Serialize;
use serde_json::Value as JsonValue;
use std::sync::Arc;

use graph::RelskillsGraph;

#[derive(Clone)]
pub struct AppState {
    pub graph: Arc<tokio::sync::Mutex<RelskillsGraph>>,
    /// Bearer token that unlocks the write routes and free-form Cypher.
    /// `None` when ADMIN_TOKEN is unset: those routes are then disabled and
    /// the API is read-only.
    pub admin_token: Option<Arc<str>>,
}

#[derive(Debug, Serialize)]
pub struct ErrorResponse {
    pub error: String,
}

pub struct AppError {
    pub status: StatusCode,
    pub message: String,
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let body = serde_json::to_string(&ErrorResponse {
            error: self.message,
        })
        .unwrap_or_else(|_| "{\"error\":\"internal error\"}".to_string());
        let mut response = Response::new(Body::from(body));
        *response.status_mut() = self.status;
        response
    }
}

fn app_error(err: relate::Error) -> AppError {
    AppError {
        status: StatusCode::INTERNAL_SERVER_ERROR,
        message: err.to_string(),
    }
}

fn bad_request(message: impl Into<String>) -> AppError {
    AppError {
        status: StatusCode::BAD_REQUEST,
        message: message.into(),
    }
}

/// Run a synchronous Relate call on a blocking thread, still serialised through
/// the one graph mutex. Relate has no async API, so calling it directly in a
/// handler would park a Tokio worker for the whole query.
async fn with_graph<F, T>(state: &AppState, f: F) -> Result<T, AppError>
where
    F: FnOnce(&mut RelskillsGraph) -> Result<T, relate::Error> + Send + 'static,
    T: Send + 'static,
{
    let graph = state.graph.clone();
    tokio::task::spawn_blocking(move || {
        // `blocking_lock` is correct here: this thread is outside the async
        // runtime, and the guard still serialises against every other handler.
        let mut graph = graph.blocking_lock();
        f(&mut graph)
    })
    .await
    .map_err(|err| AppError {
        status: StatusCode::INTERNAL_SERVER_ERROR,
        message: format!("graph task failed: {err}"),
    })?
    .map_err(app_error)
}

/// Labels and relationship types cannot be passed as query parameters, so they
/// are interpolated into Cypher. Only bare identifiers are accepted.
/// The single admin credential is a bearer token from `ADMIN_TOKEN`.
fn unauthorized() -> AppError {
    AppError {
        status: StatusCode::UNAUTHORIZED,
        message: "admin token required".to_string(),
    }
}

/// The token of an `Authorization: Bearer <token>` header. The scheme is
/// case-insensitive per RFC 7235.
fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    let token = token.trim();
    (scheme.eq_ignore_ascii_case("bearer") && !token.is_empty()).then_some(token)
}

/// Compare without an early exit so a wrong token cannot be guessed byte by
/// byte from response times.
fn token_matches(expected: &str, provided: &str) -> bool {
    let (expected, provided) = (expected.as_bytes(), provided.as_bytes());
    if expected.len() != provided.len() {
        return false;
    }
    expected
        .iter()
        .zip(provided)
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        == 0
}

fn is_admin(admin_token: Option<&str>, headers: &HeaderMap) -> bool {
    match (admin_token, bearer_token(headers)) {
        (Some(expected), Some(provided)) => token_matches(expected, provided),
        _ => false,
    }
}

/// Extractor for admin-only routes: rejects with 401 unless the caller sends
/// the configured bearer token.
pub struct Admin;

impl FromRequestParts<AppState> for Admin {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        if is_admin(state.admin_token.as_deref(), &parts.headers) {
            Ok(Admin)
        } else {
            Err(unauthorized())
        }
    }
}

/// Never rejects. `/query` needs it because only the Cypher mode is
/// admin-only while natural-language questions stay open to everyone.
pub struct AdminAccess(pub bool);

impl FromRequestParts<AppState> for AdminAccess {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        Ok(AdminAccess(is_admin(
            state.admin_token.as_deref(),
            &parts.headers,
        )))
    }
}

fn is_identifier(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Read a required, non-empty string field from a node payload.
fn required_str<'a>(payload: &'a JsonValue, field: &str, what: &str) -> Result<&'a str, AppError> {
    let value = payload
        .get(field)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if value.is_empty() {
        return Err(bad_request(format!(
            "{what} requires a non-empty `{field}`"
        )));
    }
    Ok(value)
}

fn static_dir() -> String {
    // Default to the source-tree location so `cargo run` keeps working; a
    // container (or packaged install) points STATIC_DIR at the deployed assets.
    std::env::var("STATIC_DIR")
        .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/static").to_string())
}

/// Read a page from the static asset directory.
async fn read_static(relative: &str) -> Result<Html<String>, AppError> {
    let path = std::path::Path::new(&static_dir()).join(relative);
    let html = tokio::fs::read_to_string(&path)
        .await
        .map_err(|e| AppError {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: format!("failed to read {}: {}", path.display(), e),
        })?;
    Ok(Html(html))
}

async fn serve_static() -> Result<Html<String>, AppError> {
    read_static("graph-view-cytoscape.html").await
}

/// Org chart: employees grouped by department and reporting line.
async fn serve_org() -> Result<Html<String>, AppError> {
    read_static("graph-view-org.html").await
}

/// vis-network view with search, filters, node details and the query chat.
async fn serve_network() -> Result<Html<String>, AppError> {
    read_static("graph-view-network.html").await
}

/// Login page: continue as viewer, or sign in as admin with the token.
async fn serve_login() -> Result<Html<String>, AppError> {
    read_static("login.html").await
}

/// The caller's role: admin with a valid bearer token, viewer otherwise.
async fn me(access: AdminAccess) -> Json<JsonValue> {
    Json(serde_json::json!({
        "role": if access.0 { "admin" } else { "viewer" }
    }))
}

/// Product demo generated with Demoday, served from the same static assets.
async fn serve_demo() -> Result<Html<String>, AppError> {
    read_static("demos/demoday.html").await
}

/// Vendored browser libraries (cytoscape, vis-network, …) from `static/vendor`,
/// so the dashboard has no CDN dependency.
async fn serve_vendor(AxumPath(relative): AxumPath<String>) -> Result<Response, AppError> {
    let not_found = || AppError {
        status: StatusCode::NOT_FOUND,
        message: "asset not found".to_string(),
    };

    // Only plain file names below static/vendor are allowed: no "..", no
    // absolute paths, no nested directories.
    let requested = std::path::Path::new(&relative);
    let safe = requested
        .components()
        .all(|component| matches!(component, std::path::Component::Normal(_)))
        && requested
            .extension()
            .and_then(|extension| extension.to_str())
            == Some("js");
    if !safe {
        return Err(not_found());
    }

    let path = std::path::Path::new(&static_dir())
        .join("vendor")
        .join(requested);
    let body = tokio::fs::read_to_string(&path)
        .await
        .map_err(|_| not_found())?;
    Ok((
        [(
            header::CONTENT_TYPE,
            "application/javascript; charset=utf-8",
        )],
        body,
    )
        .into_response())
}

async fn health(State(state): State<AppState>) -> Result<Json<JsonValue>, AppError> {
    Ok(Json(with_graph(&state, |graph| graph.health()).await?))
}

async fn get_graph(State(state): State<AppState>) -> Result<Json<JsonValue>, AppError> {
    Ok(Json(
        with_graph(&state, |graph| graph.get_graph_data()).await?,
    ))
}

#[derive(Debug, serde::Deserialize)]
struct QueryRequest {
    query: String,
    /// "natural" or "cypher". When omitted, the query is auto-detected.
    #[serde(default)]
    mode: Option<String>,
    /// UI language used to localize natural-language help: en, fr, it, de.
    #[serde(default)]
    lang: Option<String>,
}

async fn run_query(
    State(state): State<AppState>,
    access: AdminAccess,
    Json(payload): Json<QueryRequest>,
) -> Result<Json<JsonValue>, AppError> {
    let query = payload.query.trim().to_string();
    if query.is_empty() {
        return Err(bad_request("Query cannot be empty"));
    }
    let natural = match payload.mode.as_deref() {
        Some("natural") => true,
        Some("cypher") => false,
        _ => !nl::looks_like_cypher(&query),
    };
    // Natural questions compile to read-only Cypher; raw Cypher can write.
    if !natural && !access.0 {
        return Err(unauthorized());
    }

    let data = if natural {
        let lang = payload.lang.unwrap_or_else(|| "en".to_string());
        with_graph(&state, move |graph| graph.run_natural_query(&query, &lang)).await?
    } else {
        // Cypher handed in by the client: a failure is the caller's mistake
        // (syntax, unknown label, bad type), not a server fault.
        with_graph(&state, move |graph| graph.run_query(&query))
            .await
            .map_err(|err| bad_request(err.message))?
    };
    Ok(Json(data))
}

#[derive(Debug, serde::Deserialize)]
struct RelateRequest {
    source_label: String,
    source_id: String,
    target_label: String,
    target_id: String,
    rel_type: String,
    #[serde(default)]
    properties: Option<serde_json::Map<String, JsonValue>>,
}

async fn relate(
    State(state): State<AppState>,
    _admin: Admin,
    Json(payload): Json<RelateRequest>,
) -> Result<Json<JsonValue>, AppError> {
    let RelateRequest {
        source_label,
        source_id,
        target_label,
        target_id,
        rel_type,
        properties,
    } = payload;

    for (field, value) in [
        ("source_label", &source_label),
        ("target_label", &target_label),
        ("rel_type", &rel_type),
    ] {
        if !is_identifier(value) {
            return Err(bad_request(format!(
                "{field} must be a bare Cypher identifier (letters, digits, underscore), got {value:?}"
            )));
        }
    }
    if source_id.trim().is_empty() || target_id.trim().is_empty() {
        return Err(bad_request("source_id and target_id must not be empty"));
    }

    let data = with_graph(&state, move |graph| {
        graph.relate(
            &source_label,
            &source_id,
            &target_label,
            &target_id,
            &rel_type,
            properties.as_ref(),
        )
    })
    .await?;
    Ok(Json(data))
}

async fn add_employee(
    State(state): State<AppState>,
    _admin: Admin,
    Json(payload): Json<JsonValue>,
) -> Result<Json<JsonValue>, AppError> {
    let id = required_str(&payload, "id", "Employee")?.to_string();
    required_str(&payload, "name", "Employee")?;
    with_graph(&state, move |graph| graph.add_employee(&payload)).await?;
    Ok(Json(serde_json::json!({ "status": "success", "id": id })))
}

async fn add_skill(
    State(state): State<AppState>,
    _admin: Admin,
    Json(payload): Json<JsonValue>,
) -> Result<Json<JsonValue>, AppError> {
    let id = required_str(&payload, "id", "Skill")?.to_string();
    required_str(&payload, "name", "Skill")?;
    with_graph(&state, move |graph| graph.add_skill(&payload)).await?;
    Ok(Json(serde_json::json!({ "status": "success", "id": id })))
}

async fn add_department(
    State(state): State<AppState>,
    _admin: Admin,
    Json(payload): Json<JsonValue>,
) -> Result<Json<JsonValue>, AppError> {
    let id = required_str(&payload, "id", "Department")?.to_string();
    required_str(&payload, "name", "Department")?;
    with_graph(&state, move |graph| graph.add_department(&payload)).await?;
    Ok(Json(serde_json::json!({ "status": "success", "id": id })))
}

async fn add_position(
    State(state): State<AppState>,
    _admin: Admin,
    Json(payload): Json<JsonValue>,
) -> Result<Json<JsonValue>, AppError> {
    let id = required_str(&payload, "id", "Position")?.to_string();
    required_str(&payload, "title", "Position")?;
    with_graph(&state, move |graph| graph.add_position(&payload)).await?;
    Ok(Json(serde_json::json!({ "status": "success", "id": id })))
}

async fn add_project(
    State(state): State<AppState>,
    _admin: Admin,
    Json(payload): Json<JsonValue>,
) -> Result<Json<JsonValue>, AppError> {
    let id = required_str(&payload, "id", "Project")?.to_string();
    required_str(&payload, "title", "Project")?;
    with_graph(&state, move |graph| graph.add_project(&payload)).await?;
    Ok(Json(serde_json::json!({ "status": "success", "id": id })))
}

/// Resolve on Ctrl-C or SIGTERM so `docker stop` lets in-flight requests finish
/// and the embedded store closes cleanly.
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    println!("Shutdown signal received, draining in-flight requests…");
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let uri = std::env::var("RELATE_DATABASE").unwrap_or_else(|_| "./relskills.rl".to_string());
    let graph =
        RelskillsGraph::open(&uri).map_err(|e| format!("failed to open Relate store: {}", e))?;
    let admin_token: Option<Arc<str>> = std::env::var("ADMIN_TOKEN")
        .ok()
        .map(|token| token.trim().to_string())
        .filter(|token| !token.is_empty())
        .map(Into::into);
    if admin_token.is_none() {
        println!(
            "ADMIN_TOKEN is not set: write routes and raw Cypher are disabled (read-only mode)"
        );
    }
    let state = AppState {
        graph: Arc::new(tokio::sync::Mutex::new(graph)),
        admin_token,
    };

    let app = Router::new()
        .route("/", get(serve_static))
        .route("/org", get(serve_org))
        .route("/network", get(serve_network))
        .route("/login", get(serve_login))
        .route("/me", get(me))
        .route("/demos/demoday.html", get(serve_demo))
        .route("/vendor/{*path}", get(serve_vendor))
        .route("/health", get(health))
        .route("/graph", get(get_graph))
        .route("/query", post(run_query))
        .route("/relate", post(relate))
        .route("/employees", post(add_employee))
        .route("/skills", post(add_skill))
        .route("/departments", post(add_department))
        .route("/positions", post(add_position))
        .route("/projects", post(add_project))
        .with_state(state);

    // BIND_ADDR lets a container listen on 0.0.0.0 while local dev stays on
    // loopback by default. Reads are public, but writes and raw Cypher need
    // ADMIN_TOKEN: set one before exposing the graph beyond loopback.
    let bind_addr = std::env::var("BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:5000".to_string());
    let addr: std::net::SocketAddr = bind_addr.parse()?;

    // TLS_CERT + TLS_KEY switch the server to HTTPS. Without them it stays
    // plain HTTP, which is the default for loopback development.
    match (std::env::var("TLS_CERT"), std::env::var("TLS_KEY")) {
        (Ok(cert), Ok(key)) if !cert.trim().is_empty() && !key.trim().is_empty() => {
            let tls = RustlsConfig::from_pem_file(&cert, &key).await?;
            println!("Relskills Rust server listening on https://{addr}");
            let handle = axum_server::Handle::new();
            let shutdown = handle.clone();
            tokio::spawn(async move {
                shutdown_signal().await;
                shutdown.graceful_shutdown(Some(std::time::Duration::from_secs(10)));
            });

            // Let's Encrypt renewals rewrite the PEM files in place. SIGHUP
            // reloads them so a renewal needs no restart:
            //   certbot renew && kill -HUP <pid>
            #[cfg(unix)]
            {
                let tls = tls.clone();
                let (cert, key) = (cert.clone(), key.clone());
                tokio::spawn(async move {
                    let mut hangup = match tokio::signal::unix::signal(
                        tokio::signal::unix::SignalKind::hangup(),
                    ) {
                        Ok(signal) => signal,
                        Err(error) => {
                            eprintln!("TLS reload unavailable: {error}");
                            return;
                        }
                    };
                    while hangup.recv().await.is_some() {
                        match tls.reload_from_pem_file(&cert, &key).await {
                            Ok(()) => println!("TLS certificate reloaded from {cert}"),
                            Err(error) => eprintln!("TLS certificate reload failed: {error}"),
                        }
                    }
                });
            }

            axum_server::bind_rustls(addr, tls)
                .handle(handle)
                .serve(app.into_make_service())
                .await?;
        }
        _ => {
            let listener = tokio::net::TcpListener::bind(addr).await?;
            println!("Relskills Rust server listening on http://{addr}");
            axum::serve(listener, app)
                .with_graceful_shutdown(shutdown_signal())
                .await?;
        }
    }
    println!("Relskills server stopped, store closed");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{bearer_token, is_admin, is_identifier, token_matches};
    use axum::http::{header, HeaderMap};

    #[test]
    fn accepts_bare_identifiers() {
        assert!(is_identifier("Employee"));
        assert!(is_identifier("PROFICIENT_IN"));
        assert!(is_identifier("_internal"));
        assert!(is_identifier("Label2"));
    }

    #[test]
    fn parses_bearer_tokens() {
        let mut headers = HeaderMap::new();
        assert_eq!(bearer_token(&headers), None);
        headers.insert(header::AUTHORIZATION, "Bearer secret".parse().unwrap());
        assert_eq!(bearer_token(&headers), Some("secret"));
        headers.insert(header::AUTHORIZATION, "bearer secret".parse().unwrap());
        assert_eq!(bearer_token(&headers), Some("secret"));
        headers.insert(header::AUTHORIZATION, "Basic secret".parse().unwrap());
        assert_eq!(bearer_token(&headers), None);
        headers.insert(header::AUTHORIZATION, "Bearer   ".parse().unwrap());
        assert_eq!(bearer_token(&headers), None);
    }

    #[test]
    fn compares_tokens_without_early_exit() {
        assert!(token_matches("secret", "secret"));
        assert!(!token_matches("secret", "secrex"));
        assert!(!token_matches("secret", "secret2"));
        assert!(!token_matches("secret", ""));
    }

    #[test]
    fn admin_requires_a_configured_token_and_a_match() {
        let mut headers = HeaderMap::new();
        assert!(!is_admin(None, &headers));
        assert!(!is_admin(Some("secret"), &headers));
        headers.insert(header::AUTHORIZATION, "Bearer nope".parse().unwrap());
        assert!(!is_admin(Some("secret"), &headers));
        headers.insert(header::AUTHORIZATION, "Bearer secret".parse().unwrap());
        assert!(is_admin(Some("secret"), &headers));
    }

    #[test]
    fn rejects_cypher_fragments() {
        for bad in [
            "",
            "Employee) DETACH DELETE n //",
            "X]->(n) DETACH DELETE n //",
            "proficient in",
            "Employee{",
            "1Employee",
            "Employee-r",
        ] {
            assert!(!is_identifier(bad), "{bad:?} must be rejected");
        }
    }
}
