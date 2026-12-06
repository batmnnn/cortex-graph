//! Node, alias, FTS5, and embedding CRUD for the Knowledge Graph Base.

use crate::db::KgbDatabase;
use crate::error::{CortexError, CortexResult};
use crate::types::{
    normalize_term, EnrichmentStatus, LifecycleState, MasteryState, NodeAliasRecord, NodeRecord,
    NodeType, SearchFilters,
};
use crate::vector::{pack_f32_le, unpack_f32_le};
use rusqlite::{params, Connection, OptionalExtension, Row};
use std::fmt;
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const NODE_COLUMNS: &str = "\
    node_id, canonical_key, display_name, node_type, domain_tag, sense_disambig, \
    summary_short, vault_bridge_md, lifecycle_state, mastery_state, pig_score, \
    zipf_rarity, vault_distance, mastery_stability, mastery_score, sighting_count, \
    distinct_apps_count, total_dwell_sec, vault_rel_path, human_zone_hash, \
    managed_zone_hash, last_vault_sync_at, enrichment_status, enriched_at, \
    first_seen_at, last_seen_at, last_reviewed_at, created_at, updated_at";

const NODE_COLUMNS_QUALIFIED: &str = "\
    nodes.node_id, nodes.canonical_key, nodes.display_name, nodes.node_type, \
    nodes.domain_tag, nodes.sense_disambig, nodes.summary_short, nodes.vault_bridge_md, \
    nodes.lifecycle_state, nodes.mastery_state, nodes.pig_score, nodes.zipf_rarity, \
    nodes.vault_distance, nodes.mastery_stability, nodes.mastery_score, nodes.sighting_count, \
    nodes.distinct_apps_count, nodes.total_dwell_sec, nodes.vault_rel_path, \
    nodes.human_zone_hash, nodes.managed_zone_hash, nodes.last_vault_sync_at, \
    nodes.enrichment_status, nodes.enriched_at, nodes.first_seen_at, nodes.last_seen_at, \
    nodes.last_reviewed_at, nodes.created_at, nodes.updated_at";

const ALIAS_SOURCES: &[&str] = &["obsidian_yaml", "mlx", "frontier_ai", "human", "lexical"];

#[derive(Debug)]
struct EnumParseErr(String);

impl fmt::Display for EnumParseErr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for EnumParseErr {}

pub(crate) fn parse_db_enum<T>(idx: usize, raw: String) -> Result<T, rusqlite::Error>
where
    T: FromStr<Err = String>,
{
    raw.parse().map_err(|message| {
        rusqlite::Error::FromSqlConversionFailure(
            idx,
            rusqlite::types::Type::Text,
            Box::new(EnumParseErr(message)),
        )
    })
}

pub(crate) fn new_entity_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
        & ((1u64 << 48) - 1);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let mixed = n
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add(millis.wrapping_mul(0xBF58_476D_1CE4_E5B9));
    let mut bits: u128 = (millis as u128) << 80;
    bits |= mixed as u128 & ((1u128 << 80) - 1);
    let mut out = [b'0'; 26];
    for i in 0..26 {
        let shift = (25 - i) * 5;
        let idx = ((bits >> shift) & 31) as usize;
        out[i] = ALPHABET[idx];
    }
    String::from_utf8(out.to_vec()).unwrap_or_else(|_| format!("id{millis:x}{n:x}"))
}

pub(crate) fn map_node(row: &Row<'_>) -> Result<NodeRecord, rusqlite::Error> {
    let node_type: String = row.get(3)?;
    let lifecycle: String = row.get(8)?;
    let mastery: String = row.get(9)?;
    let enrichment: String = row.get(22)?;
    Ok(NodeRecord {
        node_id: row.get(0)?,
        canonical_key: row.get(1)?,
        display_name: row.get(2)?,
        node_type: parse_db_enum(3, node_type)?,
        domain_tag: row.get(4)?,
        sense_disambig: row.get(5)?,
        summary_short: row.get(6)?,
        vault_bridge_md: row.get(7)?,
        lifecycle_state: parse_db_enum(8, lifecycle)?,
        mastery_state: parse_db_enum(9, mastery)?,
        pig_score: row.get(10)?,
        zipf_rarity: row.get(11)?,
        vault_distance: row.get(12)?,
        mastery_stability: row.get(13)?,
        mastery_score: row.get(14)?,
        sighting_count: row.get(15)?,
        distinct_apps_count: row.get(16)?,
        total_dwell_sec: row.get(17)?,
        vault_rel_path: row.get(18)?,
        human_zone_hash: row.get(19)?,
        managed_zone_hash: row.get(20)?,
        last_vault_sync_at: row.get(21)?,
        enrichment_status: parse_db_enum(22, enrichment)?,
        enriched_at: row.get(23)?,
        first_seen_at: row.get(24)?,
        last_seen_at: row.get(25)?,
        last_reviewed_at: row.get(26)?,
        created_at: row.get(27)?,
        updated_at: row.get(28)?,
    })
}

fn map_alias(row: &Row<'_>) -> Result<NodeAliasRecord, rusqlite::Error> {
    Ok(NodeAliasRecord {
        alias_id: row.get(0)?,
        node_id: row.get(1)?,
        alias_norm: row.get(2)?,
        alias_display: row.get(3)?,
        source: row.get(4)?,
        confidence: row.get(5)?,
        created_at: row.get(6)?,
    })
}

fn require_node_hit(changed: usize, node_id: &str) -> CortexResult<()> {
    if changed == 0 {
        Err(CortexError::NodeNotFound(node_id.to_string()))
    } else {
        Ok(())
    }
}

fn validate_alias_source(source: &str) -> CortexResult<()> {
    if ALIAS_SOURCES.contains(&source) {
        Ok(())
    } else {
        Err(CortexError::InvalidInput(format!(
            "Unknown alias source: {source}"
        )))
    }
}

fn quote_fts_token(token: &str) -> String {
    format!("\"{}\"", token.replace('"', "\"\""))
}

/// Turn arbitrary user text into an FTS5 MATCH expression.
///
/// Tokens are lowercased, stripped of operators (`"`, `*`, `:`, `^`, parentheses),
/// and quoted so a query can never be a syntax error or a column filter.
fn sanitize_fts_query(query: &str) -> String {
    let mut tokens = Vec::new();
    let mut current = String::new();
    for ch in query.chars() {
        if ch.is_alphanumeric() {
            for lower in ch.to_lowercase() {
                current.push(lower);
            }
        } else if !current.is_empty() {
            tokens.push(quote_fts_token(&current));
            current.clear();
            if tokens.len() >= 32 {
                break;
            }
        }
    }
    if !current.is_empty() && tokens.len() < 32 {
        tokens.push(quote_fts_token(&current));
    }
    tokens.join(" ")
}

fn start_of_utc_day_ms() -> i64 {
    let now = chrono::Utc::now();
    let naive = now.date_naive().and_hms_opt(0, 0, 0).unwrap();
    chrono::TimeZone::from_utc_datetime(&chrono::Utc, &naive).timestamp_millis()
}

fn write_node(conn: &Connection, sql: &str, node: &NodeRecord) -> CortexResult<()> {
    conn.execute(
        sql,
        params![
            node.node_id,
            node.canonical_key,
            node.display_name,
            node.node_type.as_str(),
            node.domain_tag,
            node.sense_disambig,
            node.summary_short,
            node.vault_bridge_md,
            node.lifecycle_state.as_str(),
            node.mastery_state.as_str(),
            node.pig_score,
            node.zipf_rarity,
            node.vault_distance,
            node.mastery_stability,
            node.mastery_score,
            node.sighting_count,
            node.distinct_apps_count,
            node.total_dwell_sec,
            node.vault_rel_path,
            node.human_zone_hash,
            node.managed_zone_hash,
            node.last_vault_sync_at,
            node.enrichment_status.as_str(),
            node.enriched_at,
            node.first_seen_at,
            node.last_seen_at,
            node.last_reviewed_at,
            node.created_at,
            node.updated_at,
        ],
    )?;
    Ok(())
}

const INSERT_NODE_SQL: &str = "\
    INSERT INTO nodes (
        node_id, canonical_key, display_name, node_type, domain_tag, sense_disambig,
        summary_short, vault_bridge_md, lifecycle_state, mastery_state, pig_score,
        zipf_rarity, vault_distance, mastery_stability, mastery_score, sighting_count,
        distinct_apps_count, total_dwell_sec, vault_rel_path, human_zone_hash,
        managed_zone_hash, last_vault_sync_at, enrichment_status, enriched_at,
        first_seen_at, last_seen_at, last_reviewed_at, created_at, updated_at
    ) VALUES (
        ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16,
        ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28, ?29
    )";

const UPSERT_NODE_SQL: &str = "\
    INSERT INTO nodes (
        node_id, canonical_key, display_name, node_type, domain_tag, sense_disambig,
        summary_short, vault_bridge_md, lifecycle_state, mastery_state, pig_score,
        zipf_rarity, vault_distance, mastery_stability, mastery_score, sighting_count,
        distinct_apps_count, total_dwell_sec, vault_rel_path, human_zone_hash,
        managed_zone_hash, last_vault_sync_at, enrichment_status, enriched_at,
        first_seen_at, last_seen_at, last_reviewed_at, created_at, updated_at
    ) VALUES (
        ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16,
        ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28, ?29
    )
    ON CONFLICT(node_id) DO UPDATE SET
        canonical_key = excluded.canonical_key,
        display_name = excluded.display_name,
        node_type = excluded.node_type,
        domain_tag = excluded.domain_tag,
        sense_disambig = excluded.sense_disambig,
        summary_short = excluded.summary_short,
        vault_bridge_md = excluded.vault_bridge_md,
        lifecycle_state = excluded.lifecycle_state,
        mastery_state = excluded.mastery_state,
        pig_score = excluded.pig_score,
        zipf_rarity = excluded.zipf_rarity,
        vault_distance = excluded.vault_distance,
        mastery_stability = excluded.mastery_stability,
        mastery_score = excluded.mastery_score,
        sighting_count = excluded.sighting_count,
        distinct_apps_count = excluded.distinct_apps_count,
        total_dwell_sec = excluded.total_dwell_sec,
        vault_rel_path = excluded.vault_rel_path,
        human_zone_hash = excluded.human_zone_hash,
        managed_zone_hash = excluded.managed_zone_hash,
        last_vault_sync_at = excluded.last_vault_sync_at,
        enrichment_status = excluded.enrichment_status,
        enriched_at = excluded.enriched_at,
        first_seen_at = MIN(nodes.first_seen_at, excluded.first_seen_at),
        last_seen_at = excluded.last_seen_at,
        last_reviewed_at = excluded.last_reviewed_at,
        updated_at = excluded.updated_at";

fn select_node(
    conn: &Connection,
    predicate: &str,
    param: &str,
) -> CortexResult<Option<NodeRecord>> {
    let sql = format!("SELECT {NODE_COLUMNS} FROM nodes WHERE {predicate} LIMIT 1");
    conn.query_row(&sql, params![param], map_node)
        .optional()
        .map_err(CortexError::from)
}

fn collect_nodes(
    conn: &Connection,
    sql: &str,
    params: impl rusqlite::Params,
) -> CortexResult<Vec<NodeRecord>> {
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(params, map_node)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

pub(crate) fn rebuild_fts_conn(conn: &Connection, node_id: &str) -> CortexResult<()> {
    let node = select_node(conn, "node_id = ?1", node_id)?;
    conn.execute("DELETE FROM fts_nodes WHERE node_id = ?1", params![node_id])?;
    let Some(node) = node else {
        return Err(CortexError::NodeNotFound(node_id.to_string()));
    };
    let mut stmt = conn.prepare(
        "SELECT alias_display, alias_norm FROM node_aliases WHERE node_id = ?1 ORDER BY created_at ASC",
    )?;
    let alias_rows = stmt.query_map(params![node_id], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut alias_text = String::new();
    for alias in alias_rows {
        let (display, norm) = alias?;
        if !alias_text.is_empty() {
            alias_text.push(' ');
        }
        alias_text.push_str(&display);
        if norm != display {
            alias_text.push(' ');
            alias_text.push_str(&norm);
        }
    }
    conn.execute(
        "INSERT INTO fts_nodes (node_id, display_name, aliases_text, summary_short, domain_tag)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            node.node_id,
            node.display_name,
            alias_text,
            node.summary_short.unwrap_or_default(),
            node.domain_tag.unwrap_or_default(),
        ],
    )?;
    Ok(())
}

impl KgbDatabase {
    pub fn insert_node(&self, node: &NodeRecord) -> CortexResult<()> {
        self.with_conn(|conn| {
            let tx = conn.unchecked_transaction()?;
            write_node(&tx, INSERT_NODE_SQL, node)?;
            rebuild_fts_conn(&tx, &node.node_id)?;
            tx.commit()?;
            Ok(())
        })
    }

    pub fn upsert_node(&self, node: &NodeRecord) -> CortexResult<()> {
        self.with_conn(|conn| {
            let tx = conn.unchecked_transaction()?;
            write_node(&tx, UPSERT_NODE_SQL, node)?;
            rebuild_fts_conn(&tx, &node.node_id)?;
            tx.commit()?;
            Ok(())
        })
    }

    pub fn get_node(&self, node_id: &str) -> CortexResult<Option<NodeRecord>> {
        self.with_conn(|conn| select_node(conn, "node_id = ?1", node_id))
    }

    pub fn get_node_by_canonical_key(&self, key: &str) -> CortexResult<Option<NodeRecord>> {
        self.with_conn(|conn| select_node(conn, "canonical_key = ?1", key))
    }

    pub fn get_node_by_vault_path(&self, rel_path: &str) -> CortexResult<Option<NodeRecord>> {
        self.with_conn(|conn| select_node(conn, "vault_rel_path = ?1", rel_path))
    }

    pub fn list_nodes(&self, filters: &SearchFilters) -> CortexResult<Vec<NodeRecord>> {
        let node_type = filters.node_type.map(|value| value.as_str().to_string());
        let lifecycle = filters
            .lifecycle_state
            .map(|value| value.as_str().to_string());
        let mastery = filters
            .mastery_state
            .map(|value| value.as_str().to_string());
        let domain = filters.domain_tag.clone();
        let limit = filters
            .limit
            .and_then(|value| i64::try_from(value).ok())
            .unwrap_or(i64::MAX);
        let sql = format!(
            "SELECT {NODE_COLUMNS} FROM nodes
             WHERE (?1 IS NULL OR node_type = ?1)
               AND (?2 IS NULL OR lifecycle_state = ?2)
               AND (?3 IS NULL OR mastery_state = ?3)
               AND (?4 IS NULL OR domain_tag = ?4)
             ORDER BY pig_score DESC, last_seen_at DESC, node_id ASC
             LIMIT ?5"
        );
        self.with_conn(|conn| {
            collect_nodes(
                conn,
                &sql,
                params![node_type, lifecycle, mastery, domain, limit],
            )
        })
    }

    pub fn list_all_nodes(&self) -> CortexResult<Vec<NodeRecord>> {
        let sql = format!("SELECT {NODE_COLUMNS} FROM nodes ORDER BY updated_at DESC, node_id ASC");
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map([], map_node)?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
    }

    pub fn update_node_lifecycle(&self, node_id: &str, state: LifecycleState) -> CortexResult<()> {
        let now = crate::types::now_ms();
        self.with_conn(|conn| {
            let changed = conn.execute(
                "UPDATE nodes SET lifecycle_state = ?1, updated_at = ?2 WHERE node_id = ?3",
                params![state.as_str(), now, node_id],
            )?;
            require_node_hit(changed, node_id)
        })
    }

    pub fn update_node_mastery(
        &self,
        node_id: &str,
        state: MasteryState,
        score: f64,
        stability: f64,
    ) -> CortexResult<()> {
        let now = crate::types::now_ms();
        self.with_conn(|conn| {
            let changed = conn.execute(
                "UPDATE nodes
                 SET mastery_state = ?1, mastery_score = ?2, mastery_stability = ?3,
                     last_reviewed_at = ?4, updated_at = ?4
                 WHERE node_id = ?5",
                params![state.as_str(), score, stability, now, node_id],
            )?;
            require_node_hit(changed, node_id)
        })
    }

    pub fn update_node_enrichment(
        &self,
        node_id: &str,
        summary: &str,
        bridge_md: &str,
        status: EnrichmentStatus,
    ) -> CortexResult<()> {
        let now = crate::types::now_ms();
        let enriched_at = match status {
            EnrichmentStatus::Enriched | EnrichmentStatus::LocalOnly | EnrichmentStatus::Failed => {
                Some(now)
            }
            EnrichmentStatus::None | EnrichmentStatus::Queued => None,
        };
        self.with_conn(|conn| {
            let tx = conn.unchecked_transaction()?;
            let changed = tx.execute(
                "UPDATE nodes
                 SET summary_short = ?1, vault_bridge_md = ?2, enrichment_status = ?3,
                     enriched_at = COALESCE(?4, enriched_at), updated_at = ?5
                 WHERE node_id = ?6",
                params![
                    summary,
                    bridge_md,
                    status.as_str(),
                    enriched_at,
                    now,
                    node_id
                ],
            )?;
            require_node_hit(changed, node_id)?;
            rebuild_fts_conn(&tx, node_id)?;
            tx.commit()?;
            Ok(())
        })
    }

    pub fn update_node_vault_sync(
        &self,
        node_id: &str,
        rel_path: Option<&str>,
        human_hash: Option<&str>,
        managed_hash: Option<&str>,
    ) -> CortexResult<()> {
        let now = crate::types::now_ms();
        self.with_conn(|conn| {
            let changed = conn.execute(
                "UPDATE nodes
                 SET vault_rel_path = ?1, human_zone_hash = ?2, managed_zone_hash = ?3,
                     last_vault_sync_at = ?4, updated_at = ?4
                 WHERE node_id = ?5",
                params![rel_path, human_hash, managed_hash, now, node_id],
            )?;
            require_node_hit(changed, node_id)
        })
    }

    pub fn record_node_sighting(
        &self,
        node_id: &str,
        dwell_sec: i64,
        pig_score: f64,
        vault_distance: f64,
    ) -> CortexResult<()> {
        let now = crate::types::now_ms();
        self.with_conn(|conn| {
            let changed = conn.execute(
                "UPDATE nodes
                 SET sighting_count = sighting_count + 1,
                     total_dwell_sec = total_dwell_sec + ?1,
                     pig_score = ?2,
                     vault_distance = ?3,
                     last_seen_at = ?4,
                     updated_at = ?4,
                     mastery_state = CASE
                         WHEN mastery_state = 'unseen' THEN 'encountered'
                         ELSE mastery_state
                     END
                 WHERE node_id = ?5",
                params![dwell_sec, pig_score, vault_distance, now, node_id],
            )?;
            require_node_hit(changed, node_id)
        })
    }

    pub fn add_alias(
        &self,
        node_id: &str,
        alias_display: &str,
        source: &str,
        confidence: f64,
    ) -> CortexResult<NodeAliasRecord> {
        validate_alias_source(source)?;
        let alias_norm = normalize_term(alias_display);
        if alias_norm.is_empty() {
            return Err(CortexError::InvalidInput(
                "Alias normalizes to an empty string".into(),
            ));
        }
        let alias_id = new_entity_id();
        let now = crate::types::now_ms();
        self.with_conn(|conn| {
            let exists: i64 = conn.query_row(
                "SELECT COUNT(*) FROM nodes WHERE node_id = ?1",
                params![node_id],
                |row| row.get(0),
            )?;
            if exists == 0 {
                return Err(CortexError::NodeNotFound(node_id.to_string()));
            }
            let tx = conn.unchecked_transaction()?;
            tx.execute(
                "INSERT INTO node_aliases (
                    alias_id, node_id, alias_norm, alias_display, source, confidence, created_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(alias_norm, node_id) DO UPDATE SET
                    alias_display = excluded.alias_display,
                    source = excluded.source,
                    confidence = excluded.confidence",
                params![
                    alias_id,
                    node_id,
                    alias_norm,
                    alias_display,
                    source,
                    confidence,
                    now
                ],
            )?;
            let alias = tx.query_row(
                "SELECT alias_id, node_id, alias_norm, alias_display, source, confidence, created_at
                 FROM node_aliases WHERE alias_norm = ?1 AND node_id = ?2",
                params![alias_norm, node_id],
                map_alias,
            )?;
            rebuild_fts_conn(&tx, node_id)?;
            tx.commit()?;
            Ok(alias)
        })
    }

    pub fn list_aliases(&self, node_id: &str) -> CortexResult<Vec<NodeAliasRecord>> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT alias_id, node_id, alias_norm, alias_display, source, confidence, created_at
                 FROM node_aliases WHERE node_id = ?1
                 ORDER BY created_at ASC, alias_display ASC",
            )?;
            let rows = stmt.query_map(params![node_id], map_alias)?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
    }

    pub fn find_node_by_alias_norm(&self, alias_norm: &str) -> CortexResult<Option<NodeRecord>> {
        let normalized = normalize_term(alias_norm);
        if normalized.is_empty() {
            return Ok(None);
        }
        self.with_conn(|conn| {
            let sql = format!(
                "SELECT {NODE_COLUMNS_QUALIFIED}
                 FROM nodes
                 JOIN node_aliases ON node_aliases.node_id = nodes.node_id
                 WHERE node_aliases.alias_norm = ?1
                 ORDER BY node_aliases.confidence DESC, node_aliases.created_at DESC
                 LIMIT 1"
            );
            conn.query_row(&sql, params![normalized], map_node)
                .optional()
                .map_err(CortexError::from)
        })
    }

    pub fn rebuild_fts_for_node(&self, node_id: &str) -> CortexResult<()> {
        self.with_conn(|conn| {
            let tx = conn.unchecked_transaction()?;
            rebuild_fts_conn(&tx, node_id)?;
            tx.commit()?;
            Ok(())
        })
    }

    pub fn search_fts(&self, query: &str, limit: usize) -> CortexResult<Vec<NodeRecord>> {
        let match_query = sanitize_fts_query(query);
        if match_query.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        let limit_i64 = i64::try_from(limit).unwrap_or(i64::MAX);
        let sql = format!(
            "WITH hits AS (
                SELECT node_id, bm25(fts_nodes) AS rank
                FROM fts_nodes
                WHERE fts_nodes MATCH ?1
                ORDER BY rank
                LIMIT ?2
             )
             SELECT {NODE_COLUMNS_QUALIFIED}
             FROM hits
             JOIN nodes ON nodes.node_id = hits.node_id
             ORDER BY hits.rank, nodes.node_id ASC"
        );
        self.with_conn(
            |conn| match collect_nodes(conn, &sql, params![match_query, limit_i64]) {
                Ok(nodes) => Ok(nodes),
                Err(CortexError::Database(error)) => {
                    let message = error.to_string().to_ascii_lowercase();
                    if message.contains("fts5") || message.contains("syntax") {
                        Ok(Vec::new())
                    } else {
                        Err(CortexError::Database(error))
                    }
                }
                Err(other) => Err(other),
            },
        )
    }

    pub fn save_embedding(&self, node_id: &str, model_id: &str, vec: &[f32]) -> CortexResult<()> {
        let blob = pack_f32_le(vec);
        let dims = i64::try_from(vec.len()).unwrap_or(i64::MAX);
        let now = crate::types::now_ms();
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO node_embeddings (node_id, model_id, dims, vector_blob, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(node_id) DO UPDATE SET
                    model_id = excluded.model_id,
                    dims = excluded.dims,
                    vector_blob = excluded.vector_blob,
                    updated_at = excluded.updated_at",
                params![node_id, model_id, dims, blob, now],
            )?;
            Ok(())
        })
    }

    pub fn load_all_embeddings(&self) -> CortexResult<Vec<(String, Vec<f32>)>> {
        self.with_conn(|conn| {
            let mut stmt = conn
                .prepare("SELECT node_id, vector_blob FROM node_embeddings ORDER BY node_id ASC")?;
            let rows = stmt.query_map([], |row| {
                let node_id: String = row.get(0)?;
                let blob: Vec<u8> = row.get(1)?;
                Ok((node_id, unpack_f32_le(&blob)))
            })?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
    }

    pub fn delete_node(&self, node_id: &str) -> CortexResult<()> {
        self.with_conn(|conn| {
            let tx = conn.unchecked_transaction()?;
            tx.execute("DELETE FROM fts_nodes WHERE node_id = ?1", params![node_id])?;
            let changed = tx.execute("DELETE FROM nodes WHERE node_id = ?1", params![node_id])?;
            tx.commit()?;
            require_node_hit(changed, node_id)
        })
    }

    pub fn count_promoted_today(&self) -> CortexResult<usize> {
        let start = start_of_utc_day_ms();
        self.with_conn(|conn| {
            let count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM nodes
                 WHERE lifecycle_state = 'promoted' AND updated_at >= ?1",
                params![start],
                |row| row.get(0),
            )?;
            Ok(usize::try_from(count).unwrap_or(0))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::KgbDatabase;
    use crate::types::{
        make_canonical_key, EnrichmentStatus, LifecycleState, MasteryState, NodeRecord, NodeType,
        SearchFilters,
    };

    fn sample(id: &str, name: &str) -> NodeRecord {
        let now = 1_700_000_000_000;
        NodeRecord {
            node_id: id.to_string(),
            canonical_key: make_canonical_key(NodeType::Concept, name),
            display_name: name.to_string(),
            node_type: NodeType::Concept,
            domain_tag: Some("llm-inference".into()),
            sense_disambig: None,
            summary_short: Some(format!("{name} anchor")),
            vault_bridge_md: None,
            lifecycle_state: LifecycleState::Radar,
            mastery_state: MasteryState::Unseen,
            pig_score: 0.42,
            zipf_rarity: 0.7,
            vault_distance: 0.8,
            mastery_stability: 7.0,
            mastery_score: 0.1,
            sighting_count: 0,
            distinct_apps_count: 1,
            total_dwell_sec: 0,
            vault_rel_path: None,
            human_zone_hash: None,
            managed_zone_hash: None,
            last_vault_sync_at: None,
            enrichment_status: EnrichmentStatus::None,
            enriched_at: None,
            first_seen_at: now,
            last_seen_at: now,
            last_reviewed_at: None,
            created_at: now,
            updated_at: now,
        }
    }

    #[test]
    fn entity_ids_are_unique_and_crockford() {
        let mut seen = std::collections::HashSet::new();
        for _ in 0..200 {
            let id = new_entity_id();
            assert_eq!(id.len(), 26);
            assert!(id
                .chars()
                .all(|ch| "0123456789ABCDEFGHJKMNPQRSTVWXYZ".contains(ch)));
            assert!(seen.insert(id));
        }
    }

    #[test]
    fn node_crud_aliases_fts_embeddings_and_sightings() {
        let db = KgbDatabase::open_in_memory().unwrap();
        let mut node = sample("n-kv", "KV Cache");
        db.insert_node(&node).unwrap();
        assert!(db.insert_node(&node).is_err());

        let loaded = db.get_node("n-kv").unwrap().unwrap();
        assert_eq!(loaded.display_name, "KV Cache");
        assert_eq!(loaded.node_type, NodeType::Concept);
        assert_eq!(
            db.get_node_by_canonical_key(&node.canonical_key)
                .unwrap()
                .unwrap()
                .node_id,
            "n-kv"
        );
        assert!(db.get_node("missing").unwrap().is_none());

        node.display_name = "KV Cache (revised)".into();
        node.pig_score = 0.91;
        node.created_at = 42;
        node.updated_at = 1_800_000_000_000;
        db.upsert_node(&node).unwrap();
        let revised = db.get_node("n-kv").unwrap().unwrap();
        assert_eq!(revised.display_name, "KV Cache (revised)");
        assert_eq!(revised.pig_score, 0.91);
        assert_eq!(revised.created_at, 1_700_000_000_000);

        db.update_node_lifecycle("n-kv", LifecycleState::Promoted)
            .unwrap();
        db.update_node_mastery("n-kv", MasteryState::Learning, 0.4, 14.0)
            .unwrap();
        db.update_node_enrichment(
            "n-kv",
            "10-second anchor",
            "Bridges [[Memory Wall]]",
            EnrichmentStatus::Enriched,
        )
        .unwrap();
        db.update_node_vault_sync(
            "n-kv",
            Some("Concepts/KV Cache.md"),
            Some("human-hash"),
            Some("managed-hash"),
        )
        .unwrap();
        let synced = db
            .get_node_by_vault_path("Concepts/KV Cache.md")
            .unwrap()
            .unwrap();
        assert_eq!(synced.lifecycle_state, LifecycleState::Promoted);
        assert_eq!(synced.mastery_state, MasteryState::Learning);
        assert_eq!(synced.mastery_score, 0.4);
        assert_eq!(synced.mastery_stability, 14.0);
        assert_eq!(synced.summary_short.as_deref(), Some("10-second anchor"));
        assert_eq!(synced.enrichment_status, EnrichmentStatus::Enriched);
        assert!(synced.enriched_at.is_some());
        assert_eq!(synced.human_zone_hash.as_deref(), Some("human-hash"));
        assert!(synced.last_vault_sync_at.is_some());
        assert!(synced.last_reviewed_at.is_some());

        db.record_node_sighting("n-kv", 30, 0.88, 0.33).unwrap();
        let seen = db.get_node("n-kv").unwrap().unwrap();
        assert_eq!(seen.sighting_count, 1);
        assert_eq!(seen.total_dwell_sec, 30);
        assert_eq!(seen.pig_score, 0.88);
        assert_eq!(seen.vault_distance, 0.33);
        assert_eq!(seen.mastery_state, MasteryState::Learning);

        let fresh = sample("n-fresh", "Fresh Concept");
        db.insert_node(&fresh).unwrap();
        db.record_node_sighting("n-fresh", 5, 0.5, 1.0).unwrap();
        assert_eq!(
            db.get_node("n-fresh").unwrap().unwrap().mastery_state,
            MasteryState::Encountered
        );

        let alias = db.add_alias("n-kv", "KV-Cache", "lexical", 1.0).unwrap();
        assert_eq!(alias.alias_norm, "kv cache");
        assert_eq!(db.list_aliases("n-kv").unwrap().len(), 1);
        assert_eq!(
            db.find_node_by_alias_norm("KV-Cache")
                .unwrap()
                .unwrap()
                .node_id,
            "n-kv"
        );
        assert!(db.add_alias("n-kv", "!!!", "lexical", 1.0).is_err());
        assert!(db.add_alias("n-kv", "Nope", "not-a-source", 1.0).is_err());
        assert!(db
            .update_node_lifecycle("missing", LifecycleState::Radar)
            .is_err());

        let mut other = sample("n-other", "Importance Sampling");
        other.pig_score = 0.2;
        other.node_type = NodeType::Algorithm;
        other.canonical_key = make_canonical_key(NodeType::Algorithm, "Importance Sampling");
        other.domain_tag = Some("monte-carlo".into());
        db.insert_node(&other).unwrap();

        let filters = SearchFilters {
            node_type: Some(NodeType::Algorithm),
            lifecycle_state: Some(LifecycleState::Radar),
            mastery_state: None,
            domain_tag: Some("monte-carlo".into()),
            limit: Some(10),
        };
        let listed = db.list_nodes(&filters).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].node_id, "n-other");
        assert!(db.list_all_nodes().unwrap().len() >= 3);

        db.rebuild_fts_for_node("n-kv").unwrap();
        let hits = db.search_fts("kv cache", 5).unwrap();
        assert!(hits.iter().any(|hit| hit.node_id == "n-kv"));
        assert!(db
            .search_fts("\"kv\" OR (cache:*) ^ DROP TABLE; '--", 5)
            .is_ok());
        assert!(db.search_fts("***", 5).unwrap().is_empty());
        assert!(db.search_fts("kv", 0).unwrap().is_empty());

        let vector = vec![0.25f32, -1.5, 0.0, 42.0];
        db.save_embedding("n-kv", crate::vector::MODEL_ID, &vector)
            .unwrap();
        db.save_embedding("n-other", crate::vector::MODEL_ID, &[1.0, 2.0])
            .unwrap();
        let loaded_vectors = db.load_all_embeddings().unwrap();
        let kv_vec = loaded_vectors.iter().find(|(id, _)| id == "n-kv").unwrap();
        assert_eq!(kv_vec.1, vector);

        assert!(db.count_promoted_today().unwrap() >= 1);
        let mut ancient = sample("n-old", "Ancient Promoted");
        ancient.lifecycle_state = LifecycleState::Promoted;
        ancient.updated_at = 0;
        ancient.created_at = 0;
        db.insert_node(&ancient).unwrap();
        let promoted_today = db.count_promoted_today().unwrap();
        db.update_node_lifecycle("n-old", LifecycleState::Promoted)
            .unwrap();
        assert!(db.count_promoted_today().unwrap() >= promoted_today);

        db.delete_node("n-other").unwrap();
        assert!(db.get_node("n-other").unwrap().is_none());
        assert!(db.delete_node("n-other").is_err());
        assert!(db.search_fts("importance sampling", 5).unwrap().is_empty());
    }
}
