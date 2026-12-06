mod graph;
mod nl;

use axum::{
    body::Body,
    extract::{Json, State},
    http::StatusCode,
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Router,
};
use serde::Serialize;
use serde_json::Value as JsonValue;
use std::sync::Arc;

use graph::RelskillsGraph;

#[derive(Clone)]
pub struct AppState {
    pub graph: Arc<tokio::sync::Mutex<RelskillsGraph>>,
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
        let body = serde_json::to_string(&ErrorResponse { error: self.message })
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

fn static_dir() -> String {
    // Default to the source-tree location so `cargo run` keeps working; a
    // container (or packaged install) points STATIC_DIR at the deployed assets.
    std::env::var("STATIC_DIR")
        .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/static").to_string())
}

async fn serve_static() -> Result<Html<String>, AppError> {
    let path = std::path::Path::new(&static_dir()).join("graph-view-cytoscape.html");
    let html = std::fs::read_to_string(&path).map_err(|e| AppError {
        status: StatusCode::INTERNAL_SERVER_ERROR,
        message: format!("failed to read {}: {}", path.display(), e),
    })?;
    Ok(Html(html))
}

/// Product demo generated with Demoday, served from the same static assets.
async fn serve_demo() -> Result<Html<String>, AppError> {
    let path = std::path::Path::new(&static_dir())
        .join("demos")
        .join("demoday.html");
    let html = std::fs::read_to_string(&path).map_err(|e| AppError {
        status: StatusCode::INTERNAL_SERVER_ERROR,
        message: format!("failed to read {}: {}", path.display(), e),
    })?;
    Ok(Html(html))
}

async fn health(State(state): State<AppState>) -> Result<Json<JsonValue>, AppError> {
    let mut graph = state.graph.lock().await;
    let data = graph.health().map_err(app_error)?;
    Ok(Json(data))
}

async fn get_graph(State(state): State<AppState>) -> Result<Json<JsonValue>, AppError> {
    let mut graph = state.graph.lock().await;
    let data = graph.get_graph_data().map_err(app_error)?;
    Ok(Json(data))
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
    Json(payload): Json<QueryRequest>,
) -> Result<Json<JsonValue>, AppError> {
    if payload.query.trim().is_empty() {
        return Err(AppError {
            status: StatusCode::BAD_REQUEST,
            message: "Query cannot be empty".to_string(),
        });
    }
    let natural = match payload.mode.as_deref() {
        Some("natural") => true,
        Some("cypher") => false,
        _ => !nl::looks_like_cypher(&payload.query),
    };
    let lang = payload.lang.as_deref().unwrap_or("en");
    let mut graph = state.graph.lock().await;
    let data = if natural {
        graph
            .run_natural_query(&payload.query, lang)
            .map_err(app_error)?
    } else {
        graph.run_query(&payload.query).map_err(app_error)?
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
    Json(payload): Json<RelateRequest>,
) -> Result<Json<JsonValue>, AppError> {
    if payload.rel_type.trim().is_empty() {
        return Err(AppError {
            status: StatusCode::BAD_REQUEST,
            message: "Relationship type cannot be empty".to_string(),
        });
    }
    let mut graph = state.graph.lock().await;
    let data = graph
        .relate(
            &payload.source_label,
            &payload.source_id,
            &payload.target_label,
            &payload.target_id,
            &payload.rel_type,
            payload.properties.as_ref(),
        )
        .map_err(app_error)?;
    Ok(Json(data))
}

async fn add_employee(
    State(state): State<AppState>,
    Json(payload): Json<JsonValue>,
) -> Result<Json<JsonValue>, AppError> {
    let id = payload.get("id").cloned().unwrap_or(serde_json::Value::Null);
    let mut graph = state.graph.lock().await;
    graph.add_employee(&payload).map_err(app_error)?;
    Ok(Json(serde_json::json!({ "status": "success", "id": id })))
}

async fn add_skill(
    State(state): State<AppState>,
    Json(payload): Json<JsonValue>,
) -> Result<Json<JsonValue>, AppError> {
    let id = payload.get("id").cloned().unwrap_or(serde_json::Value::Null);
    let mut graph = state.graph.lock().await;
    graph.add_skill(&payload).map_err(app_error)?;
    Ok(Json(serde_json::json!({ "status": "success", "id": id })))
}

async fn add_department(
    State(state): State<AppState>,
    Json(payload): Json<JsonValue>,
) -> Result<Json<JsonValue>, AppError> {
    let id = payload.get("id").cloned().unwrap_or(serde_json::Value::Null);
    let mut graph = state.graph.lock().await;
    graph.add_department(&payload).map_err(app_error)?;
    Ok(Json(serde_json::json!({ "status": "success", "id": id })))
}

async fn add_position(
    State(state): State<AppState>,
    Json(payload): Json<JsonValue>,
) -> Result<Json<JsonValue>, AppError> {
    let id = payload.get("id").cloned().unwrap_or(serde_json::Value::Null);
    let mut graph = state.graph.lock().await;
    graph.add_position(&payload).map_err(app_error)?;
    Ok(Json(serde_json::json!({ "status": "success", "id": id })))
}

async fn add_project(
    State(state): State<AppState>,
    Json(payload): Json<JsonValue>,
) -> Result<Json<JsonValue>, AppError> {
    let id = payload.get("id").cloned().unwrap_or(serde_json::Value::Null);
    let mut graph = state.graph.lock().await;
    graph.add_project(&payload).map_err(app_error)?;
    Ok(Json(serde_json::json!({ "status": "success", "id": id })))
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let uri = std::env::var("RELATE_DATABASE").unwrap_or_else(|_| "./relskills.rl".to_string());
    let graph = RelskillsGraph::open(&uri)
        .map_err(|e| format!("failed to open Relate store: {}", e))?;
    let state = AppState {
        graph: Arc::new(tokio::sync::Mutex::new(graph)),
    };

    let app = Router::new()
        .route("/", get(serve_static))
        .route("/demos/demoday.html", get(serve_demo))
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
    // loopback by default.
    let bind_addr = std::env::var("BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:5000".to_string());
    let listener = tokio::net::TcpListener::bind(&bind_addr).await?;
    println!("Relskills Rust server listening on http://{bind_addr}");
    axum::serve(listener, app).await?;
    Ok(())
}
