//! Local Cortex OS server.
//!
//! One process serves the Knowledge Graph Studio REST API, the Obsidian
//! plugin's loopback routes, and the macOS client's JSON-RPC methods.
//! `--uds` accepts both HTTP/1.1 `POST /rpc` (Swift) and newline-delimited
//! JSON-RPC (Obsidian) on the same Unix socket.

use anyhow::{bail, Context};
use axum::body::to_bytes;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use axum::{Json, Router};
use chrono::Utc;
use clap::Parser;
use cortex_core::error::{CortexError, CortexResult};
use cortex_core::obsidian::{self, ObsidianVaultConfig};
use cortex_core::privacy::PrivacyFirewall;
use cortex_core::types::{
    normalize_term, now_ms, EdgeProvenance, EnrichmentStatus, FullGraphSnapshot, LifecycleState,
    NodeType, SearchFilters, WindowSnapshot,
};
use cortex_core::{CortexConfig, CortexEngine, SharedEngine};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tower_http::cors::CorsLayer;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;
use tracing_subscriber::EnvFilter;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const SERVICE: &str = "cortex-server";
const SESSION_GAP_MS: i64 = 10 * 60 * 1000;
const MAX_BODY: usize = 8 * 1024 * 1024;
const BLOCK_LOG_CAP: usize = 200;
const UDS_TIMEOUT: Duration = Duration::from_secs(30);

static BLOCK_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Parser)]
#[command(name = "cortex-server", version, about)]
struct Cli {
    /// Loopback TCP port.
    #[arg(long, default_value_t = 14780)]
    port: u16,
    /// Bind address. Studio, Obsidian, and the macOS app use 127.0.0.1.
    #[arg(long, default_value = "127.0.0.1")]
    host: String,
    /// SQLite knowledge graph path.
    #[arg(long, default_value = "./cortex_kgb.sqlite")]
    db: PathBuf,
    /// Obsidian vault directory.
    #[arg(long, default_value = "./demo-vault")]
    vault: PathBuf,
    /// Optional Unix socket. Accepts HTTP/1.1 POST /rpc and raw JSON-RPC.
    #[arg(long)]
    uds: Option<PathBuf>,
    /// Seed the demo workspace when the database has no nodes.
    #[arg(long)]
    seed_if_empty: bool,
    /// Built studio-ui directory. Served at `/` with index.html fallback.
    #[arg(long)]
    static_dir: Option<PathBuf>,
}

#[derive(Clone)]
struct AppState {
    engine: SharedEngine,
    runtime: Arc<Mutex<RuntimeState>>,
}

struct RuntimeState {
    paused_until_ms: Option<i64>,
    preferences: Value,
    blocked: VecDeque<BlockedEvent>,
    last_block_ms: Option<i64>,
    last_success_ms: Option<i64>,
    applied_bundles: HashSet<String>,
    applied_domains: HashSet<String>,
}

#[derive(Clone, Serialize)]
struct BlockedEvent {
    event_id: String,
    bundle_id: String,
    app_name: String,
    reason: String,
    source_locator: Option<String>,
    observed_at: i64,
}

#[derive(Debug)]
struct ApiError {
    status: StatusCode,
    message: String,
    rpc_code: Option<i32>,
}

impl ApiError {
    fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
            rpc_code: None,
        }
    }

    fn bad(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, message)
    }

    fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, message)
    }

    fn internal(message: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, message)
    }

    fn method_not_allowed() -> Self {
        Self::new(StatusCode::METHOD_NOT_ALLOWED, "method not allowed")
    }

    fn method_missing(method: &str) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            message: format!("Method not found: {method}"),
            rpc_code: Some(-32601),
        }
    }

    fn rpc_code(&self) -> i32 {
        if let Some(code) = self.rpc_code {
            return code;
        }
        match self.status {
            StatusCode::BAD_REQUEST => -32602,
            StatusCode::NOT_FOUND => -32004,
            StatusCode::METHOD_NOT_ALLOWED => -32601,
            StatusCode::PAYLOAD_TOO_LARGE => -32600,
            _ => -32603,
        }
    }

    fn body(&self) -> Value {
        json!({ "error": self.message })
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl From<CortexError> for ApiError {
    fn from(err: CortexError) -> Self {
        let status = match &err {
            CortexError::NodeNotFound(_) | CortexError::SessionNotFound(_) => StatusCode::NOT_FOUND,
            CortexError::InvalidInput(_) => StatusCode::BAD_REQUEST,
            CortexError::PrivacyBlocked(_) => StatusCode::FORBIDDEN,
            CortexError::BudgetExceeded { .. } => StatusCode::TOO_MANY_REQUESTS,
            CortexError::VaultSafetyViolation(_) => StatusCode::CONFLICT,
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        };
        let message = match err {
            CortexError::NodeNotFound(id) if id.starts_with("This note") => id,
            other => other.to_string(),
        };
        Self::new(status, message)
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    init_tracing();
    let cli = Cli::parse();
    let state = build_state(&cli)?;
    let static_dir = usable_static_dir(&cli);
    let app = router(state.clone(), static_dir);
    let addr = bind_addr(&cli)?;
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("bind {addr}"))?;
    tracing::info!(
        %addr,
        db = %cli.db.display(),
        vault = %cli.vault.display(),
        "cortex-server listening"
    );

    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    start_uds(&cli, state, shutdown_rx)?;

    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            let _ = tokio::signal::ctrl_c().await;
            let _ = shutdown_tx.send(true);
            tracing::info!("shutdown signal received");
        })
        .await?;
    Ok(())
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();
}

fn build_state(cli: &Cli) -> anyhow::Result<AppState> {
    let db_path = expand_home(&cli.db);
    let vault_path = expand_home(&cli.vault);
    std::fs::create_dir_all(&vault_path)
        .with_context(|| format!("create vault directory {}", vault_path.display()))?;
    let config = CortexConfig {
        db_path: db_path.clone(),
        vault: Some(ObsidianVaultConfig::new(vault_path)),
        ..CortexConfig::default()
    };
    let engine = CortexEngine::open(config).context("open knowledge graph")?;
    if cli.seed_if_empty {
        let budget = engine.enrichment.config().monthly_budget_usd;
        let stats = engine
            .db
            .get_graph_stats(budget)
            .context("read graph stats")?;
        if stats.total_nodes == 0 {
            let (nodes, edges, files) = engine
                .seed_demo_workspace()
                .context("seed empty knowledge graph")?;
            tracing::info!(nodes, edges, files, "seeded empty knowledge graph");
        }
    }
    let engine: SharedEngine = Arc::new(engine);
    Ok(AppState {
        engine,
        runtime: Arc::new(Mutex::new(RuntimeState {
            paused_until_ms: None,
            preferences: Value::Null,
            blocked: VecDeque::new(),
            last_block_ms: None,
            last_success_ms: None,
            applied_bundles: HashSet::new(),
            applied_domains: HashSet::new(),
        })),
    })
}

fn usable_static_dir(cli: &Cli) -> Option<PathBuf> {
    let Some(path) = cli.static_dir.as_ref() else {
        return None;
    };
    let path = expand_home(path);
    if path.is_dir() {
        tracing::info!(dir = %path.display(), "serving studio-ui");
        Some(path)
    } else {
        tracing::warn!(dir = %path.display(), "static dir does not exist; API only");
        None
    }
}

fn bind_addr(cli: &Cli) -> anyhow::Result<SocketAddr> {
    let ip = if cli.host.eq_ignore_ascii_case("localhost") {
        IpAddr::V4(Ipv4Addr::LOCALHOST)
    } else {
        cli.host
            .parse::<IpAddr>()
            .with_context(|| format!("invalid --host {}", cli.host))?
    };
    Ok(SocketAddr::from((ip, cli.port)))
}

fn router(state: AppState, static_dir: Option<PathBuf>) -> Router {
    let mut app: Router<AppState> = Router::new()
        .route("/rpc", any(rpc_entry))
        .route("/api", any(api_entry))
        .route("/api/*path", any(api_entry));
    app = if let Some(dir) = static_dir {
        let index = dir.join("index.html");
        let files = ServeDir::new(dir).not_found_service(ServeFile::new(index));
        app.fallback_service(files)
    } else {
        app.fallback(not_found)
    };
    app.layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

async fn not_found() -> impl IntoResponse {
    (StatusCode::NOT_FOUND, Json(json!({ "error": "not found" })))
}

async fn api_entry(State(state): State<AppState>, request: Request) -> Response {
    let method = request.method().as_str().to_string();
    let path = request.uri().path().to_string();
    let query = parse_query(request.uri().query().unwrap_or(""));
    let body = match to_bytes(request.into_body(), MAX_BODY).await {
        Ok(bytes) => bytes,
        Err(_) => {
            return (
                StatusCode::PAYLOAD_TOO_LARGE,
                Json(json!({ "error": "request body is too large" })),
            )
                .into_response();
        }
    };
    let (status, value) = match_rest(&state, &method, &path, &query, &body).await;
    if status.is_server_error() {
        tracing::warn!(%status, %path, error = %value_error(&value), "request failed");
    }
    (status, Json(value)).into_response()
}

async fn rpc_entry(State(state): State<AppState>, request: Request) -> Response {
    if request.method() != axum::http::Method::POST {
        return (
            StatusCode::METHOD_NOT_ALLOWED,
            Json(json!({ "error": "method not allowed" })),
        )
            .into_response();
    }
    let body = match to_bytes(request.into_body(), MAX_BODY).await {
        Ok(bytes) => bytes,
        Err(_) => {
            return (
                StatusCode::OK,
                Json(rpc_error(Value::Null, -32600, "request body is too large")),
            )
                .into_response();
        }
    };
    let envelope = process_rpc(&state, &body).await;
    (StatusCode::OK, Json(envelope)).into_response()
}

async fn match_rest(
    state: &AppState,
    method: &str,
    path: &str,
    query: &HashMap<String, String>,
    body: &[u8],
) -> (StatusCode, Value) {
    match route_rest(state, method, path, query, body).await {
        Ok(value) => (StatusCode::OK, value),
        Err(err) => (err.status, err.body()),
    }
}

async fn route_rest(
    state: &AppState,
    method: &str,
    path: &str,
    query: &HashMap<String, String>,
    body: &[u8],
) -> Result<Value, ApiError> {
    let method = method.to_ascii_uppercase();
    let owned = api_parts(path).ok_or_else(|| ApiError::not_found("not found"))?;
    let parts: Vec<&str> = owned.iter().map(String::as_str).collect();
    if parts.is_empty() {
        return Err(ApiError::not_found("not found"));
    }
    if let Some(rpc_method) = kgb_http_method(&parts) {
        expect(&method, "POST")?;
        let params = parse_object(body)?;
        return dispatch_method(state, rpc_method, &params).await;
    }

    match parts.as_slice() {
        ["health"] => {
            expect(&method, "GET")?;
            Ok(health_value())
        }
        ["graph"] => {
            expect(&method, "GET")?;
            blocking(state, |app| graph_snapshot(app, None)).await
        }
        ["search"] => {
            expect(&method, "GET")?;
            let filters = search_filters_from_query(query)?;
            let text = query
                .get("q")
                .or_else(|| query.get("query"))
                .map(String::as_str)
                .unwrap_or("")
                .to_string();
            blocking(state, move |app| search_nodes(app, &text, &filters)).await
        }
        ["nodes", "by-path"] => {
            expect(&method, "GET")?;
            let rel = query
                .get("rel_path")
                .or_else(|| query.get("path"))
                .map(String::as_str)
                .filter(|value| !value.trim().is_empty())
                .ok_or_else(|| ApiError::bad("rel_path is required"))?
                .to_string();
            let depth = depth_or(query_u64(query, "depth")?, 2);
            blocking(state, move |app| neighborhood_by_path(app, &rel, depth)).await
        }
        ["nodes", id, "markdown"] => {
            expect(&method, "GET")?;
            let id = (*id).to_string();
            blocking(state, move |app| node_markdown(app, &id)).await
        }
        ["nodes", id, "promote"] => {
            expect(&method, "POST")?;
            let id = (*id).to_string();
            blocking(state, move |app| promote_detail(app, &id)).await
        }
        ["nodes", id, "master"] => {
            expect(&method, "POST")?;
            let id = (*id).to_string();
            blocking(state, move |app| {
                app.engine.mark_mastered(&id)?;
                Ok(ok_value())
            })
            .await
        }
        ["nodes", id, "dismiss"] => {
            expect(&method, "POST")?;
            let id = (*id).to_string();
            blocking(state, move |app| {
                app.engine.dismiss_node(&id)?;
                Ok(ok_value())
            })
            .await
        }
        ["nodes", id, "learning-path"] => {
            expect(&method, "GET")?;
            let id = (*id).to_string();
            blocking(state, move |app| learning_nodes(app, &id)).await
        }
        ["nodes", id] => {
            expect(&method, "GET")?;
            let id = (*id).to_string();
            let depth = depth_or(query_u64(query, "depth")?, 1);
            blocking(state, move |app| neighborhood_by_id(app, &id, depth, false)).await
        }
        ["debt"] => {
            expect(&method, "GET")?;
            let limit = clamp_limit(query_u64(query, "limit")?, 200, 1000);
            blocking(state, move |app| {
                json_of(&app.engine.get_knowledge_debt(limit)?)
            })
            .await
        }
        ["holes"] => {
            expect(&method, "GET")?;
            let limit = clamp_limit(query_u64(query, "limit")?, 200, 1000);
            blocking(state, move |app| {
                json_of(&app.engine.get_structural_holes(limit)?)
            })
            .await
        }
        ["audit"] => {
            expect(&method, "GET")?;
            let limit = clamp_limit(query_u64(query, "limit")?, 200, 1000);
            let offset = clamp_limit(query_u64(query, "offset")?, 0, 1_000_000);
            blocking(state, move |app| audit_entries(app, limit, offset)).await
        }
        ["ingest"] => {
            expect(&method, "POST")?;
            let snapshot = parse_snapshot(&parse_object(body)?)?;
            blocking(state, move |app| ingest_snapshot(app, &snapshot)).await
        }
        ["mlx", "commit"] => {
            expect(&method, "POST")?;
            let batch = parse_batch(&parse_object(body)?)?;
            blocking(state, move |app| {
                json_of(&app.engine.commit_mlx_extraction(&batch)?)
            })
            .await
        }
        ["vault", "sync"] => {
            expect(&method, "POST")?;
            blocking(state, |app| {
                json_of(&app.engine.sync_obsidian_vault_full()?)
            })
            .await
        }
        ["canvas", "export"] => {
            expect(&method, "POST")?;
            let request: CanvasBody = if body.iter().all(|byte| byte.is_ascii_whitespace()) {
                CanvasBody::default()
            } else {
                parse_json(body)?
            };
            blocking(state, move |app| export_canvas_rest(app, &request)).await
        }
        ["demo", "seed"] => {
            expect(&method, "POST")?;
            blocking(state, |app| seed_workspace(app)).await
        }
        ["forget"] => {
            expect(&method, "POST")?;
            let request: ForgetBody = if body.iter().all(|byte| byte.is_ascii_whitespace()) {
                ForgetBody::default()
            } else {
                parse_json(body)?
            };
            blocking(state, move |app| forget_rest(app, &request)).await
        }
        _ => Err(ApiError::not_found("not found")),
    }
}

fn kgb_http_method(parts: &[&str]) -> Option<&'static str> {
    match parts {
        ["kgb", "node", "by-vault-path"] => Some("kgb.node.byVaultPath"),
        ["kgb", "node", "promote"] => Some("kgb.node.promote"),
        ["kgb", "node", "mark-mastered"] => Some("kgb.node.markMastered"),
        ["kgb", "node", "refresh-synthesis"] => Some("kgb.node.refreshSynthesis"),
        ["kgb", "graph", "learning-path"] => Some("kgb.graph.learningPath"),
        ["kgb", "session", "current"] => Some("kgb.session.current"),
        ["kgb", "search"] => Some("kgb.search"),
        ["kgb", "vault", "sync"] => Some("kgb.vault.sync"),
        ["kgb", "frontier", "today"] => Some("kgb.frontier.today"),
        _ => None,
    }
}

fn expect(actual: &str, expected: &str) -> Result<(), ApiError> {
    if actual.eq_ignore_ascii_case(expected) {
        Ok(())
    } else {
        Err(ApiError::method_not_allowed())
    }
}

#[derive(Debug, serde::Deserialize, Default)]
struct CanvasBody {
    session_id: Option<String>,
    target_node_id: Option<String>,
}

#[derive(Debug, serde::Deserialize, Default)]
struct ForgetBody {
    minutes: Option<u64>,
    domain_or_app: Option<String>,
}

async fn process_rpc(state: &AppState, body: &[u8]) -> Value {
    if body.iter().all(|byte| byte.is_ascii_whitespace()) {
        return rpc_error(Value::Null, -32700, "parse error: empty body");
    }
    let value: Value = match serde_json::from_slice(body) {
        Ok(value) => value,
        Err(err) => return rpc_error(Value::Null, -32700, format!("parse error: {err}")),
    };
    if value.is_array() {
        return rpc_error(Value::Null, -32600, "batch requests are not supported");
    }
    let Some(object) = value.as_object() else {
        return rpc_error(Value::Null, -32600, "invalid request");
    };
    let id = object.get("id").cloned().unwrap_or(Value::Null);
    if let Some(version) = object.get("jsonrpc") {
        if version.as_str() != Some("2.0") {
            return rpc_error(id, -32600, "jsonrpc must be \"2.0\"");
        }
    }
    let Some(method) = object.get("method").and_then(Value::as_str) else {
        return rpc_error(id, -32600, "method is required");
    };
    if method.is_empty() {
        return rpc_error(id, -32600, "method is required");
    }
    let params = match object.get("params") {
        None | Some(Value::Null) => json!({}),
        Some(Value::Object(_)) => object.get("params").cloned().unwrap_or_else(|| json!({})),
        Some(_) => return rpc_error(id, -32602, "params must be an object"),
    };
    tracing::debug!(method, "json-rpc");
    match dispatch_method(state, method, &params).await {
        Ok(result) => rpc_result(id, result),
        Err(err) => rpc_error(id, err.rpc_code(), err.message),
    }
}

fn rpc_result(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    })
}

fn rpc_error(id: Value, code: i32, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message.into() },
    })
}

async fn dispatch_method(
    state: &AppState,
    method: &str,
    params: &Value,
) -> Result<Value, ApiError> {
    match method {
        "health" | "ping" | "kgb.ping" => Ok(health_rpc_value()),
        "kgb.search" => {
            let filters = search_filters_from_params(params)?;
            let text = json_str(params, &["query", "q"]).unwrap_or("").to_string();
            blocking(state, move |app| search_nodes(app, &text, &filters)).await
        }
        "kgb.node.neighborhood" => {
            let id = require_str(params, &["node_id", "id"], "node_id")?;
            let depth = depth_or(json_u64(params, &["depth"])?, 1);
            blocking(state, move |app| neighborhood_by_id(app, &id, depth, false)).await
        }
        "kgb.node.byVaultPath" => {
            let rel = require_str(params, &["rel_path", "path", "vault_rel_path"], "rel_path")?;
            let depth = depth_or(json_u64(params, &["depth"])?, 2);
            blocking(state, move |app| neighborhood_by_path(app, &rel, depth)).await
        }
        "kgb.node.promote" => {
            let id = require_str(params, &["node_id", "id"], "node_id")?;
            let trigger = json_bool(params, "trigger_enrichment").unwrap_or(true);
            blocking(state, move |app| promote_path(app, &id, trigger)).await
        }
        "kgb.node.markMastered" => {
            let id = require_str(params, &["node_id", "id"], "node_id")?;
            blocking(state, move |app| {
                app.engine.mark_mastered(&id)?;
                Ok(ok_value())
            })
            .await
        }
        "kgb.node.dismiss" => {
            let id = require_str(params, &["node_id", "id"], "node_id")?;
            blocking(state, move |app| {
                app.engine.dismiss_node(&id)?;
                Ok(ok_value())
            })
            .await
        }
        "kgb.node.refreshSynthesis" => {
            let id = require_str(params, &["node_id", "id"], "node_id")?;
            blocking(state, move |app| refresh_synthesis(app, &id)).await
        }
        "kgb.node.splitAlias" => {
            let alias_id = require_str(params, &["alias_id"], "alias_id")?;
            blocking(state, move |app| {
                json_of(&app.engine.db.split_merged_alias(&alias_id)?)
            })
            .await
        }
        "kgb.graph.learningPath" => {
            let params = params.clone();
            blocking(state, move |app| learning_path_rpc(app, &params)).await
        }
        "kgb.session.current" => blocking(state, session_pulse).await,
        "kgb.stats" | "kgb.graph.stats" => blocking(state, graph_stats).await,
        "kgb.graph.full" => blocking(state, |app| graph_snapshot(app, None)).await,
        "kgb.graph.snapshot" => {
            let limit = optional_node_limit(params)?;
            blocking(state, move |app| graph_snapshot(app, limit)).await
        }
        "kgb.ingest" | "kgb.ingest.windowSnapshot" => {
            let snapshot = parse_snapshot(params)?;
            blocking(state, move |app| ingest_snapshot(app, &snapshot)).await
        }
        "kgb.commit.mlxExtraction" | "kgb.mlx.commit" => {
            let batch = parse_batch(params)?;
            blocking(state, move |app| {
                json_of(&app.engine.commit_mlx_extraction(&batch)?)
            })
            .await
        }
        "kgb.vault.sync" | "kgb.vault.syncFull" => {
            blocking(state, |app| {
                json_of(&app.engine.sync_obsidian_vault_full()?)
            })
            .await
        }
        "kgb.vault.exportCanvas" => {
            let session_id = require_str(params, &["session_id"], "session_id")?;
            blocking(state, move |app| {
                let (rel_path, _) = app.engine.export_session_canvas(&session_id)?;
                Ok(Value::String(rel_path))
            })
            .await
        }
        "kgb.graph.exportLearningCanvas" => {
            let id = require_str(params, &["target_node_id", "node_id"], "target_node_id")?;
            blocking(state, move |app| {
                let (rel_path, _) = app.engine.export_learning_path_canvas(&id)?;
                Ok(Value::String(rel_path))
            })
            .await
        }
        "kgb.debt" | "kgb.graph.knowledgeDebt" => {
            let limit = clamp_limit(json_u64(params, &["limit"])?, 50, 200);
            blocking(state, move |app| {
                json_of(&app.engine.get_knowledge_debt(limit)?)
            })
            .await
        }
        "kgb.holes" | "kgb.graph.structuralHoles" => {
            let limit = clamp_limit(json_u64(params, &["limit"])?, 50, 200);
            blocking(state, move |app| {
                json_of(&app.engine.get_structural_holes(limit)?)
            })
            .await
        }
        "kgb.audit" | "kgb.audit.list" => {
            let limit = clamp_limit(json_u64(params, &["limit"])?, 50, 200);
            let offset = clamp_limit(json_u64(params, &["offset"])?, 0, 1_000_000);
            blocking(state, move |app| audit_entries(app, limit, offset)).await
        }
        "kgb.audit.blocked" => {
            let limit = clamp_limit(json_u64(params, &["limit"])?, 50, 200);
            let offset = clamp_limit(json_u64(params, &["offset"])?, 0, 1_000_000);
            blocking(state, move |app| blocked_captures(app, limit, offset)).await
        }
        "kgb.forget" => {
            let params = params.clone();
            blocking(state, move |app| forget_auto(app, &params)).await
        }
        "kgb.privacy.forgetSince" => {
            let since = require_i64(params, &["since_epoch_ms"], "since_epoch_ms")?;
            blocking(state, move |app| {
                json_of(&app.engine.db.forget_since(since)?)
            })
            .await
        }
        "kgb.privacy.forgetDomainOrApp" => {
            let needle = require_str(params, &["identifier", "domain_or_app"], "identifier")?;
            blocking(state, move |app| {
                json_of(&app.engine.db.forget_domain_or_app(&needle)?)
            })
            .await
        }
        "kgb.frontier.queue" => {
            let limit = clamp_limit(json_u64(params, &["limit"])?, 5, 50);
            blocking(state, move |app| frontier_queue(app, limit)).await
        }
        "kgb.frontier.today" => blocking(state, frontier_today).await,
        "kgb.capture.pause" => {
            let until = match params.get("until_epoch_ms") {
                None | Some(Value::Null) => None,
                Some(value) => Some(value_i64(value, "until_epoch_ms")?),
            };
            blocking(state, move |app| set_pause(app, until)).await
        }
        "kgb.capture.never" => {
            let bundle = json_str(params, &["bundle_id"]).map(str::to_string);
            let domain = json_str(params, &["domain"]).map(str::to_string);
            blocking(state, move |app| {
                never_capture(app, bundle.clone(), domain.clone())
            })
            .await
        }
        "kgb.preferences.update" => {
            let prefs = preference_payload(params);
            blocking(state, move |app| update_preferences(app, &prefs)).await
        }
        "kgb.model.status" => blocking(state, |app| Ok(model_status(app))).await,
        "kgb.hud.inspectHighlight" => {
            let text = require_str(params, &["text"], "text")?;
            blocking(state, move |app| inspect_highlight(app, &text)).await
        }
        "kgb.hud.promoteHighlight" => {
            let text = require_str(params, &["text"], "text")?;
            blocking(state, move |app| promote_highlight(app, &text)).await
        }
        other => Err(ApiError::method_missing(other)),
    }
}

fn graph_snapshot(app: &AppState, node_limit: Option<usize>) -> CortexResult<Value> {
    let mut snapshot = app.engine.get_full_graph_snapshot()?;
    if let Some(limit) = node_limit {
        snapshot = trim_snapshot(snapshot, limit);
    }
    json_of(&snapshot)
}

fn trim_snapshot(mut snapshot: FullGraphSnapshot, limit: usize) -> FullGraphSnapshot {
    if snapshot.nodes.len() <= limit {
        return snapshot;
    }
    snapshot.nodes.sort_by(|left, right| {
        right
            .pig_score
            .partial_cmp(&left.pig_score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| left.node_id.cmp(&right.node_id))
    });
    snapshot.nodes.truncate(limit);
    let keep: HashSet<String> = snapshot
        .nodes
        .iter()
        .map(|node| node.node_id.clone())
        .collect();
    snapshot
        .edges
        .retain(|edge| keep.contains(&edge.source_node_id) && keep.contains(&edge.target_node_id));
    snapshot
}

fn graph_stats(app: &AppState) -> CortexResult<Value> {
    let budget = app.engine.enrichment.config().monthly_budget_usd;
    json_of(&app.engine.db.get_graph_stats(budget)?)
}

fn search_nodes(app: &AppState, query: &str, filters: &SearchFilters) -> CortexResult<Value> {
    json_of(&app.engine.search_kgb(query, filters)?)
}

fn neighborhood_by_id(app: &AppState, id: &str, depth: u8, half_life: bool) -> CortexResult<Value> {
    let neighborhood = app.engine.db.get_neighborhood(id, depth)?;
    neighborhood_json(neighborhood, half_life)
}

fn neighborhood_by_path(app: &AppState, rel_path: &str, depth: u8) -> CortexResult<Value> {
    let Some(node) = find_vault_node(app, rel_path)? else {
        return Err(CortexError::NodeNotFound(
            "This note isn't in the Knowledge Graph Base yet.".into(),
        ));
    };
    let neighborhood = app.engine.db.get_neighborhood(&node.node_id, depth)?;
    neighborhood_json(neighborhood, true)
}

fn neighborhood_json(
    neighborhood: cortex_core::types::GraphNeighborhood,
    half_life: bool,
) -> CortexResult<Value> {
    let mut value = serde_json::to_value(&neighborhood)?;
    if half_life {
        if let Some(object) = value.as_object_mut() {
            object.insert(
                "mastery_half_life_days".to_string(),
                Value::from(neighborhood.center.mastery_stability),
            );
        }
    }
    Ok(value)
}

fn find_vault_node(
    app: &AppState,
    rel_path: &str,
) -> CortexResult<Option<cortex_core::types::NodeRecord>> {
    for candidate in vault_candidates(rel_path) {
        if let Some(node) = app.engine.db.get_node_by_vault_path(&candidate)? {
            return Ok(Some(node));
        }
    }
    Ok(None)
}

fn node_markdown(app: &AppState, id: &str) -> CortexResult<Value> {
    let (rel_path, markdown) = app.engine.read_node_markdown(id)?;
    Ok(json!({
        "rel_path": rel_path,
        "markdown": markdown,
    }))
}

fn promote_detail(app: &AppState, id: &str) -> CortexResult<Value> {
    let node = app.engine.promote_node(id, true)?;
    Ok(json!({
        "node_id": node.node_id,
        "vault_rel_path": node.vault_rel_path,
        "enrichment_status": node.enrichment_status,
    }))
}

fn promote_path(app: &AppState, id: &str, trigger_enrichment: bool) -> CortexResult<Value> {
    let node = app.engine.promote_node(id, trigger_enrichment)?;
    Ok(Value::String(node.vault_rel_path.unwrap_or_default()))
}

fn learning_nodes(app: &AppState, id: &str) -> CortexResult<Value> {
    ensure_node(app, id)?;
    json_of(&app.engine.find_learning_path(id)?)
}

fn learning_path_rpc(app: &AppState, params: &Value) -> CortexResult<Value> {
    let (node_id, display_name) = resolve_learning_target(app, params)?;
    let nodes = app.engine.find_learning_path(&node_id)?;
    let export = json_bool(params, "export_canvas").unwrap_or(false);
    if export {
        let (rel_path, _) = app.engine.export_learning_path_canvas(&node_id)?;
        return Ok(json!({
            "target": display_name,
            "nodes": nodes,
            "canvas_rel_path": rel_path,
        }));
    }
    json_of(&nodes)
}

fn resolve_learning_target(app: &AppState, params: &Value) -> CortexResult<(String, String)> {
    if let Some(id) = json_str(params, &["node_id", "target_node_id"]) {
        let node = ensure_node(app, id)?;
        return Ok((node.node_id, node.display_name));
    }
    let Some(target) = json_str(params, &["target", "name", "display_name"]) else {
        return Err(CortexError::InvalidInput(
            "target or node_id is required".into(),
        ));
    };
    if let Some(node) = app.engine.db.get_node(target)? {
        return Ok((node.node_id, node.display_name));
    }
    let normalized = normalize_term(target);
    if let Some(node) = app.engine.db.find_node_by_alias_norm(&normalized)? {
        return Ok((node.node_id, node.display_name));
    }
    let filters = SearchFilters {
        limit: Some(1),
        ..SearchFilters::default()
    };
    if let Some(node) = app.engine.search_kgb(target, &filters)?.into_iter().next() {
        return Ok((node.node_id, node.display_name));
    }
    Err(CortexError::NodeNotFound(target.to_string()))
}

fn ensure_node(app: &AppState, id: &str) -> CortexResult<cortex_core::types::NodeRecord> {
    app.engine
        .db
        .get_node(id)?
        .ok_or_else(|| CortexError::NodeNotFound(id.to_string()))
}

fn audit_entries(app: &AppState, limit: usize, offset: usize) -> CortexResult<Value> {
    json_of(&app.engine.db.list_audit_entries(limit, offset)?)
}

fn blocked_captures(app: &AppState, limit: usize, offset: usize) -> CortexResult<Value> {
    let runtime = lock_runtime(app)?;
    let page: Vec<BlockedEvent> = runtime
        .blocked
        .iter()
        .skip(offset)
        .take(limit)
        .cloned()
        .collect();
    json_of(&page)
}

fn ingest_snapshot(app: &AppState, snapshot: &WindowSnapshot) -> CortexResult<Value> {
    let now = if snapshot.observed_at_ms > 0 {
        snapshot.observed_at_ms
    } else {
        now_ms()
    };
    let paused_until = lock_runtime(app)?.paused_until_ms;
    if paused_until.is_some_and(|until| until > now) {
        push_block(
            app,
            &snapshot.bundle_id,
            &snapshot.app_name,
            "capture paused",
            snapshot.source_locator.clone(),
            now,
        )?;
        let session = app
            .engine
            .db
            .get_or_create_active_session(now, SESSION_GAP_MS)?;
        return Ok(json!({
            "blocked_reason": "capture paused",
            "active_session_id": session.session_id,
            "raw_token_count": 0,
            "stage1_candidate_spans": [],
            "promoted_or_updated": [],
            "suppressed_mastered_ids": [],
        }));
    }
    let outcome = app.engine.ingest_window_snapshot(snapshot)?;
    if let Some(reason) = outcome.blocked_reason.clone() {
        push_block(
            app,
            &snapshot.bundle_id,
            &snapshot.app_name,
            &reason,
            snapshot.source_locator.clone(),
            now,
        )?;
    } else {
        lock_runtime(app)?.last_success_ms = Some(now);
    }
    json_of(&outcome)
}

fn export_canvas_rest(app: &AppState, request: &CanvasBody) -> CortexResult<Value> {
    let target = nonempty(request.target_node_id.as_deref());
    let session = nonempty(request.session_id.as_deref());
    let (rel_path, canvas_json) = if let Some(node_id) = target {
        ensure_node(app, node_id)?;
        app.engine.export_learning_path_canvas(node_id)?
    } else if let Some(session_id) = session {
        app.engine.export_session_canvas(session_id)?
    } else {
        return Err(CortexError::InvalidInput(
            "session_id or target_node_id is required".into(),
        ));
    };
    Ok(json!({
        "rel_path": rel_path,
        "canvas_json": canvas_json,
    }))
}

fn seed_workspace(app: &AppState) -> CortexResult<Value> {
    let (seeded_nodes, seeded_edges, vault_files) = app.engine.seed_demo_workspace()?;
    Ok(json!({
        "seeded_nodes": seeded_nodes,
        "seeded_edges": seeded_edges,
        "vault_files": vault_files,
    }))
}

fn forget_rest(app: &AppState, request: &ForgetBody) -> CortexResult<Value> {
    if let Some(domain) = nonempty(request.domain_or_app.as_deref()) {
        return json_of(&app.engine.db.forget_domain_or_app(domain)?);
    }
    if let Some(minutes) = request.minutes {
        let since = now_ms().saturating_sub((minutes as i64).saturating_mul(60_000));
        return json_of(&app.engine.db.forget_since(since)?);
    }
    Err(CortexError::InvalidInput(
        "minutes or domain_or_app is required".into(),
    ))
}

fn forget_auto(app: &AppState, params: &Value) -> CortexResult<Value> {
    if let Some(domain) = json_str(params, &["domain_or_app", "identifier"]) {
        return json_of(&app.engine.db.forget_domain_or_app(domain)?);
    }
    if let Some(since) = json_i64(params, &["since_epoch_ms"]).map_err(invalid_input)? {
        if since < 0 {
            return Err(CortexError::InvalidInput(
                "since_epoch_ms must be >= 0".into(),
            ));
        }
        return json_of(&app.engine.db.forget_since(since)?);
    }
    if let Some(minutes) = json_u64(params, &["minutes"]).map_err(invalid_input)? {
        let since = now_ms().saturating_sub((minutes as i64).saturating_mul(60_000));
        return json_of(&app.engine.db.forget_since(since)?);
    }
    Err(CortexError::InvalidInput(
        "minutes, since_epoch_ms, or domain_or_app is required".into(),
    ))
}

fn frontier_queue(app: &AppState, limit: usize) -> CortexResult<Value> {
    let filters = SearchFilters {
        lifecycle_state: Some(LifecycleState::Frontier),
        limit: Some(limit),
        ..SearchFilters::default()
    };
    json_of(&app.engine.db.list_nodes(&filters)?)
}

fn frontier_today(app: &AppState) -> CortexResult<Value> {
    let filters = SearchFilters {
        lifecycle_state: Some(LifecycleState::Frontier),
        limit: Some(20),
        ..SearchFilters::default()
    };
    let frontier = app.engine.db.list_nodes(&filters)?;
    let debt = app.engine.get_knowledge_debt(12)?;
    let holes = app.engine.get_structural_holes(8)?;
    let sessions = app.engine.db.list_sessions(1)?;
    let canvas = sessions
        .first()
        .and_then(|session| session.canvas_rel_path.as_deref());
    let date = Utc::now().format("%Y-%m-%d").to_string();
    let markdown = obsidian::render_daily_briefing(&date, &frontier, &debt, &holes, canvas);
    let mut note_rel_path = None;
    if let Some(vault) = app.engine.vault.as_ref() {
        let absolute = vault.briefing_note_path(&date);
        match obsidian::atomic_write_file(&absolute, &markdown) {
            Ok(()) => {
                note_rel_path = absolute
                    .strip_prefix(&vault.vault_root)
                    .ok()
                    .map(|path| path.to_string_lossy().replace('\\', "/"));
            }
            Err(err) => tracing::warn!(error = %err, "daily briefing was not written"),
        }
    }
    Ok(json!({
        "date": date,
        "frontier": frontier,
        "knowledge_debt": debt,
        "note_rel_path": note_rel_path,
        "markdown": markdown,
    }))
}

fn refresh_synthesis(app: &AppState, node_id: &str) -> CortexResult<Value> {
    let node = ensure_node(app, node_id)?;
    let neighborhood = app.engine.db.get_neighborhood(node_id, 1)?;
    let spent = app.engine.db.monthly_spend_usd()?;
    match app.engine.enrichment.enrich_concept(&neighborhood, spent) {
        Ok(enriched) => {
            let status = if enriched.audit_entry.is_some() {
                EnrichmentStatus::Enriched
            } else {
                EnrichmentStatus::LocalOnly
            };
            app.engine.db.update_node_enrichment(
                node_id,
                &enriched.summary_short,
                &enriched.vault_bridge_md,
                status,
            )?;
            for item in &enriched.reading_items {
                app.engine.db.upsert_reading_item(item)?;
            }
            for (target_name, relation, rationale) in &enriched.suggested_edges {
                if let Ok(resolved) = app.engine.db.resolve_or_create_node(
                    target_name,
                    NodeType::Concept,
                    node.domain_tag.as_deref(),
                    None,
                    &[],
                ) {
                    if resolved.node.node_id != node_id {
                        let _ = app.engine.db.upsert_edge(
                            node_id,
                            &resolved.node.node_id,
                            *relation,
                            0.85,
                            0.85,
                            EdgeProvenance::GroundedSearch,
                            Some(rationale),
                        );
                    }
                }
            }
            if let Some(audit) = enriched.audit_entry {
                app.engine.db.insert_audit_entry(&audit)?;
            }
        }
        Err(err) => tracing::warn!(error = %err, "synthesis refresh used the existing summary"),
    }
    let _ = app.engine.sync_node_to_obsidian(node_id)?;
    let refreshed = ensure_node(app, node_id)?;
    let message = refreshed
        .summary_short
        .filter(|text| !text.trim().is_empty())
        .unwrap_or_else(|| format!("Synthesis refreshed for {}.", refreshed.display_name));
    Ok(Value::String(message))
}

fn session_pulse(app: &AppState) -> CortexResult<Value> {
    let now = now_ms();
    let (paused, last_block_ms, last_success_ms, blocked_reason) = {
        let runtime = lock_runtime(app)?;
        let reason = runtime.blocked.front().map(|event| event.reason.clone());
        (
            runtime.paused_until_ms.is_some_and(|until| until > now),
            runtime.last_block_ms,
            runtime.last_success_ms,
            reason,
        )
    };
    let recently_blocked = last_block_ms.is_some_and(|blocked_at| {
        now.saturating_sub(blocked_at) < 120_000
            && last_success_ms
                .map(|success_at| blocked_at > success_at)
                .unwrap_or(true)
    });
    let session = app.engine.db.list_sessions(1)?.into_iter().next();
    let observations = if let Some(session) = &session {
        app.engine
            .db
            .list_observations_for_session(&session.session_id)?
    } else {
        Vec::new()
    };
    let last_activity = session.as_ref().map(|record| {
        let mut last = record.started_at;
        if let Some(observed) = observations.iter().map(|obs| obs.observed_at).max() {
            last = last.max(observed);
        }
        if let Some(ended) = record.ended_at {
            last = last.max(ended);
        }
        last
    });
    let live = session
        .as_ref()
        .is_some_and(|record| record.ended_at.is_none())
        && last_activity.is_some_and(|ts| now.saturating_sub(ts) <= SESSION_GAP_MS);
    let presence = if paused {
        "paused"
    } else if recently_blocked {
        "blocked_app"
    } else if live {
        "active_local"
    } else {
        "offline"
    };
    let reason = if recently_blocked {
        blocked_reason
    } else {
        None
    };
    if !live {
        return Ok(json!({
            "presence": presence,
            "session": Value::Null,
            "focused_window": Value::Null,
            "co_active_windows": [],
            "live_concepts": [],
            "blocked_reason": reason,
            "selected_text": Value::Null,
            "session_id": Value::Null,
            "inferred_topic": Value::Null,
            "started_at": Value::Null,
            "windows": [],
            "concepts": [],
            "nodes": [],
        }));
    }
    let session = session.expect("live session");
    let windows = distinct_windows(&observations);
    let focused = windows
        .iter()
        .filter(|obs| obs.attention_role == cortex_core::types::AttentionRole::Focused)
        .max_by_key(|obs| obs.observed_at)
        .or_else(|| windows.iter().max_by_key(|obs| obs.observed_at));
    let focused_id = focused.map(|obs| obs.obs_id.as_str());
    let co_active: Vec<Value> = windows
        .iter()
        .filter(|obs| Some(obs.obs_id.as_str()) != focused_id)
        .map(pulse_window)
        .collect();
    let mut seen = HashSet::new();
    let mut concepts = Vec::new();
    for obs in observations.iter().rev() {
        if seen.insert(obs.node_id.clone()) {
            if let Some(node) = app.engine.db.get_node(&obs.node_id)? {
                concepts.push(node);
            }
        }
        if concepts.len() == 24 {
            break;
        }
    }
    let window_values: Vec<Value> = windows.iter().map(pulse_window).collect();
    let session_json = serde_json::to_value(&session)?;
    let concepts_json = serde_json::to_value(&concepts)?;
    Ok(json!({
        "presence": presence,
        "session": session_json,
        "focused_window": focused.map(pulse_window),
        "co_active_windows": co_active,
        "live_concepts": concepts_json.clone(),
        "blocked_reason": reason,
        "selected_text": Value::Null,
        "session_id": session.session_id,
        "inferred_topic": session.inferred_topic,
        "started_at": session.started_at,
        "windows": window_values,
        "concepts": concepts_json.clone(),
        "nodes": concepts_json,
    }))
}

fn distinct_windows(
    observations: &[cortex_core::types::ObservationRecord],
) -> Vec<cortex_core::types::ObservationRecord> {
    let mut windows: Vec<cortex_core::types::ObservationRecord> = Vec::new();
    for obs in observations {
        if let Some(existing) = windows.iter_mut().find(|item| {
            item.app_bundle_id == obs.app_bundle_id
                && item.window_title_redacted == obs.window_title_redacted
        }) {
            if obs.observed_at >= existing.observed_at {
                *existing = obs.clone();
            }
        } else {
            windows.push(obs.clone());
        }
    }
    windows
}

fn pulse_window(obs: &cortex_core::types::ObservationRecord) -> Value {
    json!({
        "bundle_id": obs.app_bundle_id,
        "app_bundle_id": obs.app_bundle_id,
        "app_name": obs.app_name,
        "window_title": obs.window_title_redacted,
        "window_title_redacted": obs.window_title_redacted,
        "role": obs.attention_role,
        "attention_role": obs.attention_role,
        "capture_tier": obs.capture_tier,
        "source_locator": obs.source_locator,
    })
}

fn set_pause(app: &AppState, until_epoch_ms: Option<i64>) -> CortexResult<Value> {
    let until = until_epoch_ms.filter(|ms| *ms > 0);
    let mut runtime = lock_runtime(app)?;
    runtime.paused_until_ms = until;
    if let Some(object) = runtime.preferences.as_object_mut() {
        match until {
            Some(ms) => {
                object.insert("paused_until_epoch_ms".to_string(), json!(ms));
            }
            None => {
                object.remove("paused_until_epoch_ms");
            }
        }
    }
    Ok(ok_value())
}

fn never_capture(
    app: &AppState,
    bundle: Option<String>,
    domain: Option<String>,
) -> CortexResult<Value> {
    let mut fresh_bundles = Vec::new();
    let mut fresh_domains = Vec::new();
    {
        let runtime = lock_runtime(app)?;
        if let Some(bundle) = bundle
            .as_ref()
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
        {
            if !runtime.applied_bundles.contains(bundle) {
                fresh_bundles.push(bundle.to_string());
            }
        }
        if let Some(domain) = domain
            .as_ref()
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
        {
            if !runtime.applied_domains.contains(domain) {
                fresh_domains.push(domain.to_string());
            }
        }
    }
    if !fresh_bundles.is_empty() || !fresh_domains.is_empty() {
        let mut firewall = lock_privacy(app)?;
        for bundle in &fresh_bundles {
            firewall.add_blocked_bundle(bundle);
        }
        for domain in &fresh_domains {
            firewall.add_blocked_domain(&wildcard_to_regex(domain));
        }
    }
    let mut runtime = lock_runtime(app)?;
    for bundle in fresh_bundles {
        runtime.applied_bundles.insert(bundle);
    }
    for domain in fresh_domains {
        runtime.applied_domains.insert(domain);
    }
    Ok(ok_value())
}

fn update_preferences(app: &AppState, prefs: &Value) -> CortexResult<Value> {
    apply_denylist(app, prefs)?;
    let until = prefs
        .get("paused_until_epoch_ms")
        .and_then(Value::as_i64)
        .filter(|ms| *ms > 0);
    let mut runtime = lock_runtime(app)?;
    runtime.paused_until_ms = until;
    runtime.preferences = prefs.clone();
    Ok(prefs.clone())
}

fn apply_denylist(app: &AppState, prefs: &Value) -> CortexResult<()> {
    let (bundles, domains) = preference_strings(prefs);
    let mut fresh_bundles = Vec::new();
    let mut fresh_domains = Vec::new();
    {
        let runtime = lock_runtime(app)?;
        for bundle in &bundles {
            if !runtime.applied_bundles.contains(bundle) {
                fresh_bundles.push(bundle.clone());
            }
        }
        for domain in &domains {
            if !runtime.applied_domains.contains(domain) {
                fresh_domains.push(domain.clone());
            }
        }
    }
    {
        let mut firewall = lock_privacy(app)?;
        for bundle in &fresh_bundles {
            firewall.add_blocked_bundle(bundle);
        }
        for domain in &fresh_domains {
            firewall.add_blocked_domain(&wildcard_to_regex(domain));
        }
    }
    let mut runtime = lock_runtime(app)?;
    for bundle in fresh_bundles {
        runtime.applied_bundles.insert(bundle);
    }
    for domain in fresh_domains {
        runtime.applied_domains.insert(domain);
    }
    Ok(())
}

fn invalid_input(err: ApiError) -> CortexError {
    CortexError::InvalidInput(err.to_string())
}

fn preference_strings(prefs: &Value) -> (Vec<String>, Vec<String>) {
    let mut bundles = Vec::new();
    let mut domains = Vec::new();
    if let Some(shield) = prefs.get("shield").and_then(Value::as_array) {
        for category in shield {
            let enabled = category
                .get("is_enabled")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            if !enabled {
                continue;
            }
            bundles.extend(string_list(category, "bundle_ids"));
            domains.extend(string_list(category, "domains"));
        }
    }
    bundles.extend(string_list(prefs, "custom_blocked_bundle_ids"));
    bundles.extend(string_list(prefs, "blocked_bundle_ids"));
    domains.extend(string_list(prefs, "custom_blocked_domains"));
    domains.extend(string_list(prefs, "blocked_domains"));
    bundles.sort();
    bundles.dedup();
    domains.sort();
    domains.dedup();
    (bundles, domains)
}

fn string_list(value: &Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    item.as_str()
                        .map(str::trim)
                        .filter(|text| !text.is_empty())
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

fn preference_payload(params: &Value) -> Value {
    if let Some(prefs) = params.get("preferences").filter(|value| value.is_object()) {
        return prefs.clone();
    }
    params.clone()
}

fn model_status(app: &AppState) -> Value {
    let config = app.engine.enrichment.config();
    let (model_name, message) = if config.provider.is_cloud() {
        (
            config.provider.resolved_model(),
            "Cloud enrichment is configured.".to_string(),
        )
    } else {
        (
            "air-gapped-local".to_string(),
            "Local synthesis is ready. No model download is required.".to_string(),
        )
    };
    json!({
        "phase": "ready",
        "model_name": model_name,
        "bytes_downloaded": 0,
        "bytes_total": 0,
        "message": message,
    })
}

fn inspect_highlight(app: &AppState, text: &str) -> CortexResult<Value> {
    let text = truncate_chars(text.trim(), 160);
    if text.is_empty() {
        return Ok(json!([]));
    }
    if let Some(node) = lexical_hit(app, &text)? {
        return json_of(&vec![node]);
    }
    let filters = SearchFilters {
        limit: Some(5),
        ..SearchFilters::default()
    };
    json_of(&app.engine.search_kgb(&text, &filters)?)
}

fn promote_highlight(app: &AppState, text: &str) -> CortexResult<Value> {
    let text = truncate_chars(text.trim(), 160);
    if text.is_empty() {
        return Err(CortexError::InvalidInput("text is required".into()));
    }
    let node_id = if let Some(node) = lexical_hit(app, &text)? {
        node.node_id
    } else {
        app.engine
            .db
            .resolve_or_create_node(&text, NodeType::Concept, None, None, &[])?
            .node
            .node_id
    };
    let promoted = app.engine.promote_node(&node_id, true)?;
    Ok(Value::String(promoted.vault_rel_path.unwrap_or_default()))
}

fn lexical_hit(app: &AppState, text: &str) -> CortexResult<Option<cortex_core::types::NodeRecord>> {
    if let Some(node) = app.engine.db.get_node(text)? {
        return Ok(Some(node));
    }
    let normalized = normalize_term(text);
    if let Some(node) = app.engine.db.find_node_by_alias_norm(&normalized)? {
        return Ok(Some(node));
    }
    for hit in app.engine.db.search_fts(text, 5)? {
        let name = normalize_term(&hit.display_name);
        if name == normalized || name.contains(&normalized) || normalized.contains(&name) {
            return Ok(Some(hit));
        }
    }
    Ok(None)
}

fn push_block(
    app: &AppState,
    bundle_id: &str,
    app_name: &str,
    reason: &str,
    source_locator: Option<String>,
    observed_at: i64,
) -> CortexResult<()> {
    let mut runtime = lock_runtime(app)?;
    runtime.blocked.push_front(BlockedEvent {
        event_id: format!(
            "blk_{observed_at}_{}",
            BLOCK_SEQ.fetch_add(1, Ordering::Relaxed)
        ),
        bundle_id: bundle_id.to_string(),
        app_name: app_name.to_string(),
        reason: reason.to_string(),
        source_locator,
        observed_at,
    });
    while runtime.blocked.len() > BLOCK_LOG_CAP {
        runtime.blocked.pop_back();
    }
    runtime.last_block_ms = Some(observed_at);
    Ok(())
}

fn lock_runtime(app: &AppState) -> CortexResult<MutexGuard<'_, RuntimeState>> {
    app.runtime
        .lock()
        .map_err(|_| CortexError::Internal("runtime lock poisoned".into()))
}

fn lock_privacy(app: &AppState) -> CortexResult<MutexGuard<'_, PrivacyFirewall>> {
    app.engine
        .privacy
        .lock()
        .map_err(|_| CortexError::Internal("privacy lock poisoned".into()))
}

async fn blocking<T, F>(state: &AppState, work: F) -> Result<T, ApiError>
where
    T: Send + 'static,
    F: FnOnce(&AppState) -> CortexResult<T> + Send + 'static,
{
    let state = state.clone();
    match tokio::task::spawn_blocking(move || work(&state)).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(err)) => Err(err.into()),
        Err(err) => Err(ApiError::internal(format!("background task failed: {err}"))),
    }
}

fn json_of<T: Serialize>(value: &T) -> CortexResult<Value> {
    Ok(serde_json::to_value(value)?)
}

fn ok_value() -> Value {
    json!({ "ok": true })
}

fn health_value() -> Value {
    json!({
        "ok": true,
        "service": SERVICE,
        "version": VERSION,
    })
}

fn health_rpc_value() -> Value {
    json!({
        "ok": true,
        "service": SERVICE,
        "version": VERSION,
        "engine": SERVICE,
    })
}

fn search_filters_from_query(query: &HashMap<String, String>) -> Result<SearchFilters, ApiError> {
    Ok(SearchFilters {
        node_type: parse_opt_enum(query, "node_type")?,
        lifecycle_state: parse_opt_enum(query, "lifecycle_state")?,
        mastery_state: parse_opt_enum(query, "mastery_state")?,
        domain_tag: query
            .get("domain_tag")
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty()),
        limit: Some(clamp_limit(query_u64(query, "limit")?, 25, 200)),
    })
}

fn search_filters_from_params(params: &Value) -> Result<SearchFilters, ApiError> {
    let mut filters = match params.get("filters") {
        Some(Value::Object(object)) => filters_from_map(object)?,
        None | Some(Value::Null) => SearchFilters::default(),
        Some(_) => return Err(ApiError::bad("filters must be an object")),
    };
    if let Some(limit) = json_u64(params, &["limit"])? {
        filters.limit = Some(clamp_limit(Some(limit), 25, 200));
    } else if let Some(limit) = filters.limit {
        filters.limit = Some(limit.min(200));
    } else {
        filters.limit = Some(25);
    }
    Ok(filters)
}

fn filters_from_map(object: &serde_json::Map<String, Value>) -> Result<SearchFilters, ApiError> {
    let limit = match object.get("limit") {
        None | Some(Value::Null) => None,
        Some(value) => Some(clamp_limit(Some(value_u64(value, "limit")?), 25, 200)),
    };
    Ok(SearchFilters {
        node_type: optional_enum(object.get("node_type"), "node_type")?,
        lifecycle_state: optional_enum(object.get("lifecycle_state"), "lifecycle_state")?,
        mastery_state: optional_enum(object.get("mastery_state"), "mastery_state")?,
        domain_tag: object
            .get("domain_tag")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string),
        limit,
    })
}

fn optional_enum<T>(value: Option<&Value>, label: &str) -> Result<Option<T>, ApiError>
where
    T: std::str::FromStr<Err = String>,
{
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                trimmed.parse().map(Some).map_err(ApiError::bad)
            }
        }
        Some(_) => Err(ApiError::bad(format!("invalid {label}"))),
    }
}

fn parse_snapshot(params: &Value) -> Result<WindowSnapshot, ApiError> {
    let mut source = params
        .get("snapshot")
        .cloned()
        .unwrap_or_else(|| params.clone());
    fill_null(&mut source, &["source_locator", "selected_text"]);
    serde_json::from_value(source)
        .map_err(|err| ApiError::bad(format!("invalid window snapshot: {err}")))
}

fn parse_batch(params: &Value) -> Result<cortex_core::types::MlxConceptExtraction, ApiError> {
    let mut source = params
        .get("batch")
        .cloned()
        .unwrap_or_else(|| params.clone());
    fill_null(&mut source, &["source_locator"]);
    if let Some(concepts) = source.get_mut("concepts").and_then(Value::as_array_mut) {
        for concept in concepts {
            fill_null(concept, &["domain_tag", "sense_disambig"]);
        }
    }
    serde_json::from_value(source)
        .map_err(|err| ApiError::bad(format!("invalid mlx extraction: {err}")))
}

fn fill_null(value: &mut Value, keys: &[&str]) {
    let Some(object) = value.as_object_mut() else {
        return;
    };
    for key in keys {
        object.entry((*key).to_string()).or_insert(Value::Null);
    }
}

fn optional_node_limit(params: &Value) -> Result<Option<usize>, ApiError> {
    match params.get("node_limit") {
        None | Some(Value::Null) => Ok(None),
        Some(value) => Ok(Some(clamp_limit(
            Some(value_u64(value, "node_limit")?),
            0,
            10_000,
        ))),
    }
}

fn parse_json<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, ApiError> {
    if body.iter().all(|byte| byte.is_ascii_whitespace()) {
        return Err(ApiError::bad("JSON body is required"));
    }
    serde_json::from_slice(body).map_err(|err| ApiError::bad(format!("invalid JSON: {err}")))
}

fn parse_object(body: &[u8]) -> Result<Value, ApiError> {
    if body.iter().all(|byte| byte.is_ascii_whitespace()) {
        return Ok(json!({}));
    }
    let value: Value = serde_json::from_slice(body)
        .map_err(|err| ApiError::bad(format!("invalid JSON: {err}")))?;
    match value {
        Value::Null => Ok(json!({})),
        Value::Object(_) => Ok(value),
        _ => Err(ApiError::bad("JSON body must be an object")),
    }
}

fn require_str(params: &Value, keys: &[&str], label: &str) -> Result<String, ApiError> {
    json_str(params, keys)
        .map(str::to_string)
        .ok_or_else(|| ApiError::bad(format!("{label} is required")))
}

fn require_i64(params: &Value, keys: &[&str], label: &str) -> Result<i64, ApiError> {
    let Some(value) = keys.iter().find_map(|key| params.get(*key)) else {
        return Err(ApiError::bad(format!("{label} is required")));
    };
    let parsed = value_i64(value, label)?;
    if parsed < 0 {
        return Err(ApiError::bad(format!("{label} must be >= 0")));
    }
    Ok(parsed)
}

fn json_str<'a>(value: &'a Value, keys: &[&str]) -> Option<&'a str> {
    for key in keys {
        if let Some(text) = value.get(*key).and_then(Value::as_str) {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
    }
    None
}

fn json_bool(value: &Value, key: &str) -> Option<bool> {
    match value.get(key)? {
        Value::Bool(flag) => Some(*flag),
        Value::Number(number) => number.as_u64().map(|raw| raw != 0),
        Value::String(text) => match text.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => Some(true),
            "false" | "0" | "no" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

fn json_u64(value: &Value, keys: &[&str]) -> Result<Option<u64>, ApiError> {
    for key in keys {
        if let Some(raw) = value.get(*key) {
            if raw.is_null() {
                return Ok(None);
            }
            return Ok(Some(value_u64(raw, key)?));
        }
    }
    Ok(None)
}

fn json_i64(value: &Value, keys: &[&str]) -> Result<Option<i64>, ApiError> {
    for key in keys {
        if let Some(raw) = value.get(*key) {
            if raw.is_null() {
                return Ok(None);
            }
            return Ok(Some(value_i64(raw, key)?));
        }
    }
    Ok(None)
}

fn value_u64(value: &Value, label: &str) -> Result<u64, ApiError> {
    if let Some(number) = value.as_u64() {
        return Ok(number);
    }
    if let Some(text) = value.as_str() {
        return text
            .trim()
            .parse::<u64>()
            .map_err(|_| ApiError::bad(format!("invalid {label}")));
    }
    Err(ApiError::bad(format!("invalid {label}")))
}

fn value_i64(value: &Value, label: &str) -> Result<i64, ApiError> {
    if let Some(number) = value.as_i64() {
        return Ok(number);
    }
    if let Some(text) = value.as_str() {
        return text
            .trim()
            .parse::<i64>()
            .map_err(|_| ApiError::bad(format!("invalid {label}")));
    }
    Err(ApiError::bad(format!("invalid {label}")))
}

fn parse_opt_enum<T>(query: &HashMap<String, String>, key: &str) -> Result<Option<T>, ApiError>
where
    T: std::str::FromStr<Err = String>,
{
    match query
        .get(key)
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
    {
        None => Ok(None),
        Some(raw) => raw.parse().map(Some).map_err(ApiError::bad),
    }
}

fn query_u64(query: &HashMap<String, String>, key: &str) -> Result<Option<u64>, ApiError> {
    match query
        .get(key)
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
    {
        None => Ok(None),
        Some(raw) => raw
            .parse::<u64>()
            .map(Some)
            .map_err(|_| ApiError::bad(format!("invalid {key}"))),
    }
}

fn clamp_limit(value: Option<u64>, default: usize, max: usize) -> usize {
    let chosen = value
        .and_then(|raw| usize::try_from(raw).ok())
        .unwrap_or(default);
    chosen.min(max)
}

fn depth_or(value: Option<u64>, default: u8) -> u8 {
    match value {
        None => default.min(6),
        Some(raw) => raw.min(6) as u8,
    }
}

fn nonempty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|text| !text.is_empty())
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (index, character) in text.chars().enumerate() {
        if index >= max_chars {
            break;
        }
        out.push(character);
    }
    out
}

fn value_error(value: &Value) -> String {
    value
        .get("error")
        .and_then(Value::as_str)
        .unwrap_or("request failed")
        .to_string()
}

fn api_parts(path: &str) -> Option<Vec<String>> {
    let path = if path.len() > 1 {
        path.trim_end_matches('/')
    } else {
        path
    };
    if path == "/api" {
        return Some(Vec::new());
    }
    let rest = path.strip_prefix("/api/")?;
    if rest.is_empty() {
        return Some(Vec::new());
    }
    Some(
        rest.split('/')
            .map(|segment| percent_decode(segment, false))
            .collect(),
    )
}

fn parse_query(raw: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if raw.is_empty() {
        return map;
    }
    for pair in raw.split('&') {
        if pair.is_empty() {
            continue;
        }
        let mut parts = pair.splitn(2, '=');
        let key = percent_decode(parts.next().unwrap_or(""), true);
        let value = percent_decode(parts.next().unwrap_or(""), true);
        if !key.is_empty() {
            map.insert(key, value);
        }
    }
    map
}

fn percent_decode(input: &str, plus_as_space: bool) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' if plus_as_space => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = &input[index + 1..index + 3];
                if let Ok(value) = u8::from_str_radix(hex, 16) {
                    out.push(value);
                    index += 3;
                } else {
                    out.push(b'%');
                    index += 1;
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn vault_candidates(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    let forward = trimmed.replace('\\', "/");
    let no_dot = forward.strip_prefix("./").unwrap_or(&forward).to_string();
    let no_lead = forward.trim_start_matches('/').to_string();
    let mut out = vec![trimmed.to_string(), forward, no_dot, no_lead];
    out.retain(|item| !item.is_empty());
    out.sort();
    out.dedup();
    out
}

fn wildcard_to_regex(pattern: &str) -> String {
    let mut regex = String::from("(?i)");
    for character in pattern.chars() {
        match character {
            '*' => regex.push_str(".*"),
            '?' => regex.push('.'),
            '.' | '+' | '(' | ')' | '|' | '^' | '$' | '[' | ']' | '{' | '}' | '\\' => {
                regex.push('\\');
                regex.push(character);
            }
            other => regex.push(other),
        }
    }
    regex
}

fn expand_home(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if text == "~" {
        return home_dir();
    }
    if let Some(rest) = text.strip_prefix("~/") {
        return home_dir().join(rest);
    }
    path.to_path_buf()
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn json_end(buf: &[u8]) -> Option<usize> {
    let mut index = 0;
    while index < buf.len() && buf[index].is_ascii_whitespace() {
        index += 1;
    }
    if index >= buf.len() {
        return None;
    }
    let opener = buf[index];
    if opener != b'{' && opener != b'[' {
        return None;
    }
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    for (offset, byte) in buf[index..].iter().copied().enumerate() {
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'{' | b'[' => depth += 1,
            b'}' | b']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(index + offset + 1);
                }
            }
            _ => {}
        }
    }
    None
}

fn start_uds(
    cli: &Cli,
    state: AppState,
    shutdown: tokio::sync::watch::Receiver<bool>,
) -> anyhow::Result<()> {
    #[cfg(unix)]
    {
        bind_uds(cli, state, shutdown)
    }
    #[cfg(not(unix))]
    {
        drop(shutdown);
        drop(state);
        if cli.uds.is_some() {
            tracing::warn!("--uds requires a unix platform; socket listener was not started");
        }
        Ok(())
    }
}

#[cfg(unix)]
fn bind_uds(
    cli: &Cli,
    state: AppState,
    shutdown: tokio::sync::watch::Receiver<bool>,
) -> anyhow::Result<()> {
    let Some(raw) = cli.uds.as_ref() else {
        drop(shutdown);
        return Ok(());
    };
    let path = expand_home(raw);
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("create socket directory {}", parent.display()))?;
        }
    }
    if path.exists() {
        if path.is_dir() {
            bail!("{} is a directory, not a socket path", path.display());
        }
        std::fs::remove_file(&path)
            .with_context(|| format!("remove stale socket {}", path.display()))?;
    }
    let listener = tokio::net::UnixListener::bind(&path)
        .with_context(|| format!("bind unix socket {}", path.display()))?;
    tighten_socket(&path);
    tracing::info!(path = %path.display(), "unix socket listening");
    tokio::spawn(async move {
        accept_uds(listener, path, state, shutdown).await;
    });
    Ok(())
}

#[cfg(unix)]
fn tighten_socket(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let perms = std::fs::Permissions::from_mode(0o600);
    if let Err(err) = std::fs::set_permissions(path, perms) {
        tracing::warn!(error = %err, "could not set socket permissions");
    }
}

#[cfg(unix)]
async fn accept_uds(
    listener: tokio::net::UnixListener,
    path: PathBuf,
    state: AppState,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) {
    loop {
        tokio::select! {
            biased;
            changed = shutdown.changed() => {
                if changed.is_err() || *shutdown.borrow() {
                    break;
                }
            }
            accepted = listener.accept() => {
                match accepted {
                    Ok((stream, _)) => {
                        let state = state.clone();
                        tokio::spawn(async move {
                            if let Err(err) = handle_uds_connection(stream, state).await {
                                tracing::debug!(error = %err, "unix socket request ended");
                            }
                        });
                    }
                    Err(err) => {
                        tracing::warn!(error = %err, "unix socket accept failed");
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                }
            }
        }
    }
    if let Err(err) = std::fs::remove_file(&path) {
        if err.kind() != std::io::ErrorKind::NotFound {
            tracing::warn!(error = %err, path = %path.display(), "could not remove unix socket");
        }
    }
}

#[cfg(unix)]
async fn handle_uds_connection(
    stream: tokio::net::UnixStream,
    state: AppState,
) -> anyhow::Result<()> {
    tokio::time::timeout(UDS_TIMEOUT, uds_exchange(stream, state))
        .await
        .map_err(|_| anyhow::anyhow!("unix socket request timed out"))?
}

#[cfg(unix)]
async fn uds_exchange(mut stream: tokio::net::UnixStream, state: AppState) -> anyhow::Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 8192];
    let incoming = loop {
        if let Some(parsed) = decode_incoming(&buf)? {
            break parsed;
        }
        let read = stream.read(&mut tmp).await?;
        if read == 0 {
            if let Some(parsed) = decode_incoming(&buf)? {
                break parsed;
            }
            bail!("connection closed before a complete request");
        }
        buf.extend_from_slice(&tmp[..read]);
        if buf.len() > MAX_BODY + 65_536 {
            bail!("request too large");
        }
    };
    let response = respond_incoming(&state, incoming).await;
    stream.write_all(&response).await?;
    stream.flush().await?;
    let _ = stream.shutdown().await;
    Ok(())
}

enum SocketKind {
    Json,
    Http,
    Bad,
}

enum Incoming {
    Http(HttpMessage),
    Json(Vec<u8>),
}

struct HttpMessage {
    method: String,
    path: String,
    query: HashMap<String, String>,
    body: Vec<u8>,
}

fn decode_incoming(buf: &[u8]) -> anyhow::Result<Option<Incoming>> {
    match leading_kind(buf) {
        None => Ok(None),
        Some(SocketKind::Bad) => bail!("unrecognized socket protocol"),
        Some(SocketKind::Json) => {
            if let Some(end) = json_end(buf) {
                Ok(Some(Incoming::Json(buf[..end].to_vec())))
            } else {
                Ok(None)
            }
        }
        Some(SocketKind::Http) => parse_http(buf),
    }
}

fn leading_kind(buf: &[u8]) -> Option<SocketKind> {
    let mut index = 0;
    while index < buf.len() && buf[index].is_ascii_whitespace() {
        index += 1;
    }
    if index >= buf.len() {
        return None;
    }
    match buf[index] {
        b'{' | b'[' => Some(SocketKind::Json),
        byte if byte.is_ascii_uppercase() => Some(SocketKind::Http),
        _ => Some(SocketKind::Bad),
    }
}

fn parse_http(buf: &[u8]) -> anyhow::Result<Option<Incoming>> {
    let Some(header_end) = find_header_end(buf) else {
        return Ok(None);
    };
    let header = std::str::from_utf8(&buf[..header_end])
        .map_err(|_| anyhow::anyhow!("socket HTTP headers are not utf-8"))?;
    let mut lines = header.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let mut pieces = request_line.split_whitespace();
    let method = pieces
        .next()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| anyhow::anyhow!("missing HTTP method"))?
        .to_string();
    let target = pieces.next().unwrap_or("/").to_string();
    let mut content_length = 0usize;
    let mut chunked = false;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.trim().eq_ignore_ascii_case("content-length") {
            content_length = value.trim().parse().unwrap_or(0);
        } else if name.trim().eq_ignore_ascii_case("transfer-encoding")
            && value.to_ascii_lowercase().contains("chunked")
        {
            chunked = true;
        }
    }
    if chunked {
        bail!("chunked transfer encoding is not supported on the unix socket");
    }
    if content_length > MAX_BODY {
        bail!("request too large");
    }
    let body_start = header_end + 4;
    if buf.len() < body_start + content_length {
        return Ok(None);
    }
    let (path, query) = split_target(&target);
    Ok(Some(Incoming::Http(HttpMessage {
        method,
        path,
        query,
        body: buf[body_start..body_start + content_length].to_vec(),
    })))
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|window| window == b"\r\n\r\n")
}

fn split_target(target: &str) -> (String, HashMap<String, String>) {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let path = percent_decode(path, false);
    let path = if path.is_empty() {
        "/".to_string()
    } else {
        path
    };
    (path, parse_query(query))
}

async fn respond_incoming(state: &AppState, incoming: Incoming) -> Vec<u8> {
    match incoming {
        Incoming::Json(bytes) => {
            let envelope = process_rpc(state, &bytes).await;
            let mut body = serde_json::to_vec(&envelope).unwrap_or_else(|_| b"{}".to_vec());
            body.push(b'\n');
            body
        }
        Incoming::Http(message) => {
            if message.method.eq_ignore_ascii_case("OPTIONS") {
                return http_bytes(StatusCode::NO_CONTENT, b"", "text/plain");
            }
            if message.path == "/rpc" {
                if !message.method.eq_ignore_ascii_case("POST") {
                    let body = serde_json::to_vec(&json!({"error": "method not allowed"}))
                        .unwrap_or_else(|_| b"{}".to_vec());
                    return http_bytes(StatusCode::METHOD_NOT_ALLOWED, &body, "application/json");
                }
                let envelope = process_rpc(state, &message.body).await;
                let body = serde_json::to_vec(&envelope).unwrap_or_else(|_| b"{}".to_vec());
                return http_bytes(StatusCode::OK, &body, "application/json");
            }
            let (status, value) = match_rest(
                state,
                &message.method,
                &message.path,
                &message.query,
                &message.body,
            )
            .await;
            let body = serde_json::to_vec(&value).unwrap_or_else(|_| b"{}".to_vec());
            http_bytes(status, &body, "application/json")
        }
    }
}

fn http_bytes(status: StatusCode, body: &[u8], content_type: &str) -> Vec<u8> {
    let reason = status.canonical_reason().unwrap_or("OK");
    let header = format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {len}\r\nConnection: close\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\n\r\n",
        code = status.as_u16(),
        len = body.len(),
    );
    let mut out = header.into_bytes();
    out.extend_from_slice(body);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_decoding_handles_plus_and_hex() {
        assert_eq!(percent_decode("a%2Fb+c", true), "a/b c");
        assert_eq!(percent_decode("a+b", false), "a+b");
        assert_eq!(percent_decode("%zz", false), "%zz");
    }

    #[test]
    fn json_end_respects_strings() {
        let raw = br#"{"note":"}"} trailing"#;
        let end = json_end(raw).unwrap();
        assert_eq!(&raw[..end], br#"{"note":"}"}"#);
        assert!(json_end(br#"{"a":"#).is_none());
    }

    #[test]
    fn api_parts_do_not_treat_application_as_api() {
        assert!(api_parts("/application").is_none());
        assert_eq!(
            api_parts("/api/nodes/by-path").unwrap(),
            vec!["nodes".to_string(), "by-path".to_string()]
        );
        assert_eq!(
            api_parts("/api/nodes/abc%2Fdef").unwrap(),
            vec!["nodes".to_string(), "abc/def".to_string()]
        );
    }

    #[test]
    fn vault_candidates_normalize_slashes() {
        let candidates = vault_candidates(" ./Notes\\Foo.md ");
        assert!(candidates.iter().any(|item| item == "Notes/Foo.md"));
    }

    #[test]
    fn wildcard_escapes_dots() {
        assert_eq!(wildcard_to_regex("*.bank.com"), "(?i).*\\.bank\\.com");
    }

    #[test]
    fn health_shape_matches_studio() {
        let value = health_value();
        assert_eq!(value["ok"], json!(true));
        assert_eq!(value["service"], json!(SERVICE));
        assert_eq!(value["version"], json!(VERSION));
    }

    #[test]
    fn search_filters_accept_swift_omitted_optionals() {
        let params = json!({
            "query": "attention",
            "filters": { "limit": 5, "lifecycle_state": "frontier" }
        });
        let filters = search_filters_from_params(&params).unwrap();
        assert_eq!(filters.limit, Some(5));
        assert!(filters.node_type.is_none());
        assert_eq!(
            filters.lifecycle_state,
            Some(cortex_core::types::LifecycleState::Frontier)
        );
    }

    #[test]
    fn snapshot_accepts_omitted_optionals() {
        let params = json!({
            "snapshot": {
                "bundle_id": "com.example.App",
                "app_name": "Example",
                "window_title": "Notes",
                "role": "focused",
                "capture_tier": "ax_tree",
                "dwell_sec": 3,
                "switch_count": 0,
                "is_private_window": false,
                "viewport_text": "hello",
                "observed_at_ms": 1
            }
        });
        let snapshot = parse_snapshot(&params).unwrap();
        assert!(snapshot.source_locator.is_none());
        assert!(snapshot.selected_text.is_none());
        assert_eq!(snapshot.bundle_id, "com.example.App");
    }
}
