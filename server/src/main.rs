mod ai;
mod db;
mod filter;
mod obsidian;
mod privacy;
mod seed;

use axum::{
    extract::{Path as AxumPath, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{delete, get, post},
    Json, Router,
};
use clap::Parser;
use serde::{Deserialize, Serialize};
use std::{
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tower_http::{
    cors::{AllowOrigin, CorsLayer},
    services::ServeDir,
};
use tracing::info;

use crate::{
    db::{Concept, ConceptDetail, Database, GraphSnapshot, Sighting},
    filter::{extract_rare_terms, slugify, ExtractedTerm},
    obsidian::{delete_concept_note, sync_all_notes, write_concept_note, VaultNote},
    privacy::{check_window, PrivacyCheck},
};

#[derive(Parser, Debug)]
#[command(name = "cortex-server", about = "Simple desktop knowledge graph + Obsidian sync server")]
struct Args {
    #[arg(long, default_value = "127.0.0.1")]
    host: String,

    #[arg(long, default_value_t = 14780)]
    port: u16,

    #[arg(long, default_value = "./cortex.sqlite")]
    db: PathBuf,

    #[arg(long, default_value = "./vault")]
    vault: PathBuf,

    #[arg(long)]
    static_dir: Option<PathBuf>,

    #[arg(long, default_value_t = true)]
    seed_if_empty: bool,
}

struct AppState {
    db: Mutex<Database>,
    vault_dir: PathBuf,
}

#[derive(Deserialize)]
struct CaptureRequest {
    app_name: String,
    window_title: String,
    text: String,
}

#[derive(Serialize)]
struct CaptureResponse {
    blocked: bool,
    blocked_rule: Option<String>,
    total_tokens: usize,
    stopwords_removed: usize,
    extracted_terms: Vec<ExtractedTerm>,
    saved_concepts: Vec<Concept>,
    links_created: usize,
}

#[derive(Serialize)]
struct HealthResponse {
    ok: bool,
    ai_configured: bool,
    vault_dir: String,
}

#[derive(Serialize)]
struct PrivacyStateResponse {
    blocked_rules: Vec<String>,
    recent_sightings: Vec<Sighting>,
}

#[derive(Deserialize)]
struct AddRuleRequest {
    pattern: String,
}

#[derive(Serialize)]
struct EnrichResponse {
    detail: ConceptDetail,
    source: String,
}

fn json_error(status: StatusCode, msg: impl ToString) -> (StatusCode, Json<serde_json::Value>) {
    (status, Json(serde_json::json!({ "error": msg.to_string() })))
}

async fn health(State(state): State<Arc<AppState>>) -> Json<HealthResponse> {
    Json(HealthResponse {
        ok: true,
        ai_configured: ai::ai_configured(),
        vault_dir: state.vault_dir.display().to_string(),
    })
}

async fn get_graph(
    State(state): State<Arc<AppState>>,
) -> Result<Json<GraphSnapshot>, (StatusCode, Json<serde_json::Value>)> {
    let db = state.db.lock().unwrap();
    db.snapshot()
        .map(Json)
        .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn get_concept_detail(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<ConceptDetail>, (StatusCode, Json<serde_json::Value>)> {
    let db = state.db.lock().unwrap();
    let concept = db
        .get_concept(id)
        .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| json_error(StatusCode::NOT_FOUND, "Concept not found"))?;
    let neighbors = db
        .get_neighbors(id)
        .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let sightings = db
        .get_sightings(id)
        .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let reading_links = db
        .get_reading_links(id)
        .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let markdown = obsidian::render_note(&concept, &neighbors, &reading_links, &sightings);
    Ok(Json(ConceptDetail {
        concept,
        neighbors,
        sightings,
        reading_links,
        markdown,
    }))
}

async fn delete_concept(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<i64>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let db = state.db.lock().unwrap();
    let deleted = db
        .delete_concept(id)
        .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    if let Some(concept) = deleted {
        let _ = delete_concept_note(&state.vault_dir, &concept);
        let _ = sync_all_notes(&db, &state.vault_dir);
    }
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn capture_window(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CaptureRequest>,
) -> Result<Json<CaptureResponse>, (StatusCode, Json<serde_json::Value>)> {
    let db = state.db.lock().unwrap();
    let rules = db
        .list_blocked_rules()
        .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    if let PrivacyCheck::Blocked { matched_rule } =
        check_window(&req.app_name, &req.window_title, &rules)
    {
        return Ok(Json(CaptureResponse {
            blocked: true,
            blocked_rule: Some(matched_rule),
            total_tokens: 0,
            stopwords_removed: 0,
            extracted_terms: Vec::new(),
            saved_concepts: Vec::new(),
            links_created: 0,
        }));
    }

    let report = extract_rare_terms(&req.text, 6);
    let snippet: String = req.text.trim().chars().take(220).collect();

    let mut saved_concepts = Vec::new();
    for term in &report.terms {
        let concept = db
            .upsert_concept(&term.name, &term.slug, term.rarity_score)
            .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
        db.add_sighting(concept.id, &req.app_name, &req.window_title, &snippet)
            .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
        saved_concepts.push(concept);
    }

    // Connect concepts that appeared together in the same window
    let mut links_created = 0usize;
    for i in 0..saved_concepts.len() {
        for j in (i + 1)..saved_concepts.len() {
            db.add_or_bump_link(saved_concepts[i].id, saved_concepts[j].id, "co-occurred")
                .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
            links_created += 1;
        }
    }

    // Sync updated notes directly to the Obsidian vault folder
    for concept in &saved_concepts {
        let _ = write_concept_note(&db, &state.vault_dir, concept.id);
    }

    Ok(Json(CaptureResponse {
        blocked: false,
        blocked_rule: None,
        total_tokens: report.total_tokens,
        stopwords_removed: report.stopwords_removed,
        extracted_terms: report.terms,
        saved_concepts,
        links_created,
    }))
}

async fn enrich_concept_handler(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<EnrichResponse>, (StatusCode, Json<serde_json::Value>)> {
    let (concept_name, context_snippet) = {
        let db = state.db.lock().unwrap();
        let concept = db
            .get_concept(id)
            .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?
            .ok_or_else(|| json_error(StatusCode::NOT_FOUND, "Concept not found"))?;
        let snippet = db
            .get_sightings(id)
            .ok()
            .and_then(|s| s.into_iter().next())
            .map(|s| s.snippet)
            .unwrap_or_default();
        (concept.name, snippet)
    };

    let result = ai::enrich_concept(&concept_name, &context_snippet).await;

    let detail = {
        let db = state.db.lock().unwrap();
        let links: Vec<(String, String, String)> = result
            .reading_links
            .iter()
            .map(|l| (l.title.clone(), l.url.clone(), l.note.clone()))
            .collect();
        db.save_enrichment(id, &result.summary, &links)
            .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;

        for related_name in &result.related_concepts {
            let trimmed = related_name.trim();
            if trimmed.len() >= 3 {
                let slug = slugify(trimmed);
                if !slug.is_empty() {
                    if let Ok(rel) = db.upsert_concept(trimmed, &slug, 0.78) {
                        let _ = db.add_or_bump_link(id, rel.id, "ai-related");
                        let _ = write_concept_note(&db, &state.vault_dir, rel.id);
                    }
                }
            }
        }

        let markdown = write_concept_note(&db, &state.vault_dir, id)
            .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
        let concept = db
            .get_concept(id)
            .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?
            .ok_or_else(|| json_error(StatusCode::NOT_FOUND, "Concept not found"))?;
        let neighbors = db
            .get_neighbors(id)
            .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
        let sightings = db
            .get_sightings(id)
            .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
        let reading_links = db
            .get_reading_links(id)
            .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;

        ConceptDetail {
            concept,
            neighbors,
            sightings,
            reading_links,
            markdown,
        }
    };

    Ok(Json(EnrichResponse {
        detail,
        source: result.source,
    }))
}

async fn list_vault(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<VaultNote>>, (StatusCode, Json<serde_json::Value>)> {
    let db = state.db.lock().unwrap();
    sync_all_notes(&db, &state.vault_dir)
        .map(Json)
        .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn get_privacy(
    State(state): State<Arc<AppState>>,
) -> Result<Json<PrivacyStateResponse>, (StatusCode, Json<serde_json::Value>)> {
    let db = state.db.lock().unwrap();
    let blocked_rules = db
        .list_blocked_rules()
        .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let recent_sightings = db
        .recent_sightings(25)
        .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(PrivacyStateResponse {
        blocked_rules,
        recent_sightings,
    }))
}

async fn add_privacy_rule(
    State(state): State<Arc<AppState>>,
    Json(req): Json<AddRuleRequest>,
) -> Result<Json<Vec<String>>, (StatusCode, Json<serde_json::Value>)> {
    let db = state.db.lock().unwrap();
    db.add_blocked_rule(&req.pattern)
        .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    db.list_blocked_rules()
        .map(Json)
        .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn delete_privacy_rule(
    State(state): State<Arc<AppState>>,
    AxumPath(pattern): AxumPath<String>,
) -> Result<Json<Vec<String>>, (StatusCode, Json<serde_json::Value>)> {
    let db = state.db.lock().unwrap();
    db.remove_blocked_rule(&pattern)
        .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    db.list_blocked_rules()
        .map(Json)
        .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn reset_demo(
    State(state): State<Arc<AppState>>,
) -> Result<Json<GraphSnapshot>, (StatusCode, Json<serde_json::Value>)> {
    let db = state.db.lock().unwrap();
    db.clear_all()
        .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let concepts_dir = state.vault_dir.join("Concepts");
    if concepts_dir.exists() {
        let _ = std::fs::remove_dir_all(&concepts_dir);
    }
    seed::seed_demo(&db, &state.vault_dir)
        .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    db.snapshot()
        .map(Json)
        .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))
}

fn build_router(state: Arc<AppState>, static_dir: Option<PathBuf>) -> Router {
    let api = Router::new()
        .route("/api/health", get(health))
        .route("/api/graph", get(get_graph))
        .route("/api/concepts/:id", get(get_concept_detail).delete(delete_concept))
        .route("/api/concepts/:id/enrich", post(enrich_concept_handler))
        .route("/api/capture", post(capture_window))
        .route("/api/vault", get(list_vault))
        .route("/api/privacy", get(get_privacy).post(add_privacy_rule))
        .route("/api/privacy/:pattern", delete(delete_privacy_rule))
        .route("/api/demo/reset", post(reset_demo))
        .with_state(state)
        .layer(
            CorsLayer::new()
                .allow_origin(AllowOrigin::predicate(|origin, _| {
                    let s = origin.to_str().unwrap_or("");
                    s.starts_with("http://127.0.0.1") || s.starts_with("http://localhost")
                }))
                .allow_methods(tower_http::cors::Any)
                .allow_headers(tower_http::cors::Any),
        );

    if let Some(dir) = static_dir {
        api.fallback_service(ServeDir::new(dir))
    } else {
        api
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(std::env::var("RUST_LOG").unwrap_or_else(|_| "info".to_string()))
        .init();

    let args = Args::parse();
    std::fs::create_dir_all(&args.vault)?;
    let db = Database::open(&args.db)?;
    if args.seed_if_empty && db.is_empty()? {
        let count = seed::seed_demo(&db, &args.vault)?;
        info!(concepts = count, vault = %args.vault.display(), "seeded initial demo knowledge graph");
    }

    let state = Arc::new(AppState {
        db: Mutex::new(db),
        vault_dir: args.vault.clone(),
    });

    let app = build_router(state, args.static_dir);
    let addr: SocketAddr = format!("{}:{}", args.host, args.port).parse()?;
    info!(%addr, db = %args.db.display(), vault = %args.vault.display(), "cortex-server listening");
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
