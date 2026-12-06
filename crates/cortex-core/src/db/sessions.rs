//! Work sessions, episodic observations, reading items, mastery events,
//! outbound audit, calibration, graph stats, and retroactive amnesia.

use crate::db::nodes::{new_entity_id, parse_db_enum};
use crate::db::KgbDatabase;
use crate::error::{CortexError, CortexResult};
use crate::types::{
    AttentionRole, AuditEntryRecord, CaptureTier, ForgetStats, GraphStats, ObservationRecord,
    ReadingItemRecord, ReadingRung, WorkSessionRecord,
};
use rusqlite::{params, OptionalExtension, Row, Transaction};

const SESSION_COLUMNS: &str = "\
    session_id, inferred_topic, primary_project_id, started_at, ended_at, \
    total_active_sec, canvas_rel_path";

const OBS_COLUMNS: &str = "\
    obs_id, node_id, session_id, app_bundle_id, app_name, window_title_redacted, \
    source_locator, capture_tier, attention_role, dwell_sec, switch_count, \
    was_highlighted, context_sentence, observed_at";

const READING_COLUMNS: &str = "\
    item_id, node_id, rung, title, venue, url, why_relevant, verification_status, \
    http_status, verified_at, user_read_state, created_at";

const AUDIT_COLUMNS: &str = "\
    audit_id, provider, model_name, node_id, payload_json, input_tokens, \
    output_tokens, estimated_cost_usd, sent_at";

const MASTERY_EVENT_TYPES: &[&str] = &[
    "hud_promote",
    "hud_dismiss",
    "mark_mastered",
    "human_note_edit",
    "applied_in_ide",
    "reading_completed",
    "recall_pass",
    "recall_lapse",
];

fn map_session(row: &Row<'_>) -> Result<WorkSessionRecord, rusqlite::Error> {
    Ok(WorkSessionRecord {
        session_id: row.get(0)?,
        inferred_topic: row.get(1)?,
        primary_project_id: row.get(2)?,
        started_at: row.get(3)?,
        ended_at: row.get(4)?,
        total_active_sec: row.get(5)?,
        canvas_rel_path: row.get(6)?,
    })
}

fn map_observation(row: &Row<'_>) -> Result<ObservationRecord, rusqlite::Error> {
    let tier: String = row.get(7)?;
    let role: String = row.get(8)?;
    let highlighted: i64 = row.get(11)?;
    Ok(ObservationRecord {
        obs_id: row.get(0)?,
        node_id: row.get(1)?,
        session_id: row.get(2)?,
        app_bundle_id: row.get(3)?,
        app_name: row.get(4)?,
        window_title_redacted: row.get(5)?,
        source_locator: row.get(6)?,
        capture_tier: parse_db_enum(7, tier)?,
        attention_role: parse_db_enum(8, role)?,
        dwell_sec: row.get(9)?,
        switch_count: row.get(10)?,
        was_highlighted: highlighted != 0,
        context_sentence: row.get(12)?,
        observed_at: row.get(13)?,
    })
}

fn map_reading(row: &Row<'_>) -> Result<ReadingItemRecord, rusqlite::Error> {
    let rung: String = row.get(2)?;
    Ok(ReadingItemRecord {
        item_id: row.get(0)?,
        node_id: row.get(1)?,
        rung: parse_db_enum(2, rung)?,
        title: row.get(3)?,
        venue: row.get(4)?,
        url: row.get(5)?,
        why_relevant: row.get(6)?,
        verification_status: row.get(7)?,
        http_status: row.get(8)?,
        verified_at: row.get(9)?,
        user_read_state: row.get(10)?,
        created_at: row.get(11)?,
    })
}

fn map_audit(row: &Row<'_>) -> Result<AuditEntryRecord, rusqlite::Error> {
    Ok(AuditEntryRecord {
        audit_id: row.get(0)?,
        provider: row.get(1)?,
        model_name: row.get(2)?,
        node_id: row.get(3)?,
        payload_json: row.get(4)?,
        input_tokens: row.get(5)?,
        output_tokens: row.get(6)?,
        estimated_cost_usd: row.get(7)?,
        sent_at: row.get(8)?,
    })
}

fn require_session(changed: usize, session_id: &str) -> CortexResult<()> {
    if changed == 0 {
        Err(CortexError::SessionNotFound(session_id.to_string()))
    } else {
        Ok(())
    }
}

fn start_of_utc_month_ms() -> i64 {
    let now = chrono::Utc::now();
    let date = now.date_naive().with_day(1).unwrap();
    let naive = date.and_hms_opt(0, 0, 0).unwrap();
    chrono::TimeZone::from_utc_datetime(&chrono::Utc, &naive).timestamp_millis()
}

fn validate_reading(item: &ReadingItemRecord) -> CortexResult<()> {
    match item.verification_status.as_str() {
        "verified_live" | "unverified" | "dead" => {}
        other => {
            return Err(CortexError::InvalidInput(format!(
                "Unknown verification_status: {other}"
            )))
        }
    }
    match item.user_read_state.as_str() {
        "unread" | "opened" | "completed" | "dismissed" => Ok(()),
        other => Err(CortexError::InvalidInput(format!(
            "Unknown user_read_state: {other}"
        ))),
    }
}

fn like_pattern(needle: &str) -> String {
    let mut escaped = String::new();
    for ch in needle.chars() {
        if matches!(ch, '%' | '_' | '\\') {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    format!("%{escaped}%")
}

fn load_session(conn: &rusqlite::Connection, session_id: &str) -> CortexResult<WorkSessionRecord> {
    let sql = format!("SELECT {SESSION_COLUMNS} FROM work_sessions WHERE session_id = ?1");
    conn.query_row(&sql, params![session_id], map_session)
        .optional()?
        .ok_or_else(|| CortexError::SessionNotFound(session_id.to_string()))
}

/// Delete observations matching `where_sql`, rewind node sighting counters, and
/// drop radar nodes that no longer have any episodic evidence.
fn purge_observations(
    tx: &Transaction<'_>,
    where_sql: &str,
    params: &[&dyn rusqlite::types::ToSql],
) -> CortexResult<ForgetStats> {
    let select_sql = format!(
        "SELECT node_id, COUNT(*), CAST(COALESCE(SUM(dwell_sec), 0) AS INTEGER)
         FROM observations WHERE {where_sql} GROUP BY node_id"
    );
    let mut stmt = tx.prepare(&select_sql)?;
    let aggregates = stmt.query_map(params, |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, i64>(2)?,
        ))
    })?;
    let mut per_node = Vec::new();
    let mut observations_deleted: i64 = 0;
    for row in aggregates {
        let (node_id, count, dwell) = row?;
        observations_deleted += count;
        per_node.push((node_id, count, dwell));
    }
    drop(stmt);

    tx.execute(
        &format!("DELETE FROM observations WHERE {where_sql}"),
        params,
    )?;

    let now = crate::types::now_ms();
    let mut orphan_radar_deleted = 0usize;
    for (node_id, count, dwell) in &per_node {
        tx.execute(
            "UPDATE nodes
             SET sighting_count = MAX(0, sighting_count - ?1),
                 total_dwell_sec = MAX(0, total_dwell_sec - ?2),
                 updated_at = ?3
             WHERE node_id = ?4",
            params![count, dwell, now, node_id],
        )?;
        let remaining: i64 = tx.query_row(
            "SELECT COUNT(*) FROM observations WHERE node_id = ?1",
            params![node_id],
            |row| row.get(0),
        )?;
        let lifecycle: Option<String> = tx
            .query_row(
                "SELECT lifecycle_state FROM nodes WHERE node_id = ?1",
                params![node_id],
                |row| row.get(0),
            )
            .optional()?;
        if remaining == 0 && lifecycle.as_deref() == Some("radar") {
            tx.execute("DELETE FROM fts_nodes WHERE node_id = ?1", params![node_id])?;
            let deleted = tx.execute("DELETE FROM nodes WHERE node_id = ?1", params![node_id])?;
            orphan_radar_deleted += deleted;
        }
    }

    Ok(ForgetStats {
        observations_deleted: usize::try_from(observations_deleted).unwrap_or(0),
        orphan_radar_deleted,
    })
}

impl KgbDatabase {
    /// Return the open session when `now_ms` is within `gap_ms` of its latest
    /// activity (start, newest observation, or `ended_at`). Otherwise close the
    /// stale session and open a new one.
    pub fn get_or_create_active_session(
        &self,
        now_ms: i64,
        gap_ms: i64,
    ) -> CortexResult<WorkSessionRecord> {
        let gap_ms = gap_ms.max(0);
        self.with_conn(|conn| {
            let tx = conn.unchecked_transaction()?;
            let latest_sql = format!(
                "SELECT {SESSION_COLUMNS} FROM work_sessions
                 ORDER BY started_at DESC, session_id DESC LIMIT 1"
            );
            let latest = tx.query_row(&latest_sql, [], map_session).optional()?;
            if let Some(session) = latest {
                let max_obs: Option<i64> = tx.query_row(
                    "SELECT MAX(observed_at) FROM observations WHERE session_id = ?1",
                    params![session.session_id],
                    |row| row.get(0),
                )?;
                let mut last_activity = session.started_at;
                if let Some(observed) = max_obs {
                    last_activity = last_activity.max(observed);
                }
                if let Some(ended) = session.ended_at {
                    last_activity = last_activity.max(ended);
                }
                if now_ms.saturating_sub(last_activity) <= gap_ms {
                    if session.ended_at.is_some() {
                        tx.execute(
                            "UPDATE work_sessions SET ended_at = NULL WHERE session_id = ?1",
                            params![session.session_id],
                        )?;
                    }
                    let fresh = load_session(&tx, &session.session_id)?;
                    tx.commit()?;
                    return Ok(fresh);
                } else if session.ended_at.is_none() {
                    tx.execute(
                        "UPDATE work_sessions SET ended_at = ?1 WHERE session_id = ?2",
                        params![last_activity, session.session_id],
                    )?;
                }
            }

            let session = WorkSessionRecord {
                session_id: new_entity_id(),
                inferred_topic: None,
                primary_project_id: None,
                started_at: now_ms,
                ended_at: None,
                total_active_sec: 0,
                canvas_rel_path: None,
            };
            tx.execute(
                "INSERT INTO work_sessions (
                    session_id, inferred_topic, primary_project_id, started_at, ended_at,
                    total_active_sec, canvas_rel_path
                 ) VALUES (?1, NULL, NULL, ?2, NULL, 0, NULL)",
                params![session.session_id, session.started_at],
            )?;
            tx.commit()?;
            Ok(session)
        })
    }

    pub fn update_session_topic(
        &self,
        session_id: &str,
        topic: &str,
        primary_project_id: Option<&str>,
    ) -> CortexResult<()> {
        self.with_conn(|conn| {
            let changed = conn.execute(
                "UPDATE work_sessions
                 SET inferred_topic = ?1, primary_project_id = ?2
                 WHERE session_id = ?3",
                params![topic, primary_project_id, session_id],
            )?;
            require_session(changed, session_id)
        })
    }

    pub fn update_session_canvas(
        &self,
        session_id: &str,
        canvas_rel_path: &str,
    ) -> CortexResult<()> {
        self.with_conn(|conn| {
            let changed = conn.execute(
                "UPDATE work_sessions SET canvas_rel_path = ?1 WHERE session_id = ?2",
                params![canvas_rel_path, session_id],
            )?;
            require_session(changed, session_id)
        })
    }

    pub fn list_sessions(&self, limit: usize) -> CortexResult<Vec<WorkSessionRecord>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let limit_i64 = i64::try_from(limit).unwrap_or(i64::MAX);
        let sql = format!(
            "SELECT {SESSION_COLUMNS} FROM work_sessions
             ORDER BY started_at DESC, session_id DESC LIMIT ?1"
        );
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(params![limit_i64], map_session)?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
    }

    pub fn insert_observation(&self, obs: &ObservationRecord) -> CortexResult<()> {
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO observations (
                    obs_id, node_id, session_id, app_bundle_id, app_name, window_title_redacted,
                    source_locator, capture_tier, attention_role, dwell_sec, switch_count,
                    was_highlighted, context_sentence, observed_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
                params![
                    obs.obs_id,
                    obs.node_id,
                    obs.session_id,
                    obs.app_bundle_id,
                    obs.app_name,
                    obs.window_title_redacted,
                    obs.source_locator,
                    obs.capture_tier.as_str(),
                    obs.attention_role.as_str(),
                    obs.dwell_sec,
                    obs.switch_count,
                    if obs.was_highlighted { 1 } else { 0 },
                    obs.context_sentence,
                    obs.observed_at,
                ],
            )?;
            Ok(())
        })
    }

    pub fn list_observations_for_node(
        &self,
        node_id: &str,
        limit: usize,
    ) -> CortexResult<Vec<ObservationRecord>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let limit_i64 = i64::try_from(limit).unwrap_or(i64::MAX);
        let sql = format!(
            "SELECT {OBS_COLUMNS} FROM observations
             WHERE node_id = ?1
             ORDER BY observed_at DESC, obs_id DESC
             LIMIT ?2"
        );
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(params![node_id, limit_i64], map_observation)?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
    }

    pub fn list_observations_for_session(
        &self,
        session_id: &str,
    ) -> CortexResult<Vec<ObservationRecord>> {
        let sql = format!(
            "SELECT {OBS_COLUMNS} FROM observations
             WHERE session_id = ?1
             ORDER BY observed_at ASC, obs_id ASC"
        );
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(params![session_id], map_observation)?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
    }

    pub fn upsert_reading_item(&self, item: &ReadingItemRecord) -> CortexResult<()> {
        validate_reading(item)?;
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO reading_items (
                    item_id, node_id, rung, title, venue, url, why_relevant, verification_status,
                    http_status, verified_at, user_read_state, created_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                 ON CONFLICT(node_id, url) DO UPDATE SET
                    rung = excluded.rung,
                    title = excluded.title,
                    venue = excluded.venue,
                    why_relevant = excluded.why_relevant,
                    verification_status = excluded.verification_status,
                    http_status = excluded.http_status,
                    verified_at = excluded.verified_at,
                    user_read_state = excluded.user_read_state",
                params![
                    item.item_id,
                    item.node_id,
                    item.rung.as_str(),
                    item.title,
                    item.venue,
                    item.url,
                    item.why_relevant,
                    item.verification_status,
                    item.http_status,
                    item.verified_at,
                    item.user_read_state,
                    item.created_at,
                ],
            )?;
            Ok(())
        })
    }

    pub fn list_reading_items(&self, node_id: &str) -> CortexResult<Vec<ReadingItemRecord>> {
        let sql = format!(
            "SELECT {READING_COLUMNS} FROM reading_items
             WHERE node_id = ?1
             ORDER BY created_at ASC, item_id ASC"
        );
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(params![node_id], map_reading)?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
    }

    pub fn insert_mastery_event(
        &self,
        node_id: &str,
        event_type: &str,
        delta_stability: f64,
        pig_snapshot_json: Option<&str>,
    ) -> CortexResult<()> {
        if !MASTERY_EVENT_TYPES.contains(&event_type) {
            return Err(CortexError::InvalidInput(format!(
                "Unknown mastery event_type: {event_type}"
            )));
        }
        let event_id = new_entity_id();
        let now = crate::types::now_ms();
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO mastery_events (
                    event_id, node_id, event_type, delta_stability, pig_snapshot_json, created_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    event_id,
                    node_id,
                    event_type,
                    delta_stability,
                    pig_snapshot_json,
                    now
                ],
            )?;
            Ok(())
        })
    }

    pub fn insert_audit_entry(&self, entry: &AuditEntryRecord) -> CortexResult<()> {
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO outbound_audit_log (
                    audit_id, provider, model_name, node_id, payload_json, input_tokens,
                    output_tokens, estimated_cost_usd, sent_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    entry.audit_id,
                    entry.provider,
                    entry.model_name,
                    entry.node_id,
                    entry.payload_json,
                    entry.input_tokens,
                    entry.output_tokens,
                    entry.estimated_cost_usd,
                    entry.sent_at,
                ],
            )?;
            Ok(())
        })
    }

    pub fn list_audit_entries(
        &self,
        limit: usize,
        offset: usize,
    ) -> CortexResult<Vec<AuditEntryRecord>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let limit_i64 = i64::try_from(limit).unwrap_or(i64::MAX);
        let offset_i64 = i64::try_from(offset).unwrap_or(i64::MAX);
        let sql = format!(
            "SELECT {AUDIT_COLUMNS} FROM outbound_audit_log
             ORDER BY sent_at DESC, audit_id DESC
             LIMIT ?1 OFFSET ?2"
        );
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(params![limit_i64, offset_i64], map_audit)?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
    }

    pub fn monthly_spend_usd(&self) -> CortexResult<f64> {
        let start = start_of_utc_month_ms();
        self.with_conn(|conn| {
            let total: f64 = conn.query_row(
                "SELECT COALESCE(SUM(estimated_cost_usd), 0.0)
                 FROM outbound_audit_log WHERE sent_at >= ?1",
                params![start],
                |row| row.get(0),
            )?;
            Ok(total)
        })
    }

    pub fn forget_since(&self, since_ms: i64) -> CortexResult<ForgetStats> {
        self.with_conn(|conn| {
            let tx = conn.unchecked_transaction()?;
            let since_param: &dyn rusqlite::types::ToSql = &since_ms;
            let stats = purge_observations(&tx, "observed_at >= ?1", &[since_param])?;
            tx.commit()?;
            Ok(stats)
        })
    }

    pub fn forget_domain_or_app(&self, needle: &str) -> CortexResult<ForgetStats> {
        let trimmed = needle.trim();
        if trimmed.is_empty() {
            return Err(CortexError::InvalidInput(
                "Forget target must not be empty".into(),
            ));
        }
        let pattern = like_pattern(&trimmed.to_lowercase());
        self.with_conn(|conn| {
            let tx = conn.unchecked_transaction()?;
            let pattern_param: &dyn rusqlite::types::ToSql = &pattern;
            let stats = purge_observations(
                &tx,
                "LOWER(app_bundle_id) LIKE ?1 ESCAPE '\\'
                 OR LOWER(app_name) LIKE ?1 ESCAPE '\\'
                 OR LOWER(COALESCE(source_locator, '')) LIKE ?1 ESCAPE '\\'
                 OR LOWER(COALESCE(window_title_redacted, '')) LIKE ?1 ESCAPE '\\'",
                &[pattern_param],
            )?;
            tx.commit()?;
            Ok(stats)
        })
    }

    pub fn get_graph_stats(&self, monthly_budget_usd: f64) -> CortexResult<GraphStats> {
        let monthly_spend_usd = self.monthly_spend_usd()?;
        self.with_conn(|conn| {
            let (total_nodes, promoted_nodes, frontier_nodes, radar_nodes, mastered_nodes): (
                i64,
                i64,
                i64,
                i64,
                i64,
            ) = conn.query_row(
                "SELECT
                    COUNT(*),
                    CAST(COALESCE(SUM(CASE WHEN lifecycle_state = 'promoted' THEN 1 ELSE 0 END), 0) AS INTEGER),
                    CAST(COALESCE(SUM(CASE WHEN lifecycle_state = 'frontier' THEN 1 ELSE 0 END), 0) AS INTEGER),
                    CAST(COALESCE(SUM(CASE WHEN lifecycle_state = 'radar' THEN 1 ELSE 0 END), 0) AS INTEGER),
                    CAST(COALESCE(SUM(CASE WHEN mastery_state = 'mastered' THEN 1 ELSE 0 END), 0) AS INTEGER)
                 FROM nodes",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
            )?;
            let total_edges: i64 = conn.query_row("SELECT COUNT(*) FROM edges", [], |row| row.get(0))?;
            let total_sessions: i64 =
                conn.query_row("SELECT COUNT(*) FROM work_sessions", [], |row| row.get(0))?;
            let total_observations: i64 =
                conn.query_row("SELECT COUNT(*) FROM observations", [], |row| row.get(0))?;
            let as_usize = |value: i64| usize::try_from(value).unwrap_or(0);
            Ok(GraphStats {
                total_nodes: as_usize(total_nodes),
                promoted_nodes: as_usize(promoted_nodes),
                frontier_nodes: as_usize(frontier_nodes),
                radar_nodes: as_usize(radar_nodes),
                mastered_nodes: as_usize(mastered_nodes),
                total_edges: as_usize(total_edges),
                total_sessions: as_usize(total_sessions),
                total_observations: as_usize(total_observations),
                monthly_spend_usd,
                monthly_budget_usd,
            })
        })
    }

    /// `(w_rarity, w_vault_dist, w_attention, w_cross_window)`.
    pub fn get_calibration(&self) -> CortexResult<(f64, f64, f64, f64)> {
        self.with_conn(|conn| {
            let row = conn
                .query_row(
                    "SELECT w_rarity, w_vault_dist, w_attention, w_cross_window
                     FROM pig_calibration WHERE id = 1",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                )
                .optional()?;
            Ok(row.unwrap_or((0.26, 0.34, 0.22, 0.18)))
        })
    }

    pub fn save_calibration(&self, w_r: f64, w_d: f64, w_a: f64, w_w: f64) -> CortexResult<()> {
        let now = crate::types::now_ms();
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO pig_calibration (
                    id, w_rarity, w_vault_dist, w_attention, w_cross_window, updated_at
                 ) VALUES (1, ?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(id) DO UPDATE SET
                    w_rarity = excluded.w_rarity,
                    w_vault_dist = excluded.w_vault_dist,
                    w_attention = excluded.w_attention,
                    w_cross_window = excluded.w_cross_window,
                    updated_at = excluded.updated_at",
                params![w_r, w_d, w_a, w_w, now],
            )?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::KgbDatabase;
    use crate::types::{
        make_canonical_key, AttentionRole, CaptureTier, EnrichmentStatus, LifecycleState,
        MasteryState, NodeRecord, NodeType, ObservationRecord, ReadingItemRecord, ReadingRung,
    };

    fn concept(id: &str, name: &str, lifecycle: LifecycleState) -> NodeRecord {
        let now = 1_700_000_000_000;
        NodeRecord {
            node_id: id.into(),
            canonical_key: make_canonical_key(NodeType::Concept, name),
            display_name: name.into(),
            node_type: NodeType::Concept,
            domain_tag: None,
            sense_disambig: None,
            summary_short: None,
            vault_bridge_md: None,
            lifecycle_state: lifecycle,
            mastery_state: MasteryState::Unseen,
            pig_score: 0.0,
            zipf_rarity: 0.5,
            vault_distance: 1.0,
            mastery_stability: 7.0,
            mastery_score: 0.0,
            sighting_count: 2,
            distinct_apps_count: 1,
            total_dwell_sec: 40,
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

    fn observation(
        id: &str,
        node_id: &str,
        session_id: &str,
        app: &str,
        at: i64,
    ) -> ObservationRecord {
        ObservationRecord {
            obs_id: id.into(),
            node_id: node_id.into(),
            session_id: session_id.into(),
            app_bundle_id: format!("app.{app}"),
            app_name: app.into(),
            window_title_redacted: format!("{app} window"),
            source_locator: Some(format!("https://{app}.example/doc")),
            capture_tier: CaptureTier::AxTree,
            attention_role: AttentionRole::Focused,
            dwell_sec: 10,
            switch_count: 0,
            was_highlighted: false,
            context_sentence: None,
            observed_at: at,
        }
    }

    #[test]
    fn sessions_follow_the_inactivity_gap_and_track_observations() {
        let db = KgbDatabase::open_in_memory().unwrap();
        let first = db.get_or_create_active_session(1_000, 10_000).unwrap();
        let again = db.get_or_create_active_session(5_000, 10_000).unwrap();
        assert_eq!(first.session_id, again.session_id);
        assert!(again.ended_at.is_none());

        db.insert_node(&concept("n1", "KV Cache", LifecycleState::Radar))
            .unwrap();
        db.insert_observation(&observation("o1", "n1", &first.session_id, "Arc", 20_000))
            .unwrap();
        let extended = db.get_or_create_active_session(25_000, 10_000).unwrap();
        assert_eq!(extended.session_id, first.session_id);

        let fresh = db
            .get_or_create_active_session(20_000 + 10_001, 10_000)
            .unwrap();
        assert_ne!(fresh.session_id, first.session_id);
        let sessions = db.list_sessions(10).unwrap();
        assert_eq!(sessions.len(), 2);
        let closed = sessions
            .iter()
            .find(|session| session.session_id == first.session_id)
            .unwrap();
        assert_eq!(closed.ended_at, Some(20_000));

        db.update_session_topic(&fresh.session_id, "Speculative decoding", Some("n1"))
            .unwrap();
        db.update_session_canvas(&fresh.session_id, "Cortex/Canvases/today.canvas")
            .unwrap();
        let updated = db.list_sessions(1).unwrap();
        assert_eq!(updated[0].session_id, fresh.session_id);
        assert_eq!(
            updated[0].inferred_topic.as_deref(),
            Some("Speculative decoding")
        );
        assert_eq!(updated[0].primary_project_id.as_deref(), Some("n1"));
        assert_eq!(
            updated[0].canvas_rel_path.as_deref(),
            Some("Cortex/Canvases/today.canvas")
        );
        assert!(db.update_session_topic("missing", "x", None).is_err());
        assert!(db.list_sessions(0).unwrap().is_empty());

        let for_session = db.list_observations_for_session(&first.session_id).unwrap();
        assert_eq!(for_session.len(), 1);
        assert!(!for_session[0].was_highlighted);
        assert_eq!(db.list_observations_for_node("n1", 10).unwrap().len(), 1);
        assert!(db.list_observations_for_node("n1", 0).unwrap().is_empty());
    }

    #[test]
    fn reading_audit_calibration_stats_and_amnesia() {
        let db = KgbDatabase::open_in_memory().unwrap();
        db.insert_node(&concept("radar", "Shadow Term", LifecycleState::Radar))
            .unwrap();
        db.insert_node(&concept("kept", "Promoted Term", LifecycleState::Promoted))
            .unwrap();
        db.update_node_mastery("kept", MasteryState::Mastered, 0.95, 30.0)
            .unwrap();
        let session = db.get_or_create_active_session(1_000, 60_000).unwrap();
        db.insert_observation(&observation(
            "r1",
            "radar",
            &session.session_id,
            "Arc",
            2_000,
        ))
        .unwrap();
        db.insert_observation(&observation(
            "r2",
            "radar",
            &session.session_id,
            "Arc",
            8_000,
        ))
        .unwrap();
        db.insert_observation(&observation(
            "k1",
            "kept",
            &session.session_id,
            "Cursor",
            3_000,
        ))
        .unwrap();
        db.upsert_edge(
            "kept",
            "radar",
            crate::types::RelationType::ContrastsWith,
            1.0,
            0.5,
            crate::types::EdgeProvenance::Telemetry,
            None,
        )
        .unwrap();

        db.upsert_reading_item(&ReadingItemRecord {
            item_id: "item-1".into(),
            node_id: "kept".into(),
            rung: ReadingRung::CanonicalSource,
            title: "Original".into(),
            venue: "arXiv".into(),
            url: "https://arxiv.org/abs/1".into(),
            why_relevant: "source".into(),
            verification_status: "unverified".into(),
            http_status: None,
            verified_at: None,
            user_read_state: "unread".into(),
            created_at: 1_000,
        })
        .unwrap();
        db.upsert_reading_item(&ReadingItemRecord {
            item_id: "item-2".into(),
            node_id: "kept".into(),
            rung: ReadingRung::HandsOnCode,
            title: "Verified".into(),
            venue: "arXiv".into(),
            url: "https://arxiv.org/abs/1".into(),
            why_relevant: "checked".into(),
            verification_status: "verified_live".into(),
            http_status: Some(200),
            verified_at: Some(4_000),
            user_read_state: "opened".into(),
            created_at: 9_000,
        })
        .unwrap();
        let items = db.list_reading_items("kept").unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].item_id, "item-1");
        assert_eq!(items[0].title, "Verified");
        assert_eq!(items[0].user_read_state, "opened");
        assert!(db
            .upsert_reading_item(&ReadingItemRecord {
                item_id: "bad".into(),
                node_id: "kept".into(),
                rung: ReadingRung::Intuition5m,
                title: "x".into(),
                venue: "x".into(),
                url: "https://example.com/x".into(),
                why_relevant: "x".into(),
                verification_status: "maybe".into(),
                http_status: None,
                verified_at: None,
                user_read_state: "unread".into(),
                created_at: 1,
            })
            .is_err());

        db.insert_mastery_event("kept", "mark_mastered", 12.0, Some("{\"r\":1}"))
            .unwrap();
        assert!(db
            .insert_mastery_event("kept", "not-real", 0.0, None)
            .is_err());

        let now = crate::types::now_ms();
        db.insert_audit_entry(&AuditEntryRecord {
            audit_id: "a-old".into(),
            provider: "openai".into(),
            model_name: Some("old".into()),
            node_id: Some("kept".into()),
            payload_json: "{}".into(),
            input_tokens: 10,
            output_tokens: 2,
            estimated_cost_usd: 100.0,
            sent_at: 0,
        })
        .unwrap();
        db.insert_audit_entry(&AuditEntryRecord {
            audit_id: "a-now".into(),
            provider: "anthropic".into(),
            model_name: None,
            node_id: None,
            payload_json: "{\"concept\":\"KV Cache\"}".into(),
            input_tokens: 20,
            output_tokens: 8,
            estimated_cost_usd: 1.25,
            sent_at: now,
        })
        .unwrap();
        assert!((db.monthly_spend_usd().unwrap() - 1.25).abs() < 1e-9);
        let page = db.list_audit_entries(1, 0).unwrap();
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].audit_id, "a-now");
        assert_eq!(db.list_audit_entries(1, 1).unwrap()[0].audit_id, "a-old");

        let (w_r, w_d, w_a, w_w) = db.get_calibration().unwrap();
        assert!((w_r - 0.26).abs() < 1e-9);
        assert!((w_d - 0.34).abs() < 1e-9);
        assert!((w_a - 0.22).abs() < 1e-9);
        assert!((w_w - 0.18).abs() < 1e-9);
        db.save_calibration(0.3, 0.3, 0.2, 0.2).unwrap();
        assert_eq!(db.get_calibration().unwrap(), (0.3, 0.3, 0.2, 0.2));

        let stats = db.get_graph_stats(5.0).unwrap();
        assert_eq!(stats.total_nodes, 2);
        assert_eq!(stats.promoted_nodes, 1);
        assert_eq!(stats.radar_nodes, 1);
        assert_eq!(stats.mastered_nodes, 1);
        assert_eq!(stats.total_edges, 1);
        assert_eq!(stats.total_sessions, 1);
        assert_eq!(stats.total_observations, 3);
        assert!((stats.monthly_spend_usd - 1.25).abs() < 1e-9);
        assert_eq!(stats.monthly_budget_usd, 5.0);

        let partial = db.forget_since(5_000).unwrap();
        assert_eq!(partial.observations_deleted, 1);
        assert_eq!(partial.orphan_radar_deleted, 0);
        assert!(db.get_node("radar").unwrap().is_some());
        assert_eq!(db.list_observations_for_node("radar", 10).unwrap().len(), 1);

        let app_purge = db.forget_domain_or_app("Arc").unwrap();
        assert_eq!(app_purge.observations_deleted, 1);
        assert_eq!(app_purge.orphan_radar_deleted, 1);
        assert!(db.get_node("radar").unwrap().is_none());
        assert!(db.get_node("kept").unwrap().is_some());

        db.insert_node(&concept("radar2", "Another Shadow", LifecycleState::Radar))
            .unwrap();
        db.insert_observation(&observation(
            "r3",
            "radar2",
            &session.session_id,
            "Cursor",
            9_000,
        ))
        .unwrap();
        let wiped = db.forget_since(0).unwrap();
        assert!(wiped.observations_deleted >= 2);
        assert_eq!(wiped.orphan_radar_deleted, 1);
        assert!(db.get_node("radar2").unwrap().is_none());
        assert!(db.get_node("kept").unwrap().is_some());
        assert!(db.forget_domain_or_app("   ").is_err());
    }
}
