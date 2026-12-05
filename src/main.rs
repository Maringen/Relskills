mod graph;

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
        response.status(self.status);
        response
    }
}

fn app_error(err: relate::Error) -> AppError {
    AppError {
        status: StatusCode::INTERNAL_SERVER_ERROR,
        message: err.to_string(),
    }
}

async fn serve_static() -> Result<Html<String>, AppError> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/static/graph-view-cytoscape.html");
    let html = std::fs::read(path).unwrap_or_default();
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
}

async fn run_query(
    Json(payload): Json<QueryRequest>,
    State(state): State<AppState>,
) -> Result<Json<JsonValue>, AppError> {
    if payload.query.trim().is_empty() {
        return Err(AppError {
            status: StatusCode::BAD_REQUEST,
            message: "Query cannot be empty".to_string(),
        });
    }
    let mut graph = state.graph.lock().await;
    let data = graph.run_query(&payload.query).map_err(app_error)?;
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
    Json(payload): Json<RelateRequest>,
    State(state): State<AppState>,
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
    Json(payload): Json<JsonValue>,
    State(state): State<AppState>,
) -> Result<Json<JsonValue>, AppError> {
    let id = payload.get("id").cloned().unwrap_or(serde_json::Value::Null);
    let mut graph = state.graph.lock().await;
    graph.add_employee(&payload).map_err(app_error)?;
    Ok(Json(serde_json::json!({ "status": "success", "id": id })))
}

async fn add_skill(
    Json(payload): Json<JsonValue>,
    State(state): State<AppState>,
) -> Result<Json<JsonValue>, AppError> {
    let id = payload.get("id").cloned().unwrap_or(serde_json::Value::Null);
    let mut graph = state.graph.lock().await;
    graph.add_skill(&payload).map_err(app_error)?;
    Ok(Json(serde_json::json!({ "status": "success", "id": id })))
}

async fn add_department(
    Json(payload): Json<JsonValue>,
    State(state): State<AppState>,
) -> Result<Json<JsonValue>, AppError> {
    let id = payload.get("id").cloned().unwrap_or(serde_json::Value::Null);
    let mut graph = state.graph.lock().await;
    graph.add_department(&payload).map_err(app_error)?;
    Ok(Json(serde_json::json!({ "status": "success", "id": id })))
}

async fn add_position(
    Json(payload): Json<JsonValue>,
    State(state): State<AppState>,
) -> Result<Json<JsonValue>, AppError> {
    let id = payload.get("id").cloned().unwrap_or(serde_json::Value::Null);
    let mut graph = state.graph.lock().await;
    graph.add_position(&payload).map_err(app_error)?;
    Ok(Json(serde_json::json!({ "status": "success", "id": id })))
}

async fn add_project(
    Json(payload): Json<JsonValue>,
    State(state): State<AppState>,
) -> Result<Json<JsonValue>, AppError> {
    let id = payload.get("id").cloned().unwrap_or(serde_json::Value::Null);
    let mut graph = state.graph.lock().await;
    graph.add_project(&payload).map_err(app_error)?;
    Ok(Json(serde_json::json!({ "status": "success", "id": id })))
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let uri = std::env::var("RELATE_DATABASE").unwrap_or_else(|_| "./relskills.rl".to_string());
    let graph = Arc::new(
        RelskillsGraph::open(&uri)
            .map_err(|e| format!("failed to open Relate store: {}", e))?,
    );
    let state = AppState {
        graph: Arc::new(tokio::sync::Mutex::new(graph)),
    };

    let app = Router::new()
        .route("/", get(serve_static))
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

    let listener = tokio::net::TcpListener::bind("127.0.0.1:5000").await?;
    println!("Relskills Rust server listening on http://127.0.0.1:5000");
    axum::serve(listener, app).await?;
    Ok(())
}
