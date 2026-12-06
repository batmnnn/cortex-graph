//! Local MCP stdio server for the Cortex OS Knowledge Graph Base.
//!
//! Speaks MCP over newline-delimited JSON-RPC 2.0 on stdin/stdout (the spec
//! transport). A `Content-Length` header frame is also accepted so LSP-style
//! clients can connect. Logs go to stderr; stdout carries only protocol
//! messages.
//!
//! The six PRD tools are thin wrappers over [`CortexEngine`].

use std::path::PathBuf;

use anyhow::Context;
use clap::Parser;
use cortex_core::error::CortexError;
use cortex_core::obsidian::ObsidianVaultConfig;
use cortex_core::types::{normalize_term, MasteryState, NodeRecord, NodeType, SearchFilters};
use cortex_core::{CortexConfig, CortexEngine};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

const SERVER_NAME: &str = "cortex-mcp";
const PROTOCOL_VERSIONS: &[&str] = &["2024-11-05", "2025-03-26", "2025-06-18"];
const LATEST_PROTOCOL: &str = "2025-06-18";
const MAX_MESSAGE_BYTES: usize = 8 * 1024 * 1024;

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const SERVER_NOT_INITIALIZED: i64 = -32002;

const TOOL_SEARCH: &str = "kgb.search_concepts";
const TOOL_NEIGHBORHOOD: &str = "kgb.get_neighborhood";
const TOOL_SESSION: &str = "kgb.get_active_session";
const TOOL_PATH: &str = "kgb.find_learning_path";
const TOOL_DEBT: &str = "kgb.get_knowledge_debt";
const TOOL_PROMOTE: &str = "kgb.promote_concept";

const INSTRUCTIONS: &str = "\
Cortex OS Knowledge Graph Base, queried through the local engine. \
kgb.search_concepts is hybrid full-text and vector search (optional mastery_state and limit). \
kgb.get_neighborhood returns the typed subgraph, vault bridges, and provenance around a node_id. \
kgb.get_active_session returns the open multi-window work session, its concepts, and its projects. \
kgb.find_learning_path accepts a node_id or a concept name and returns the prerequisite chain from the mastered frontier. \
kgb.get_knowledge_debt lists recurring unmastered concepts. \
kgb.promote_concept promotes a radar or frontier node and can trigger synthesis.";

#[derive(Debug, Parser)]
#[command(
    name = SERVER_NAME,
    version,
    about = "MCP JSON-RPC 2.0 stdio server for the Cortex OS Knowledge Graph Base"
)]
struct Cli {
    /// SQLite Knowledge Graph Base. Defaults to ~/.cortex/cortex_kgb.sqlite.
    #[arg(long, value_name = "PATH")]
    db: Option<PathBuf>,

    /// Obsidian vault root. Promotions write two-zone notes into this vault.
    #[arg(long, value_name = "PATH")]
    vault: Option<PathBuf>,
}

#[derive(Debug, Deserialize)]
struct InitializeParams {
    #[serde(rename = "protocolVersion")]
    protocol_version: Option<String>,
    #[serde(rename = "clientInfo")]
    client_info: Option<ClientInfo>,
}

#[derive(Debug, Deserialize)]
struct ClientInfo {
    name: String,
    version: String,
}

#[derive(Debug, Default, Deserialize)]
struct ListToolsParams {
    cursor: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ToolCallParams {
    name: String,
    #[serde(default)]
    arguments: Option<Value>,
}

struct ToolError {
    message: String,
}

impl ToolError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl From<CortexError> for ToolError {
    fn from(err: CortexError) -> Self {
        Self {
            message: err.to_string(),
        }
    }
}

impl From<serde_json::Error> for ToolError {
    fn from(err: serde_json::Error) -> Self {
        Self {
            message: format!("Failed to serialize tool result: {err}"),
        }
    }
}

struct McpServer {
    engine: CortexEngine,
    initialized: bool,
}

impl McpServer {
    fn new(engine: CortexEngine) -> Self {
        Self {
            engine,
            initialized: false,
        }
    }

    fn handle_raw(&mut self, raw: &str) -> Option<Value> {
        match serde_json::from_str::<Value>(raw) {
            Ok(message) => self.handle_message(message),
            Err(_) => Some(rpc_error(Value::Null, PARSE_ERROR, "Parse error")),
        }
    }

    fn handle_message(&mut self, message: Value) -> Option<Value> {
        if message.is_array() {
            return Some(rpc_error(
                Value::Null,
                INVALID_REQUEST,
                "JSON-RPC batches are not supported",
            ));
        }
        let Some(object) = message.as_object() else {
            return Some(rpc_error(
                Value::Null,
                INVALID_REQUEST,
                "JSON-RPC request must be an object",
            ));
        };

        let has_id = object.contains_key("id");
        let id = object.get("id").cloned().unwrap_or(Value::Null);
        if has_id && !is_valid_id(&id) {
            return Some(rpc_error(
                Value::Null,
                INVALID_REQUEST,
                "JSON-RPC id must be a string, number, or null",
            ));
        }

        let jsonrpc_ok = object.get("jsonrpc").and_then(Value::as_str) == Some("2.0");
        let method = object.get("method").and_then(Value::as_str);
        let params = object.get("params");

        if !jsonrpc_ok || method.is_none() {
            if has_id {
                return Some(rpc_error(id, INVALID_REQUEST, "Invalid JSON-RPC request"));
            }
            return None;
        }
        let method = method.expect("checked above");

        if !has_id {
            self.dispatch_notification(method);
            return None;
        }
        Some(self.dispatch_request(method, id, params))
    }

    fn dispatch_notification(&mut self, method: &str) {
        if is_initialized_notification(method) {
            self.initialized = true;
        }
    }

    fn dispatch_request(&mut self, method: &str, id: Value, params: Option<&Value>) -> Value {
        if is_initialized_notification(method) {
            self.initialized = true;
            return rpc_ok(id, json!({}));
        }
        match method {
            "initialize" => self.initialize(id, params),
            "ping" => rpc_ok(id, json!({})),
            other if !self.initialized => rpc_error(
                id,
                SERVER_NOT_INITIALIZED,
                format!("Server not initialized; cannot handle `{other}`"),
            ),
            "tools/list" => self.tools_list(id, params),
            "tools/call" => self.tools_call(id, params),
            other => rpc_error(id, METHOD_NOT_FOUND, format!("Method not found: {other}")),
        }
    }

    fn initialize(&mut self, id: Value, params: Option<&Value>) -> Value {
        let params = match object_params(params) {
            Ok(value) => value,
            Err(message) => return rpc_error(id, INVALID_PARAMS, message),
        };
        let parsed: InitializeParams = match serde_json::from_value(params) {
            Ok(parsed) => parsed,
            Err(err) => {
                return rpc_error(
                    id,
                    INVALID_PARAMS,
                    format!("Invalid initialize params: {err}"),
                );
            }
        };
        if let Some(info) = &parsed.client_info {
            eprintln!(
                "cortex-mcp client connected: {} {}",
                info.name, info.version
            );
        }
        let protocol = negotiate_protocol(parsed.protocol_version.as_deref());
        rpc_ok(
            id,
            json!({
                "protocolVersion": protocol,
                "capabilities": {
                    "tools": { "listChanged": false }
                },
                "serverInfo": {
                    "name": SERVER_NAME,
                    "version": env!("CARGO_PKG_VERSION"),
                },
                "instructions": INSTRUCTIONS,
            }),
        )
    }

    fn tools_list(&self, id: Value, params: Option<&Value>) -> Value {
        let params = match object_params(params) {
            Ok(value) => value,
            Err(message) => return rpc_error(id, INVALID_PARAMS, message),
        };
        let parsed: ListToolsParams = match serde_json::from_value(params) {
            Ok(parsed) => parsed,
            Err(err) => {
                return rpc_error(
                    id,
                    INVALID_PARAMS,
                    format!("Invalid tools/list params: {err}"),
                );
            }
        };
        if parsed
            .cursor
            .as_deref()
            .is_some_and(|cursor| !cursor.is_empty())
        {
            return rpc_ok(id, json!({ "tools": [] }));
        }
        rpc_ok(id, json!({ "tools": tool_catalog() }))
    }

    fn tools_call(&self, id: Value, params: Option<&Value>) -> Value {
        let params = match object_params(params) {
            Ok(value) => value,
            Err(message) => return rpc_error(id, INVALID_PARAMS, message),
        };
        let parsed: ToolCallParams = match serde_json::from_value(params) {
            Ok(parsed) => parsed,
            Err(err) => {
                return rpc_error(
                    id,
                    INVALID_PARAMS,
                    format!("Invalid tools/call params: {err}"),
                );
            }
        };
        let name = parsed.name.trim();
        if name.is_empty() {
            return rpc_error(id, INVALID_PARAMS, "tools/call requires a tool name");
        }
        let arguments = match parsed.arguments {
            None | Some(Value::Null) => json!({}),
            Some(value) if value.is_object() => value,
            Some(_) => return rpc_ok(id, tool_failure("`arguments` must be a JSON object")),
        };
        let result = match call_tool(&self.engine, name, &arguments) {
            Ok(payload) => tool_success(payload),
            Err(err) => tool_failure(&err.message),
        };
        rpc_ok(id, result)
    }
}

fn is_initialized_notification(method: &str) -> bool {
    method == "notifications/initialized" || method == "initialized"
}

fn negotiate_protocol(requested: Option<&str>) -> String {
    match requested {
        Some(version)
            if PROTOCOL_VERSIONS
                .iter()
                .any(|supported| *supported == version) =>
        {
            version.to_string()
        }
        _ => LATEST_PROTOCOL.to_string(),
    }
}

fn is_valid_id(id: &Value) -> bool {
    matches!(id, Value::Null | Value::String(_) | Value::Number(_))
}

fn rpc_ok(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    })
}

fn rpc_error(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message.into(),
        }
    })
}

fn object_params(params: Option<&Value>) -> Result<Value, String> {
    match params {
        None | Some(Value::Null) => Ok(json!({})),
        Some(Value::Object(map)) => Ok(Value::Object(map.clone())),
        Some(_) => Err("params must be a JSON object".into()),
    }
}

fn tool_success(payload: Value) -> Value {
    let text = render_payload(&payload);
    json!({
        "content": [{ "type": "text", "text": text }],
        "structuredContent": payload,
        "isError": false,
    })
}

fn tool_failure(message: &str) -> Value {
    json!({
        "content": [{ "type": "text", "text": message }],
        "isError": true,
    })
}

fn render_payload(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
}

fn to_json(value: impl serde::Serialize) -> Result<Value, ToolError> {
    Ok(serde_json::to_value(value)?)
}

fn tool_catalog() -> Vec<Value> {
    let mastery = json!({
        "type": "string",
        "description": "Optional mastery filter.",
        "enum": ["unseen", "encountered", "learning", "applied", "mastered", "fading"],
    });
    vec![
        tool_def(
            TOOL_SEARCH,
            "Search concepts",
            "Hybrid FTS5 and vector search across the personal Knowledge Graph Base.",
            schema(
                json!({
                    "query": string_prop("Free-text query matched against names, aliases, summaries, and domain tags."),
                    "limit": integer_prop("Maximum concepts to return. Defaults to 25.", 1, 100),
                    "mastery_state": mastery,
                }),
                &["query"],
            ),
            true,
        ),
        tool_def(
            TOOL_NEIGHBORHOOD,
            "Get neighborhood",
            "Typed subgraph around a node, including vault bridges, reading items, and provenance.",
            schema(
                json!({
                    "node_id": string_prop("Knowledge Graph node id."),
                    "depth": integer_prop("Hop distance in either direction. Defaults to 2.", 0, 8),
                }),
                &["node_id"],
            ),
            true,
        ),
        tool_def(
            TOOL_SESSION,
            "Get active session",
            "Current multi-window work session, its concepts, linked projects, and observations.",
            schema(json!({}), &[]),
            true,
        ),
        tool_def(
            TOOL_PATH,
            "Find learning path",
            "Shortest prerequisite chain from the mastered frontier to a concept. target_concept may be a node_id or a concept name.",
            schema(
                json!({
                    "target_concept": string_prop("Node id or concept display name, for example \"KZG Polynomial Commitments\"."),
                }),
                &["target_concept"],
            ),
            true,
        ),
        tool_def(
            TOOL_DEBT,
            "Get knowledge debt",
            "Recurring concepts that have been seen across apps and are still unmastered.",
            schema(
                json!({
                    "limit": integer_prop("Maximum debt items to return. Defaults to 10.", 1, 100),
                }),
                &[],
            ),
            true,
        ),
        tool_def(
            TOOL_PROMOTE,
            "Promote concept",
            "Promote a radar or frontier concept into the vault. Synthesis runs unless trigger_enrichment is false.",
            schema(
                json!({
                    "node_id": string_prop("Knowledge Graph node id to promote."),
                    "trigger_enrichment": {
                        "type": "boolean",
                        "description": "Run local synthesis after promotion. Defaults to true.",
                    },
                }),
                &["node_id"],
            ),
            false,
        ),
    ]
}

fn tool_def(
    name: &str,
    title: &str,
    description: &str,
    input_schema: Value,
    read_only: bool,
) -> Value {
    json!({
        "name": name,
        "title": title,
        "description": description,
        "inputSchema": input_schema,
        "annotations": {
            "title": title,
            "readOnlyHint": read_only,
            "destructiveHint": false,
            "idempotentHint": true,
            "openWorldHint": false,
        }
    })
}

fn schema(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}

fn string_prop(description: &str) -> Value {
    json!({ "type": "string", "description": description })
}

fn integer_prop(description: &str, minimum: u64, maximum: u64) -> Value {
    json!({
        "type": "integer",
        "description": description,
        "minimum": minimum,
        "maximum": maximum,
    })
}

fn call_tool(engine: &CortexEngine, name: &str, args: &Value) -> Result<Value, ToolError> {
    match name {
        TOOL_SEARCH => search_concepts(engine, args),
        TOOL_NEIGHBORHOOD => get_neighborhood(engine, args),
        TOOL_SESSION => get_active_session(engine),
        TOOL_PATH => find_learning_path(engine, args),
        TOOL_DEBT => get_knowledge_debt(engine, args),
        TOOL_PROMOTE => promote_concept(engine, args),
        other => Err(ToolError::new(format!(
            "Unknown tool `{other}`. Expected one of: {}.",
            [
                TOOL_SEARCH,
                TOOL_NEIGHBORHOOD,
                TOOL_SESSION,
                TOOL_PATH,
                TOOL_DEBT,
                TOOL_PROMOTE,
            ]
            .join(", ")
        ))),
    }
}

fn search_concepts(engine: &CortexEngine, args: &Value) -> Result<Value, ToolError> {
    let query = require_string(args, "query")?;
    let limit = optional_limit(args, "limit", 25, 100)?;
    let mastery_raw = match optional_string(args, "mastery_state")? {
        Some(value) => Some(value),
        None => optional_string(args, "mastery_filter")?,
    };
    let mastery_state = match mastery_raw {
        Some(value) => Some(parse_mastery(&value)?),
        None => None,
    };
    let filters = SearchFilters {
        mastery_state,
        limit: Some(limit),
        ..SearchFilters::default()
    };
    let concepts = engine.search_kgb(&query, &filters)?;
    let count = concepts.len();
    Ok(json!({
        "query": query,
        "count": count,
        "concepts": to_json(concepts)?,
    }))
}

fn get_neighborhood(engine: &CortexEngine, args: &Value) -> Result<Value, ToolError> {
    let node_id = require_string(args, "node_id")?;
    let depth = optional_depth(args)?;
    let neighborhood = engine.db.get_neighborhood(&node_id, depth)?;
    Ok(json!({
        "depth": depth,
        "neighborhood": to_json(neighborhood)?,
    }))
}

fn get_active_session(engine: &CortexEngine) -> Result<Value, ToolError> {
    let sessions = engine.db.list_sessions(16)?;
    let Some(session) = sessions
        .into_iter()
        .find(|session| session.ended_at.is_none())
    else {
        return Ok(json!({
            "active": false,
            "session": null,
            "concepts": [],
            "projects": [],
            "apps": [],
            "observations": [],
        }));
    };

    let observations = engine
        .db
        .list_observations_for_session(&session.session_id)?;
    let mut seen_nodes = std::collections::HashSet::new();
    let mut concepts = Vec::new();
    let mut projects = Vec::new();
    for observation in &observations {
        if !seen_nodes.insert(observation.node_id.clone()) {
            continue;
        }
        if let Some(node) = engine.db.get_node(&observation.node_id)? {
            if node.node_type == NodeType::Project {
                projects.push(node);
            } else {
                concepts.push(node);
            }
        }
    }
    if let Some(project_id) = session.primary_project_id.clone() {
        if seen_nodes.insert(project_id.clone()) {
            if let Some(node) = engine.db.get_node(&project_id)? {
                projects.push(node);
            }
        }
    }

    let mut apps = Vec::new();
    let mut seen_apps = std::collections::HashSet::new();
    for observation in &observations {
        if seen_apps.insert(observation.app_bundle_id.clone()) {
            apps.push(json!({
                "app_name": observation.app_name,
                "app_bundle_id": observation.app_bundle_id,
            }));
        }
    }

    Ok(json!({
        "active": true,
        "session": to_json(session)?,
        "concepts": to_json(concepts)?,
        "projects": to_json(projects)?,
        "apps": apps,
        "observations": to_json(observations)?,
    }))
}

fn find_learning_path(engine: &CortexEngine, args: &Value) -> Result<Value, ToolError> {
    let target = require_string(args, "target_concept")?;
    let node = resolve_target(engine, &target)?;
    let path = engine.find_learning_path(&node.node_id)?;
    let length = path.len();
    Ok(json!({
        "query": target,
        "target": {
            "node_id": node.node_id,
            "display_name": node.display_name,
            "mastery_state": node.mastery_state,
        },
        "length": length,
        "path": to_json(path)?,
    }))
}

fn get_knowledge_debt(engine: &CortexEngine, args: &Value) -> Result<Value, ToolError> {
    let limit = optional_limit(args, "limit", 10, 100)?;
    let items = engine.get_knowledge_debt(limit)?;
    let count = items.len();
    Ok(json!({
        "count": count,
        "items": to_json(items)?,
    }))
}

fn promote_concept(engine: &CortexEngine, args: &Value) -> Result<Value, ToolError> {
    let node_id = require_string(args, "node_id")?;
    let trigger_enrichment = optional_bool(args, "trigger_enrichment")?.unwrap_or(true);
    let node = engine.promote_node(&node_id, trigger_enrichment)?;
    Ok(json!({
        "trigger_enrichment": trigger_enrichment,
        "node": to_json(node)?,
    }))
}

fn resolve_target(engine: &CortexEngine, target: &str) -> Result<NodeRecord, ToolError> {
    if let Some(node) = engine.db.get_node(target)? {
        return Ok(node);
    }
    if let Some(node) = engine.db.get_node_by_canonical_key(target)? {
        return Ok(node);
    }
    if let Some(node) = engine.db.find_node_by_alias_norm(target)? {
        return Ok(node);
    }

    let filters = SearchFilters {
        limit: Some(5),
        ..SearchFilters::default()
    };
    let hits = engine.search_kgb(target, &filters)?;
    let wanted = normalize_term(target);
    if let Some(exact) = hits
        .iter()
        .find(|node| normalize_term(&node.display_name) == wanted)
    {
        return Ok(exact.clone());
    }
    if hits.is_empty() {
        return Err(ToolError::new(format!(
            "No concept matches '{target}'. Pass a node_id or an exact concept name."
        )));
    }
    let suggestions: Vec<&str> = hits.iter().map(|node| node.display_name.as_str()).collect();
    Err(ToolError::new(format!(
        "No exact concept matches '{target}'. Close matches: {}.",
        suggestions.join(", ")
    )))
}

fn require_string(args: &Value, key: &str) -> Result<String, ToolError> {
    match args.get(key) {
        Some(Value::String(value)) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                Err(ToolError::new(format!(
                    "`{key}` must be a non-empty string"
                )))
            } else {
                Ok(trimmed.to_string())
            }
        }
        Some(_) => Err(ToolError::new(format!("`{key}` must be a string"))),
        None => Err(ToolError::new(format!("Missing required argument `{key}`"))),
    }
}

fn optional_string(args: &Value, key: &str) -> Result<Option<String>, ToolError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                Ok(Some(trimmed.to_string()))
            }
        }
        Some(_) => Err(ToolError::new(format!("`{key}` must be a string"))),
    }
}

fn optional_bool(args: &Value, key: &str) -> Result<Option<bool>, ToolError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(ToolError::new(format!("`{key}` must be a boolean"))),
    }
}

fn optional_u64(args: &Value, key: &str) -> Result<Option<u64>, ToolError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(number)) => number
            .as_u64()
            .or_else(|| number.as_f64().and_then(finite_u64))
            .map(Some)
            .ok_or_else(|| ToolError::new(format!("`{key}` must be a non-negative integer"))),
        Some(_) => Err(ToolError::new(format!("`{key}` must be an integer"))),
    }
}

fn finite_u64(value: f64) -> Option<u64> {
    if value.is_finite() && value >= 0.0 && value.fract() == 0.0 && value <= u64::MAX as f64 {
        Some(value as u64)
    } else {
        None
    }
}

fn optional_limit(args: &Value, key: &str, default: usize, max: usize) -> Result<usize, ToolError> {
    match optional_u64(args, key)? {
        None => Ok(default),
        Some(0) => Err(ToolError::new(format!("`{key}` must be at least 1"))),
        Some(value) => Ok(usize::try_from(value).unwrap_or(max).min(max)),
    }
}

fn optional_depth(args: &Value) -> Result<u8, ToolError> {
    match optional_u64(args, "depth")? {
        None => Ok(2),
        Some(depth) if depth <= 8 => Ok(u8::try_from(depth).unwrap_or(8)),
        Some(_) => Err(ToolError::new("`depth` must be between 0 and 8")),
    }
}

fn parse_mastery(raw: &str) -> Result<MasteryState, ToolError> {
    raw.parse::<MasteryState>()
        .map_err(|err| ToolError::new(err))
}

fn default_db_path() -> PathBuf {
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() {
            return PathBuf::from(home)
                .join(".cortex")
                .join("cortex_kgb.sqlite");
        }
    }
    PathBuf::from("cortex_kgb.sqlite")
}

fn open_engine(cli: &Cli) -> anyhow::Result<CortexEngine> {
    let db_path = cli.db.clone().unwrap_or_else(default_db_path);
    if let Some(parent) = db_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("Failed to create {}", parent.display()))?;
        }
    }
    let config = CortexConfig {
        db_path,
        vault: cli.vault.clone().map(ObsidianVaultConfig::new),
        ..CortexConfig::default()
    };
    CortexEngine::open(config).context("Failed to open the Knowledge Graph Base")
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let db_display = cli
        .db
        .clone()
        .unwrap_or_else(default_db_path)
        .display()
        .to_string();
    let engine = open_engine(&cli)?;
    eprintln!("cortex-mcp listening on stdio (db: {db_display})");
    serve(engine).await
}

async fn serve(engine: CortexEngine) -> anyhow::Result<()> {
    let mut server = McpServer::new(engine);
    let stdin = tokio::io::stdin();
    let mut reader = BufReader::new(stdin);
    let mut stdout = tokio::io::stdout();

    loop {
        let Some(frame) = read_frame(&mut reader).await? else {
            break;
        };
        if let Some(response) = server.handle_raw(&frame) {
            write_message(&mut stdout, &response).await?;
        }
    }
    Ok(())
}

async fn write_message(stdout: &mut tokio::io::Stdout, response: &Value) -> anyhow::Result<()> {
    let mut payload = serde_json::to_vec(response).context("Failed to encode JSON-RPC response")?;
    payload.push(b'\n');
    stdout.write_all(&payload).await?;
    stdout.flush().await?;
    Ok(())
}

async fn read_frame<R>(reader: &mut R) -> anyhow::Result<Option<String>>
where
    R: AsyncBufRead + Unpin,
{
    loop {
        let mut line = String::new();
        let read = reader.read_line(&mut line).await?;
        if read == 0 {
            return Ok(None);
        }
        if line.len() > MAX_MESSAGE_BYTES {
            anyhow::bail!("MCP message exceeds {MAX_MESSAGE_BYTES} bytes");
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(length) = content_length_header(trimmed) {
            if length > MAX_MESSAGE_BYTES {
                anyhow::bail!("MCP message exceeds {MAX_MESSAGE_BYTES} bytes");
            }
            skip_headers(reader).await?;
            let mut body = vec![0_u8; length];
            reader
                .read_exact(&mut body)
                .await
                .context("Truncated Content-Length MCP frame")?;
            let text = String::from_utf8(body)
                .map_err(|_| anyhow::anyhow!("MCP frame is not valid UTF-8"))?;
            return Ok(Some(text));
        }
        return Ok(Some(trimmed.to_string()));
    }
}

async fn skip_headers<R>(reader: &mut R) -> anyhow::Result<()>
where
    R: AsyncBufRead + Unpin,
{
    loop {
        let mut header = String::new();
        let read = reader.read_line(&mut header).await?;
        if read == 0 {
            anyhow::bail!("Truncated MCP headers");
        }
        if header.trim().is_empty() {
            return Ok(());
        }
    }
}

fn content_length_header(line: &str) -> Option<usize> {
    let (name, value) = line.split_once(':')?;
    if !name.trim().eq_ignore_ascii_case("content-length") {
        return None;
    }
    value.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bare_server() -> McpServer {
        let engine = CortexEngine::open_in_memory(None).expect("in-memory engine");
        McpServer::new(engine)
    }

    fn seeded_server() -> McpServer {
        let engine = CortexEngine::open_in_memory(None).expect("in-memory engine");
        let (nodes, edges, _) = engine.seed_demo_workspace().expect("seed demo workspace");
        assert!(nodes > 0, "seed should insert concepts");
        assert!(edges > 0, "seed should insert edges");
        McpServer::new(engine)
    }

    fn initialize(server: &mut McpServer) {
        let response = server
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": "init-1",
                "method": "initialize",
                "params": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": { "tools": {} },
                    "clientInfo": { "name": "cortex-mcp-test", "version": "0.0.0" }
                }
            }))
            .expect("initialize response");
        assert_eq!(response["jsonrpc"], "2.0");
        assert_eq!(response["id"], "init-1");
        assert!(response.get("error").is_none());
        assert_eq!(response["result"]["protocolVersion"], "2024-11-05");
        assert_eq!(response["result"]["serverInfo"]["name"], SERVER_NAME);
        assert_eq!(
            response["result"]["serverInfo"]["version"],
            env!("CARGO_PKG_VERSION")
        );
        assert!(response["result"]["capabilities"]["tools"].is_object());
        assert!(response["result"]["instructions"]
            .as_str()
            .unwrap_or("")
            .contains("kgb.search_concepts"));

        let notification = server.handle_message(json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }));
        assert!(
            notification.is_none(),
            "initialized notification must be silent"
        );
        assert!(server.initialized);
    }

    fn call_tool(server: &mut McpServer, name: &str, arguments: Value) -> Value {
        let response = server
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": 7,
                "method": "tools/call",
                "params": {
                    "name": name,
                    "arguments": arguments,
                }
            }))
            .expect("tools/call response");
        assert_eq!(response["jsonrpc"], "2.0");
        assert_eq!(response["id"], 7);
        assert!(
            response.get("error").is_none(),
            "protocol error: {response}"
        );
        assert_eq!(response["result"]["isError"], false, "{response}");
        assert_eq!(response["result"]["content"][0]["type"], "text");
        let text = response["result"]["content"][0]["text"]
            .as_str()
            .expect("text content");
        let payload: Value = serde_json::from_str(text).expect("tool payload json");
        assert_eq!(response["result"]["structuredContent"], payload);
        payload
    }

    #[test]
    fn initialize_negotiates_protocol_and_pings() {
        let mut server = bare_server();
        let pong = server
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "ping"
            }))
            .expect("pong");
        assert_eq!(pong["result"], json!({}));
        assert!(pong.get("error").is_none());

        let early = server
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/list"
            }))
            .expect("early tools/list");
        assert_eq!(early["error"]["code"], SERVER_NOT_INITIALIZED);

        initialize(&mut server);

        let unknown = server
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "resources/list"
            }))
            .expect("unknown method");
        assert_eq!(unknown["error"]["code"], METHOD_NOT_FOUND);

        let mut other = bare_server();
        let negotiated = other
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "initialize",
                "params": { "protocolVersion": "1999-01-01" }
            }))
            .expect("fallback initialize");
        assert_eq!(negotiated["result"]["protocolVersion"], LATEST_PROTOCOL);

        let parse = other.handle_raw("{").expect("parse error");
        assert_eq!(parse["id"], Value::Null);
        assert_eq!(parse["error"]["code"], PARSE_ERROR);

        let batch = other
            .handle_message(json!([
                { "jsonrpc": "2.0", "id": 1, "method": "ping" }
            ]))
            .expect("batch error");
        assert_eq!(batch["error"]["code"], INVALID_REQUEST);
    }

    #[test]
    fn tools_list_exposes_the_six_kgb_tools() {
        let mut server = bare_server();
        initialize(&mut server);
        let response = server
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": 9,
                "method": "tools/list",
                "params": {}
            }))
            .expect("tools/list");
        assert_eq!(response["id"], 9);
        assert!(response.get("error").is_none());
        let tools = response["result"]["tools"].as_array().expect("tools array");
        let names: Vec<&str> = tools
            .iter()
            .map(|tool| tool["name"].as_str().unwrap_or(""))
            .collect();
        assert_eq!(
            names,
            vec![
                TOOL_SEARCH,
                TOOL_NEIGHBORHOOD,
                TOOL_SESSION,
                TOOL_PATH,
                TOOL_DEBT,
                TOOL_PROMOTE,
            ]
        );
        for tool in tools {
            assert_eq!(tool["inputSchema"]["type"], "object");
            assert!(tool["description"].as_str().unwrap_or("").len() > 8);
        }
        assert_eq!(tools[0]["inputSchema"]["required"], json!(["query"]));
        assert!(tools[0]["inputSchema"]["properties"]["mastery_state"].is_object());
        assert!(tools[0]["inputSchema"]["properties"]["limit"].is_object());
        assert_eq!(tools[1]["inputSchema"]["required"], json!(["node_id"]));
        assert!(tools[1]["inputSchema"]["properties"]["depth"].is_object());
        assert_eq!(tools[2]["inputSchema"]["required"], json!([]));
        assert_eq!(
            tools[3]["inputSchema"]["required"],
            json!(["target_concept"])
        );
        assert!(tools[4]["inputSchema"]["properties"]["limit"].is_object());
        assert_eq!(tools[5]["inputSchema"]["required"], json!(["node_id"]));
        assert!(tools[5]["inputSchema"]["properties"]["trigger_enrichment"].is_object());
        assert_eq!(tools[0]["annotations"]["readOnlyHint"], true);
        assert_eq!(tools[5]["annotations"]["readOnlyHint"], false);

        let next_page = server
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": 10,
                "method": "tools/list",
                "params": { "cursor": "1" }
            }))
            .expect("cursor page");
        assert_eq!(next_page["result"]["tools"], json!([]));
    }

    #[test]
    fn tools_call_dispatches_every_kgb_tool_on_a_seeded_engine() {
        let mut server = seeded_server();
        initialize(&mut server);

        let search = call_tool(
            &mut server,
            TOOL_SEARCH,
            json!({ "query": "rejection sampling", "limit": 5 }),
        );
        assert!(search["count"].as_u64().unwrap_or(0) >= 1);
        let concepts = search["concepts"].as_array().expect("concepts");
        let rejection = concepts
            .iter()
            .find(|concept| concept["display_name"] == "Modified Rejection Sampling")
            .expect("seeded rejection sampling concept");
        let rejection_id = rejection["node_id"].as_str().expect("node id").to_string();

        let mastered = call_tool(
            &mut server,
            TOOL_SEARCH,
            json!({
                "query": "sampling",
                "mastery_state": "mastered",
                "limit": 10
            }),
        );
        let mastered_concepts = mastered["concepts"].as_array().expect("mastered concepts");
        assert!(!mastered_concepts.is_empty());
        assert!(mastered_concepts
            .iter()
            .all(|concept| concept["mastery_state"] == "mastered"));
        assert!(mastered_concepts.iter().any(|concept| {
            concept["display_name"]
                .as_str()
                .unwrap_or("")
                .contains("Sampling")
        }));

        let neighborhood = call_tool(
            &mut server,
            TOOL_NEIGHBORHOOD,
            json!({ "node_id": rejection_id, "depth": 1 }),
        );
        assert_eq!(neighborhood["depth"], 1);
        assert_eq!(
            neighborhood["neighborhood"]["center"]["display_name"],
            "Modified Rejection Sampling"
        );
        assert!(!neighborhood["neighborhood"]["edges"]
            .as_array()
            .unwrap()
            .is_empty());

        let by_name = call_tool(
            &mut server,
            TOOL_PATH,
            json!({ "target_concept": "KZG Polynomial Commitments" }),
        );
        let by_lower = call_tool(
            &mut server,
            TOOL_PATH,
            json!({ "target_concept": "kzg polynomial commitments" }),
        );
        let target_id = by_name["target"]["node_id"]
            .as_str()
            .expect("resolved id")
            .to_string();
        assert_eq!(
            by_name["target"]["display_name"],
            "KZG Polynomial Commitments"
        );
        assert_eq!(by_lower["target"]["node_id"], target_id);
        let by_id = call_tool(
            &mut server,
            TOOL_PATH,
            json!({ "target_concept": target_id }),
        );
        assert_eq!(by_id["target"]["node_id"], target_id);
        let path = by_name["path"].as_array().expect("path");
        assert!(
            path.len() >= 2,
            "prerequisite chain should include an anchor"
        );
        assert_eq!(
            path.last().unwrap()["display_name"],
            "KZG Polynomial Commitments"
        );
        assert_eq!(path.first().unwrap()["mastery_state"], "mastered");

        let debt = call_tool(&mut server, TOOL_DEBT, json!({ "limit": 3 }));
        let items = debt["items"].as_array().expect("debt items");
        assert_eq!(items.len(), 3);
        assert_eq!(debt["count"], 3);
        assert!(items.iter().all(|item| {
            matches!(
                item["node"]["mastery_state"].as_str(),
                Some("unseen" | "encountered")
            )
        }));

        let session = call_tool(&mut server, TOOL_SESSION, json!({}));
        assert_eq!(session["active"], true);
        assert!(session["session"]["inferred_topic"]
            .as_str()
            .unwrap_or("")
            .contains("Speculative"));
        assert!(!session["concepts"].as_array().unwrap().is_empty());
        assert!(!session["observations"].as_array().unwrap().is_empty());

        let medusa = call_tool(
            &mut server,
            TOOL_SEARCH,
            json!({ "query": "Medusa Heads", "limit": 5 }),
        );
        let medusa_id = medusa["concepts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|concept| concept["display_name"] == "Medusa Heads")
            .expect("medusa")["node_id"]
            .as_str()
            .unwrap()
            .to_string();
        let promoted = call_tool(
            &mut server,
            TOOL_PROMOTE,
            json!({ "node_id": medusa_id, "trigger_enrichment": false }),
        );
        assert_eq!(promoted["trigger_enrichment"], false);
        assert_eq!(promoted["node"]["node_id"], medusa_id);
        assert_eq!(promoted["node"]["lifecycle_state"], "promoted");

        let missing_query = server
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": 11,
                "method": "tools/call",
                "params": { "name": TOOL_SEARCH, "arguments": {} }
            }))
            .expect("bad arguments");
        assert!(missing_query.get("error").is_none());
        assert_eq!(missing_query["result"]["isError"], true);

        let unknown_tool = server
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": 12,
                "method": "tools/call",
                "params": { "name": "kgb.missing", "arguments": {} }
            }))
            .expect("unknown tool");
        assert_eq!(unknown_tool["result"]["isError"], true);
        assert!(unknown_tool["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or("")
            .contains("Unknown tool"));
    }

    #[test]
    fn content_length_header_parses_only_that_header() {
        assert_eq!(content_length_header("Content-Length: 42"), Some(42));
        assert_eq!(content_length_header("content-length: 7"), Some(7));
        assert_eq!(
            content_length_header("Content-Type: application/json"),
            None
        );
        assert_eq!(content_length_header("{"), None);
    }
}
