mod ai;
mod apps;
mod db;
mod filter;
#[cfg(target_os = "macos")]
mod mac_ax;
mod obsidian;
mod privacy;
mod seed;
mod session;
#[cfg(target_os = "macos")]
mod shell;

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
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tower_http::{
    cors::{AllowOrigin, CorsLayer},
    services::ServeDir,
};
use tracing::info;

use crate::{
    apps::{build_apps_state, default_suggested_apps, is_app_allowed, scan_installed_apps, CaptureAppsState},
    db::{Concept, ConceptDetail, Database, GraphSnapshot, Sighting},
    filter::{extract_context_snippet, extract_rare_terms, shared_domain_keys, slugify, ExtractedTerm},
    obsidian::{delete_concept_note, sync_all_notes, write_concept_note, VaultNote},
    privacy::{check_window, PrivacyCheck},
    session::{locate_watcher_script, CaptureSessionManager, SessionConceptRef, SessionSnapshot},
};

#[derive(Parser, Debug, Clone)]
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

    #[arg(long)]
    watcher_script: Option<PathBuf>,

    #[arg(long, default_value_t = true)]
    seed_if_empty: bool,
}

struct AppState {
    db: Mutex<Database>,
    vault_dir: PathBuf,
    session: CaptureSessionManager,
}

#[derive(Deserialize)]
struct CaptureRequest {
    app_name: String,
    window_title: String,
    text: String,
    #[serde(default)]
    source_url: Option<String>,
    #[serde(default)]
    source: Option<String>,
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

#[derive(Deserialize)]
struct UpdateAppsRequest {
    capture_mode: Option<String>,
    allowed_apps: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct UpsertLinkRequest {
    source_id: i64,
    target_id: i64,
    #[serde(default)]
    relation: Option<String>,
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
    let db = state.db.lock().unwrap();
    Json(HealthResponse {
        ok: true,
        ai_configured: ai::ai_configured(&db),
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

async fn upsert_link_handler(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UpsertLinkRequest>,
) -> Result<Json<GraphSnapshot>, (StatusCode, Json<serde_json::Value>)> {
    if req.source_id == req.target_id {
        return Err(json_error(
            StatusCode::BAD_REQUEST,
            "Cannot link a concept to itself",
        ));
    }
    let db = state.db.lock().unwrap();
    let relation = req.relation.as_deref().unwrap_or("related");
    db.upsert_link(req.source_id, req.target_id, relation)
        .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let _ = write_concept_note(&db, &state.vault_dir, req.source_id);
    let _ = write_concept_note(&db, &state.vault_dir, req.target_id);
    db.snapshot()
        .map(Json)
        .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn delete_link_handler(
    State(state): State<Arc<AppState>>,
    AxumPath((source_id, target_id)): AxumPath<(i64, i64)>,
) -> Result<Json<GraphSnapshot>, (StatusCode, Json<serde_json::Value>)> {
    let db = state.db.lock().unwrap();
    db.delete_link(source_id, target_id)
        .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let _ = write_concept_note(&db, &state.vault_dir, source_id);
    let _ = write_concept_note(&db, &state.vault_dir, target_id);
    db.snapshot()
        .map(Json)
        .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn capture_window(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CaptureRequest>,
) -> Result<Json<CaptureResponse>, (StatusCode, Json<serde_json::Value>)> {
    if req.source.as_deref() == Some("watcher") && !state.session.is_active() {
        return Ok(Json(CaptureResponse {
            blocked: true,
            blocked_rule: Some("capture paused".to_string()),
            total_tokens: 0,
            stopwords_removed: 0,
            extracted_terms: Vec::new(),
            saved_concepts: Vec::new(),
            links_created: 0,
        }));
    }

    let db = state.db.lock().unwrap();
    let rules = db
        .list_blocked_rules()
        .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    if let PrivacyCheck::Blocked { matched_rule } =
        check_window(&req.app_name, &req.window_title, &rules)
    {
        state
            .session
            .record_blocked(&req.app_name, &req.window_title, &matched_rule);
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

    let capture_mode = db
        .get_capture_mode()
        .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let allowed_apps = db
        .list_allowed_apps()
        .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    if !is_app_allowed(&req.app_name, &capture_mode, &allowed_apps) {
        let rule = format!("app not enabled: {}", req.app_name);
        state
            .session
            .record_blocked(&req.app_name, &req.window_title, &rule);
        return Ok(Json(CaptureResponse {
            blocked: true,
            blocked_rule: Some(rule),
            total_tokens: 0,
            stopwords_removed: 0,
            extracted_terms: Vec::new(),
            saved_concepts: Vec::new(),
            links_created: 0,
        }));
    }

    let report = extract_rare_terms(&req.text, 6);
    let source_url = req
        .source_url
        .as_deref()
        .map(str::trim)
        .filter(|u| u.starts_with("http://") || u.starts_with("https://"))
        .map(ToString::to_string);

    // Find existing concepts seen on the same page/window BEFORE inserting new sightings
    let same_page_ids = db
        .find_concept_ids_by_window_title(&req.window_title, 12)
        .unwrap_or_default();
    let existing_concepts = db.list_concepts().unwrap_or_default();

    let mut saved_concepts = Vec::new();
    let mut dirty_note_ids: std::collections::HashSet<i64> = std::collections::HashSet::new();

    for term in &report.terms {
        let snippet = extract_context_snippet(&req.text, &term.name);
        let concept = db
            .upsert_concept(&term.name, &term.slug, term.rarity_score)
            .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
        db.add_sighting(concept.id, &req.app_name, &req.window_title, &snippet)
            .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;

        // Give every newly captured note real context immediately so notes are never empty stubs
        let initial_summary = if req.window_title.trim().is_empty() {
            format!("Captured in {}: \"{}\"", req.app_name, snippet)
        } else {
            format!(
                "Captured in {} while viewing \"{}\": \"{}\"",
                req.app_name,
                req.window_title.trim(),
                snippet
            )
        };
        let _ = db.set_initial_summary_if_empty(concept.id, &initial_summary);

        // Attach the live source URL as a clickable Reading Material when captured from a browser
        if let Some(url) = source_url.as_deref() {
            let link_title = if req.window_title.trim().is_empty() {
                url.to_string()
            } else {
                req.window_title.trim().to_string()
            };
            let _ = db.add_reading_link_if_missing(
                concept.id,
                &link_title,
                url,
                &format!("Source page captured in {}", req.app_name),
            );
        }

        dirty_note_ids.insert(concept.id);
        let refreshed = db.get_concept(concept.id).ok().flatten().unwrap_or(concept);
        saved_concepts.push(refreshed);
    }

    // 1. Connect concepts that appeared together in the same capture
    let mut links_created = 0usize;
    for i in 0..saved_concepts.len() {
        for j in (i + 1)..saved_concepts.len() {
            db.add_or_bump_link(saved_concepts[i].id, saved_concepts[j].id, "co-occurred")
                .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
            dirty_note_ids.insert(saved_concepts[i].id);
            dirty_note_ids.insert(saved_concepts[j].id);
            links_created += 1;
        }
    }

    // 2. Connect concepts captured across different scrolls of the same window/page
    for concept in &saved_concepts {
        for &prev_id in &same_page_ids {
            if prev_id != concept.id {
                db.add_or_bump_link(concept.id, prev_id, "same-page")
                    .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
                dirty_note_ids.insert(concept.id);
                dirty_note_ids.insert(prev_id);
                links_created += 1;
            }
        }
    }

    // 3. Connect concepts across sessions when they share a meaningful domain root (e.g. optimization, attention)
    for concept in &saved_concepts {
        let keys = shared_domain_keys(&concept.name);
        if keys.is_empty() {
            continue;
        }
        let mut linked_here = 0usize;
        for other in &existing_concepts {
            if other.id == concept.id {
                continue;
            }
            let other_keys = shared_domain_keys(&other.name);
            if keys.iter().any(|k| other_keys.contains(k)) {
                db.add_or_bump_link(concept.id, other.id, "related-topic")
                    .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
                dirty_note_ids.insert(concept.id);
                dirty_note_ids.insert(other.id);
                links_created += 1;
                linked_here += 1;
                if linked_here >= 3 {
                    break;
                }
            }
        }
    }

    // Sync BOTH sides of every created/updated link to the Obsidian vault folder
    for id in dirty_note_ids {
        let _ = write_concept_note(&db, &state.vault_dir, id);
    }

    let session_refs: Vec<SessionConceptRef> = saved_concepts
        .iter()
        .map(|c| SessionConceptRef {
            id: c.id,
            name: c.name.clone(),
            rarity_score: c.rarity_score,
        })
        .collect();
    state.session.record_capture(
        &req.app_name,
        &req.window_title,
        source_url,
        session_refs,
        links_created,
        report.total_tokens,
    );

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
    let (concept_name, context_snippet, ai_config) = {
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
        let cfg = ai::load_active_config(&db);
        (concept.name, snippet, cfg)
    };

    let result = ai::enrich_concept(&ai_config, &concept_name, &context_snippet)
        .await
        .map_err(|e| json_error(StatusCode::BAD_GATEWAY, e))?;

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

async fn get_capture_apps(
    State(state): State<Arc<AppState>>,
) -> Result<Json<CaptureAppsState>, (StatusCode, Json<serde_json::Value>)> {
    let installed = scan_installed_apps();
    let db = state.db.lock().unwrap();
    let capture_mode = db
        .get_capture_mode()
        .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let allowed_apps = db
        .list_allowed_apps()
        .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(build_apps_state(capture_mode, installed, allowed_apps)))
}

async fn update_capture_apps(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UpdateAppsRequest>,
) -> Result<Json<CaptureAppsState>, (StatusCode, Json<serde_json::Value>)> {
    let installed = scan_installed_apps();
    let db = state.db.lock().unwrap();
    if let Some(mode) = req.capture_mode.as_deref() {
        db.set_capture_mode(mode)
            .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    }
    if let Some(apps) = req.allowed_apps.as_ref() {
        db.set_allowed_apps(apps)
            .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    }
    let capture_mode = db
        .get_capture_mode()
        .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let allowed_apps = db
        .list_allowed_apps()
        .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(build_apps_state(capture_mode, installed, allowed_apps)))
}

async fn get_ai_settings(State(state): State<Arc<AppState>>) -> Json<ai::AiSettingsPublic> {
    let db = state.db.lock().unwrap();
    Json(ai::get_public_settings(&db))
}

async fn update_ai_settings(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ai::UpdateAiSettingsRequest>,
) -> Result<Json<ai::AiSettingsPublic>, (StatusCode, Json<serde_json::Value>)> {
    let db = state.db.lock().unwrap();
    ai::save_settings(&db, &req)
        .map(Json)
        .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn test_ai_settings(State(state): State<Arc<AppState>>) -> Json<ai::AiTestResponse> {
    let cfg = {
        let db = state.db.lock().unwrap();
        ai::load_active_config(&db)
    };
    Json(ai::test_connection(&cfg).await)
}

async fn list_ai_models(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<String>>, (StatusCode, Json<serde_json::Value>)> {
    let cfg = {
        let db = state.db.lock().unwrap();
        ai::load_active_config(&db)
    };
    ai::list_live_models(&cfg)
        .await
        .map(Json)
        .map_err(|e| json_error(StatusCode::BAD_GATEWAY, e))
}

async fn get_session(State(state): State<Arc<AppState>>) -> Json<SessionSnapshot> {
    Json(state.session.snapshot())
}

async fn start_session(State(state): State<Arc<AppState>>) -> Json<SessionSnapshot> {
    Json(state.session.start())
}

async fn stop_session(State(state): State<Arc<AppState>>) -> Json<SessionSnapshot> {
    Json(state.session.stop())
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
        .route("/api/links", post(upsert_link_handler))
        .route("/api/links/:source_id/:target_id", delete(delete_link_handler))
        .route("/api/concepts/:id", get(get_concept_detail).delete(delete_concept))
        .route("/api/concepts/:id/enrich", post(enrich_concept_handler))
        .route("/api/capture", post(capture_window))
        .route("/api/vault", get(list_vault))
        .route("/api/privacy", get(get_privacy).post(add_privacy_rule))
        .route("/api/privacy/:pattern", delete(delete_privacy_rule))
        .route("/api/apps", get(get_capture_apps).put(update_capture_apps))
        .route("/api/ai/settings", get(get_ai_settings).put(update_ai_settings))
        .route("/api/ai/test", post(test_ai_settings))
        .route("/api/ai/models", get(list_ai_models))
        .route("/api/session", get(get_session))
        .route("/api/session/start", post(start_session))
        .route("/api/session/stop", post(stop_session))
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

fn app_bundle_contents() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let macos = exe.parent()?;
    if macos.file_name().and_then(|n| n.to_str()) != Some("MacOS") {
        return None;
    }
    let contents = macos.parent()?;
    if contents.file_name().and_then(|n| n.to_str()) != Some("Contents") {
        return None;
    }
    let bundle = contents.parent()?;
    if bundle.extension().and_then(|e| e.to_str()) != Some("app") {
        return None;
    }
    Some(contents.to_path_buf())
}

fn app_support_dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join("Library/Application Support/Cortex")
}

fn init_tracing(log_file: Option<&Path>) {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| "info".into());
    if let Some(path) = log_file {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            tracing_subscriber::fmt()
                .with_env_filter(filter)
                .with_ansi(false)
                .with_writer(file)
                .init();
            return;
        }
    }
    tracing_subscriber::fmt().with_env_filter(filter).init();
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
    info!("cortex-server shutting down");
}

enum Boot {
    Ready,
    AlreadyRunning,
    Failed(String),
}

fn main() -> anyhow::Result<()> {
    let mut args = Args::parse();
    let contents = app_bundle_contents();
    let launched_as_app = contents.is_some();
    if launched_as_app {
        let support = app_support_dir();
        std::fs::create_dir_all(&support)?;
        if args.db == PathBuf::from("./cortex.sqlite") {
            args.db = support.join("cortex.sqlite");
        }
        if args.vault == PathBuf::from("./vault") {
            args.vault = support.join("vault");
        }
        if let Some(contents) = contents.as_ref() {
            if args.static_dir.is_none() {
                args.static_dir = Some(contents.join("Resources/studio"));
            }
            if args.watcher_script.is_none() {
                args.watcher_script = Some(contents.join("Resources/watch_mac.py"));
            }
        }
    }

    let log_path = if launched_as_app {
        Some(
            PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into()))
                .join("Library/Logs/Cortex/cortex.log"),
        )
    } else {
        None
    };
    init_tracing(log_path.as_deref());

    if launched_as_app {
        run_mac_app(args)
    } else {
        let rt = tokio::runtime::Runtime::new()?;
        rt.block_on(serve(args, None, shutdown_signal()))
    }
}

#[cfg(target_os = "macos")]
fn run_mac_app(args: Args) -> anyhow::Result<()> {
    let url = format!("http://{}:{}", args.host, args.port);
    let (boot_tx, boot_rx) = std::sync::mpsc::sync_channel(1);
    let rt = tokio::runtime::Runtime::new()?;
    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
    rt.spawn(async move {
        let shutdown = async move {
            let _ = shutdown_rx.await;
        };
        if let Err(err) = serve(args, Some(boot_tx), shutdown).await {
            info!(error = %err, "cortex server stopped");
        }
    });

    match boot_rx.recv_timeout(std::time::Duration::from_secs(20)) {
        Ok(Boot::Ready) => {
            info!(%url, "opening Cortex window");
            shell::run(&url)?;
            let _ = shutdown_tx.send(());
            rt.shutdown_timeout(std::time::Duration::from_secs(2));
            Ok(())
        }
        Ok(Boot::AlreadyRunning) => {
            info!(%url, "cortex is already running; focusing its window");
            focus_running_cortex();
            Ok(())
        }
        Ok(Boot::Failed(message)) => {
            show_startup_alert(&message);
            anyhow::bail!("{message}");
        }
        Err(_) => {
            show_startup_alert("Cortex did not finish starting.");
            anyhow::bail!("Cortex did not finish starting");
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn run_mac_app(args: Args) -> anyhow::Result<()> {
    let rt = tokio::runtime::Runtime::new()?;
    rt.block_on(serve(args, None, shutdown_signal()))
}

#[cfg(target_os = "macos")]
fn focus_running_cortex() {
    let path = app_support_dir().join("cortex.pid");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    let Ok(pid) = text.trim().parse::<i32>() else {
        return;
    };
    if pid as u32 == std::process::id() {
        return;
    }
    let alive = std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false);
    if alive {
        mac_ax::focus_process(pid);
    }
}

#[cfg(target_os = "macos")]
fn show_startup_alert(message: &str) {
    let safe = message.replace('"', "'");
    let script = format!("display alert \"Cortex could not start\" message \"{safe}\"");
    let _ = std::process::Command::new("osascript")
        .args(["-e", &script])
        .status();
}

async fn serve(
    args: Args,
    mut boot_tx: Option<std::sync::mpsc::SyncSender<Boot>>,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> anyhow::Result<()> {
    let send_boot = |boot_tx: &mut Option<std::sync::mpsc::SyncSender<Boot>>, boot: Boot| {
        if let Some(tx) = boot_tx.take() {
            let _ = tx.send(boot);
        }
    };

    let url = format!("http://{}:{}", args.host, args.port);
    if let Err(err) = std::fs::create_dir_all(&args.vault) {
        send_boot(&mut boot_tx, Boot::Failed(err.to_string()));
        return Err(err.into());
    }
    let db = match Database::open(&args.db) {
        Ok(db) => db,
        Err(err) => {
            send_boot(&mut boot_tx, Boot::Failed(err.to_string()));
            return Err(err.into());
        }
    };
    let installed_apps = scan_installed_apps();
    let default_allowed = default_suggested_apps(&installed_apps);
    if let Err(err) = db.ensure_default_allowed_apps(&default_allowed) {
        send_boot(&mut boot_tx, Boot::Failed(err.to_string()));
        return Err(err.into());
    }
    if args.seed_if_empty && db.is_empty()? {
        let count = seed::seed_demo(&db, &args.vault)?;
        info!(concepts = count, vault = %args.vault.display(), "seeded initial demo knowledge graph");
    }

    let watcher_script = locate_watcher_script(args.watcher_script.clone());
    if let Some(ref script) = watcher_script {
        info!(watcher = %script.display(), "python watcher is optional; live capture runs inside Cortex");
    }

    let state = Arc::new(AppState {
        db: Mutex::new(db),
        vault_dir: args.vault.clone(),
        session: CaptureSessionManager::new(url.clone()),
    });

    let app = build_router(state, args.static_dir.clone());
    let addr: SocketAddr = format!("{}:{}", args.host, args.port).parse()?;
    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(listener) => listener,
        Err(err) => {
            if app_bundle_contents().is_some() {
                info!(%url, error = %err, "cortex is already running");
                send_boot(&mut boot_tx, Boot::AlreadyRunning);
                return Ok(());
            }
            send_boot(&mut boot_tx, Boot::Failed(err.to_string()));
            return Err(err.into());
        }
    };
    if app_bundle_contents().is_some() {
        let pid_path = app_support_dir().join("cortex.pid");
        let _ = std::fs::write(&pid_path, std::process::id().to_string());
    }
    info!(%addr, db = %args.db.display(), vault = %args.vault.display(), "cortex-server listening");
    send_boot(&mut boot_tx, Boot::Ready);
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown)
        .await?;
    Ok(())
}
