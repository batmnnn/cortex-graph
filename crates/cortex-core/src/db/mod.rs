pub mod edges;
pub mod nodes;
pub mod sessions;

use crate::error::CortexResult;
use rusqlite::Connection;
use std::path::Path;
use std::sync::{Arc, Mutex};

pub const KGB_SCHEMA_SQL: &str = r#"
PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;
PRAGMA synchronous = NORMAL;

CREATE TABLE IF NOT EXISTS nodes (
    node_id             TEXT PRIMARY KEY,
    canonical_key       TEXT NOT NULL UNIQUE,
    display_name        TEXT NOT NULL,
    node_type           TEXT NOT NULL CHECK (node_type IN (
                            'concept','mental_model','algorithm','data_structure',
                            'protocol','source','project','person','question','vault_note'
                        )),
    domain_tag          TEXT,
    sense_disambig      TEXT,
    summary_short       TEXT,
    vault_bridge_md     TEXT,

    lifecycle_state     TEXT NOT NULL DEFAULT 'radar' CHECK (lifecycle_state IN (
                            'radar','frontier','promoted','archived','suppressed'
                        )),
    mastery_state       TEXT NOT NULL DEFAULT 'unseen' CHECK (mastery_state IN (
                            'unseen','encountered','learning','applied','mastered','fading'
                        )),
    pig_score           REAL NOT NULL DEFAULT 0.0,
    zipf_rarity         REAL NOT NULL DEFAULT 0.5,
    vault_distance      REAL NOT NULL DEFAULT 1.0,
    mastery_stability   REAL NOT NULL DEFAULT 7.0,
    mastery_score       REAL NOT NULL DEFAULT 0.0,
    sighting_count      INTEGER NOT NULL DEFAULT 0,
    distinct_apps_count INTEGER NOT NULL DEFAULT 0,
    total_dwell_sec     INTEGER NOT NULL DEFAULT 0,

    vault_rel_path      TEXT UNIQUE,
    human_zone_hash     TEXT,
    managed_zone_hash   TEXT,
    last_vault_sync_at  INTEGER,
    enrichment_status   TEXT NOT NULL DEFAULT 'none' CHECK (enrichment_status IN (
                            'none','queued','local_only','enriched','failed'
                        )),
    enriched_at         INTEGER,

    first_seen_at       INTEGER NOT NULL,
    last_seen_at        INTEGER NOT NULL,
    last_reviewed_at    INTEGER,
    created_at          INTEGER NOT NULL,
    updated_at          INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_nodes_lifecycle ON nodes(lifecycle_state, pig_score DESC);
CREATE INDEX IF NOT EXISTS idx_nodes_mastery   ON nodes(mastery_state, last_seen_at DESC);
CREATE INDEX IF NOT EXISTS idx_nodes_type      ON nodes(node_type);
CREATE INDEX IF NOT EXISTS idx_nodes_vault     ON nodes(vault_rel_path);

CREATE TABLE IF NOT EXISTS node_aliases (
    alias_id            TEXT PRIMARY KEY,
    node_id             TEXT NOT NULL REFERENCES nodes(node_id) ON DELETE CASCADE,
    alias_norm          TEXT NOT NULL,
    alias_display       TEXT NOT NULL,
    source              TEXT NOT NULL CHECK (source IN ('obsidian_yaml','mlx','frontier_ai','human','lexical')),
    confidence          REAL NOT NULL DEFAULT 1.0,
    created_at          INTEGER NOT NULL,
    UNIQUE(alias_norm, node_id)
);

CREATE INDEX IF NOT EXISTS idx_aliases_norm ON node_aliases(alias_norm);

CREATE TABLE IF NOT EXISTS edges (
    edge_id             TEXT PRIMARY KEY,
    source_node_id      TEXT NOT NULL REFERENCES nodes(node_id) ON DELETE CASCADE,
    target_node_id      TEXT NOT NULL REFERENCES nodes(node_id) ON DELETE CASCADE,
    relation_type       TEXT NOT NULL CHECK (relation_type IN (
                            'prerequisite_of','extends','contrasts_with','part_of',
                            'generalizes','instantiates','answers','bridges_vault',
                            'co_occurred_with','applied_in','sourced_from','authored_by'
                        )),
    weight              REAL NOT NULL DEFAULT 1.0,
    confidence          REAL NOT NULL DEFAULT 0.8,
    provenance          TEXT NOT NULL CHECK (provenance IN (
                            'telemetry','mlx_local','frontier_ai','obsidian_human','grounded_search'
                        )),
    rationale           TEXT,
    co_occurrence_count INTEGER NOT NULL DEFAULT 1,
    first_seen_at       INTEGER NOT NULL,
    last_seen_at        INTEGER NOT NULL,
    UNIQUE(source_node_id, target_node_id, relation_type)
);

CREATE INDEX IF NOT EXISTS idx_edges_source ON edges(source_node_id, relation_type);
CREATE INDEX IF NOT EXISTS idx_edges_target ON edges(target_node_id, relation_type);
CREATE INDEX IF NOT EXISTS idx_edges_type   ON edges(relation_type, weight DESC);

CREATE TABLE IF NOT EXISTS work_sessions (
    session_id          TEXT PRIMARY KEY,
    inferred_topic      TEXT,
    primary_project_id  TEXT REFERENCES nodes(node_id) ON DELETE SET NULL,
    started_at          INTEGER NOT NULL,
    ended_at            INTEGER,
    total_active_sec    INTEGER NOT NULL DEFAULT 0,
    canvas_rel_path     TEXT
);

CREATE TABLE IF NOT EXISTS observations (
    obs_id                TEXT PRIMARY KEY,
    node_id               TEXT NOT NULL REFERENCES nodes(node_id) ON DELETE CASCADE,
    session_id            TEXT NOT NULL REFERENCES work_sessions(session_id) ON DELETE CASCADE,
    app_bundle_id         TEXT NOT NULL,
    app_name              TEXT NOT NULL,
    window_title_redacted TEXT NOT NULL,
    source_locator        TEXT,
    capture_tier          TEXT NOT NULL CHECK (capture_tier IN ('ax_tree','vision_ocr','obsidian_sync','manual_hud')),
    attention_role        TEXT NOT NULL CHECK (attention_role IN ('focused','co_active','background')),
    dwell_sec             INTEGER NOT NULL DEFAULT 0,
    switch_count          INTEGER NOT NULL DEFAULT 0,
    was_highlighted       INTEGER NOT NULL DEFAULT 0,
    context_sentence      TEXT,
    observed_at           INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_obs_node    ON observations(node_id, observed_at DESC);
CREATE INDEX IF NOT EXISTS idx_obs_session ON observations(session_id, observed_at DESC);

CREATE TABLE IF NOT EXISTS reading_items (
    item_id             TEXT PRIMARY KEY,
    node_id             TEXT NOT NULL REFERENCES nodes(node_id) ON DELETE CASCADE,
    rung                TEXT NOT NULL CHECK (rung IN ('intuition_5m','canonical_source','hands_on_code')),
    title               TEXT NOT NULL,
    venue               TEXT NOT NULL,
    url                 TEXT NOT NULL,
    why_relevant        TEXT NOT NULL,
    verification_status TEXT NOT NULL CHECK (verification_status IN ('verified_live','unverified','dead')),
    http_status         INTEGER,
    verified_at         INTEGER,
    user_read_state     TEXT NOT NULL DEFAULT 'unread' CHECK (user_read_state IN ('unread','opened','completed','dismissed')),
    created_at          INTEGER NOT NULL,
    UNIQUE(node_id, url)
);

CREATE TABLE IF NOT EXISTS mastery_events (
    event_id            TEXT PRIMARY KEY,
    node_id             TEXT NOT NULL REFERENCES nodes(node_id) ON DELETE CASCADE,
    event_type          TEXT NOT NULL CHECK (event_type IN (
                            'hud_promote','hud_dismiss','mark_mastered','human_note_edit',
                            'applied_in_ide','reading_completed','recall_pass','recall_lapse'
                        )),
    delta_stability     REAL NOT NULL DEFAULT 0.0,
    pig_snapshot_json   TEXT,
    created_at          INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS outbound_audit_log (
    audit_id            TEXT PRIMARY KEY,
    provider            TEXT NOT NULL,
    model_name          TEXT,
    node_id             TEXT REFERENCES nodes(node_id) ON DELETE SET NULL,
    payload_json        TEXT NOT NULL,
    input_tokens        INTEGER NOT NULL DEFAULT 0,
    output_tokens       INTEGER NOT NULL DEFAULT 0,
    estimated_cost_usd  REAL NOT NULL DEFAULT 0.0,
    sent_at             INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS merge_ledger (
    merge_id            TEXT PRIMARY KEY,
    source_alias_id     TEXT NOT NULL,
    target_node_id      TEXT NOT NULL REFERENCES nodes(node_id) ON DELETE CASCADE,
    merged_term         TEXT NOT NULL,
    similarity_score    REAL NOT NULL,
    merged_at           INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS pig_calibration (
    id                  INTEGER PRIMARY KEY CHECK (id = 1),
    w_rarity            REAL NOT NULL DEFAULT 0.26,
    w_vault_dist        REAL NOT NULL DEFAULT 0.34,
    w_attention         REAL NOT NULL DEFAULT 0.22,
    w_cross_window      REAL NOT NULL DEFAULT 0.18,
    updated_at          INTEGER NOT NULL
);

CREATE VIRTUAL TABLE IF NOT EXISTS fts_nodes USING fts5(
    node_id UNINDEXED,
    display_name,
    aliases_text,
    summary_short,
    domain_tag,
    tokenize = 'porter unicode61'
);

CREATE TABLE IF NOT EXISTS node_embeddings (
    node_id             TEXT PRIMARY KEY REFERENCES nodes(node_id) ON DELETE CASCADE,
    model_id            TEXT NOT NULL,
    dims                INTEGER NOT NULL,
    vector_blob         BLOB NOT NULL,
    updated_at          INTEGER NOT NULL
);
"#;

#[derive(Clone)]
pub struct KgbDatabase {
    conn: Arc<Mutex<Connection>>,
}

impl KgbDatabase {
    pub fn open<P: AsRef<Path>>(path: P) -> CortexResult<Self> {
        if let Some(parent) = path.as_ref().parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)?;
        Self::init_connection(conn)
    }

    pub fn open_in_memory() -> CortexResult<Self> {
        let conn = Connection::open_in_memory()?;
        Self::init_connection(conn)
    }

    fn init_connection(conn: Connection) -> CortexResult<Self> {
        conn.execute_batch(KGB_SCHEMA_SQL)?;
        conn.execute(
            "INSERT OR IGNORE INTO pig_calibration (id, w_rarity, w_vault_dist, w_attention, w_cross_window, updated_at) VALUES (1, 0.26, 0.34, 0.22, 0.18, ?1)",
            [crate::types::now_ms()],
        )?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn with_conn<F, T>(&self, f: F) -> CortexResult<T>
    where
        F: FnOnce(&Connection) -> CortexResult<T>,
    {
        let guard = self
            .conn
            .lock()
            .map_err(|_| crate::error::CortexError::Internal("SQLite lock poisoned".into()))?;
        f(&guard)
    }
}
