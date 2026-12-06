//! Typed, weighted edges and bounded neighborhood traversal.

use crate::db::nodes::{new_entity_id, parse_db_enum};
use crate::db::KgbDatabase;
use crate::error::{CortexError, CortexResult};
use crate::types::{EdgeProvenance, EdgeRecord, GraphNeighborhood, RelationType};
use rusqlite::{params, Connection, Row};
use std::collections::HashMap;

const EDGE_COLUMNS: &str = "\
    edge_id, source_node_id, target_node_id, relation_type, weight, confidence, \
    provenance, rationale, co_occurrence_count, first_seen_at, last_seen_at";

fn map_edge(row: &Row<'_>) -> Result<EdgeRecord, rusqlite::Error> {
    let relation: String = row.get(3)?;
    let provenance: String = row.get(6)?;
    Ok(EdgeRecord {
        edge_id: row.get(0)?,
        source_node_id: row.get(1)?,
        target_node_id: row.get(2)?,
        relation_type: parse_db_enum(3, relation)?,
        weight: row.get(4)?,
        confidence: row.get(5)?,
        provenance: parse_db_enum(6, provenance)?,
        rationale: row.get(7)?,
        co_occurrence_count: row.get(8)?,
        first_seen_at: row.get(9)?,
        last_seen_at: row.get(10)?,
    })
}

fn load_edges(
    conn: &Connection,
    sql: &str,
    params: impl rusqlite::Params,
) -> CortexResult<Vec<EdgeRecord>> {
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(params, map_edge)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

impl KgbDatabase {
    /// Insert a typed edge, or reinforce the existing `(source, target, relation)` row.
    ///
    /// On conflict `weight` increases by `weight_delta`, `co_occurrence_count` increments
    /// by one, `last_seen_at` moves forward, and a null `rationale` keeps the stored text.
    pub fn upsert_edge(
        &self,
        source_id: &str,
        target_id: &str,
        rel: RelationType,
        weight_delta: f64,
        confidence: f64,
        provenance: EdgeProvenance,
        rationale: Option<&str>,
    ) -> CortexResult<EdgeRecord> {
        let rationale = rationale.filter(|text| !text.is_empty());
        let now = crate::types::now_ms();
        let edge_id = new_entity_id();
        self.with_conn(|conn| {
            let tx = conn.unchecked_transaction()?;
            tx.execute(
                "INSERT INTO edges (
                    edge_id, source_node_id, target_node_id, relation_type, weight, confidence,
                    provenance, rationale, co_occurrence_count, first_seen_at, last_seen_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1, ?9, ?9)
                 ON CONFLICT(source_node_id, target_node_id, relation_type) DO UPDATE SET
                    weight = edges.weight + excluded.weight,
                    co_occurrence_count = edges.co_occurrence_count + 1,
                    last_seen_at = excluded.last_seen_at,
                    rationale = COALESCE(excluded.rationale, edges.rationale)",
                params![
                    edge_id,
                    source_id,
                    target_id,
                    rel.as_str(),
                    weight_delta,
                    confidence,
                    provenance.as_str(),
                    rationale,
                    now
                ],
            )?;
            let edge = tx.query_row(
                &format!(
                    "SELECT {EDGE_COLUMNS} FROM edges
                     WHERE source_node_id = ?1 AND target_node_id = ?2 AND relation_type = ?3"
                ),
                params![source_id, target_id, rel.as_str()],
                map_edge,
            )?;
            tx.commit()?;
            Ok(edge)
        })
    }

    pub fn list_edges_for_node(&self, node_id: &str) -> CortexResult<Vec<EdgeRecord>> {
        let sql = format!(
            "SELECT {EDGE_COLUMNS} FROM edges
             WHERE source_node_id = ?1 OR target_node_id = ?1
             ORDER BY weight DESC, last_seen_at DESC, edge_id ASC"
        );
        self.with_conn(|conn| load_edges(conn, &sql, params![node_id]))
    }

    pub fn list_all_edges(&self) -> CortexResult<Vec<EdgeRecord>> {
        let sql =
            format!("SELECT {EDGE_COLUMNS} FROM edges ORDER BY last_seen_at DESC, edge_id ASC");
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map([], map_edge)?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
    }

    /// BFS out to `depth` hops in either direction.
    ///
    /// `depth == 0` returns the center plus its aliases, reading items, and recent
    /// observations, with an empty neighbor and edge set. Missing centers return
    /// [`CortexError::NodeNotFound`].
    pub fn get_neighborhood(&self, node_id: &str, depth: u8) -> CortexResult<GraphNeighborhood> {
        let center = self
            .get_node(node_id)?
            .ok_or_else(|| CortexError::NodeNotFound(node_id.to_string()))?;

        let mut seen = std::collections::HashSet::new();
        seen.insert(center.node_id.clone());
        let mut frontier = vec![center.node_id.clone()];
        let mut neighbor_ids = Vec::new();
        let mut edge_map: HashMap<String, EdgeRecord> = HashMap::new();

        for _ in 0..depth {
            let mut next = Vec::new();
            for id in &frontier {
                for edge in self.list_edges_for_node(id)? {
                    let other = if &edge.source_node_id == id {
                        edge.target_node_id.clone()
                    } else {
                        edge.source_node_id.clone()
                    };
                    edge_map.entry(edge.edge_id.clone()).or_insert(edge);
                    if seen.insert(other.clone()) {
                        neighbor_ids.push(other.clone());
                        next.push(other);
                    }
                }
            }
            frontier = next;
        }

        let mut neighbors = Vec::with_capacity(neighbor_ids.len());
        for id in &neighbor_ids {
            if let Some(node) = self.get_node(id)? {
                neighbors.push(node);
            }
        }

        let mut edges: Vec<EdgeRecord> = edge_map.into_values().collect();
        edges.sort_by(|left, right| {
            right
                .weight
                .partial_cmp(&left.weight)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| left.edge_id.cmp(&right.edge_id))
        });

        let mut reading_items = self.list_reading_items(&center.node_id)?;
        let mut aliases = self.list_aliases(&center.node_id)?;
        let mut recent_observations = self.list_observations_for_node(&center.node_id, 25)?;
        for id in &neighbor_ids {
            reading_items.extend(self.list_reading_items(id)?);
            aliases.extend(self.list_aliases(id)?);
            if recent_observations.len() < 25 {
                let room = 25 - recent_observations.len();
                recent_observations.extend(self.list_observations_for_node(id, room)?);
            }
        }
        recent_observations.sort_by(|left, right| {
            right
                .observed_at
                .cmp(&left.observed_at)
                .then_with(|| right.obs_id.cmp(&left.obs_id))
        });
        recent_observations.truncate(25);

        Ok(GraphNeighborhood {
            center,
            neighbors,
            edges,
            reading_items,
            recent_observations,
            aliases,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::KgbDatabase;
    use crate::types::{
        make_canonical_key, AttentionRole, CaptureTier, EdgeProvenance, EnrichmentStatus,
        LifecycleState, MasteryState, NodeRecord, NodeType, ObservationRecord, ReadingItemRecord,
        ReadingRung, RelationType,
    };

    fn concept(id: &str, name: &str) -> NodeRecord {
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
            lifecycle_state: LifecycleState::Radar,
            mastery_state: MasteryState::Unseen,
            pig_score: 0.5,
            zipf_rarity: 0.5,
            vault_distance: 1.0,
            mastery_stability: 7.0,
            mastery_score: 0.0,
            sighting_count: 0,
            distinct_apps_count: 0,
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
    fn edge_upsert_reinforces_weight_and_neighborhood_walks_both_directions() {
        let db = KgbDatabase::open_in_memory().unwrap();
        for (id, name) in [
            ("a", "Attention"),
            ("b", "KV Cache"),
            ("c", "PagedAttention"),
        ] {
            db.insert_node(&concept(id, name)).unwrap();
        }
        assert!(db
            .upsert_edge(
                "missing",
                "a",
                RelationType::Extends,
                1.0,
                0.5,
                EdgeProvenance::Telemetry,
                None,
            )
            .is_err());

        let first = db
            .upsert_edge(
                "a",
                "b",
                RelationType::PrerequisiteOf,
                1.0,
                0.6,
                EdgeProvenance::MlxLocal,
                Some("foundational"),
            )
            .unwrap();
        let second = db
            .upsert_edge(
                "a",
                "b",
                RelationType::PrerequisiteOf,
                2.5,
                0.9,
                EdgeProvenance::FrontierAi,
                None,
            )
            .unwrap();
        assert_eq!(first.edge_id, second.edge_id);
        assert!((second.weight - 3.5).abs() < 1e-9);
        assert_eq!(second.co_occurrence_count, 2);
        assert_eq!(second.confidence, 0.6);
        assert_eq!(second.provenance, EdgeProvenance::MlxLocal);
        assert_eq!(second.rationale.as_deref(), Some("foundational"));
        assert!(second.last_seen_at >= first.last_seen_at);

        let refined = db
            .upsert_edge(
                "a",
                "b",
                RelationType::PrerequisiteOf,
                0.5,
                0.4,
                EdgeProvenance::Telemetry,
                Some("refined rationale"),
            )
            .unwrap();
        assert_eq!(refined.rationale.as_deref(), Some("refined rationale"));
        assert_eq!(refined.co_occurrence_count, 3);

        db.upsert_edge(
            "b",
            "c",
            RelationType::Extends,
            1.0,
            0.8,
            EdgeProvenance::ObsidianHuman,
            Some("block table"),
        )
        .unwrap();

        assert_eq!(db.list_edges_for_node("b").unwrap().len(), 2);
        assert_eq!(db.list_all_edges().unwrap().len(), 2);

        db.add_alias("a", "Attn", "human", 0.9).unwrap();
        let session = db.get_or_create_active_session(5_000, 60_000).unwrap();
        db.insert_observation(&ObservationRecord {
            obs_id: "obs-1".into(),
            node_id: "a".into(),
            session_id: session.session_id.clone(),
            app_bundle_id: "com.arc".into(),
            app_name: "Arc".into(),
            window_title_redacted: "paper".into(),
            source_locator: Some("https://arxiv.org/abs/1".into()),
            capture_tier: CaptureTier::AxTree,
            attention_role: AttentionRole::Focused,
            dwell_sec: 12,
            switch_count: 1,
            was_highlighted: true,
            context_sentence: Some("attention is all you need".into()),
            observed_at: 5_000,
        })
        .unwrap();
        db.upsert_reading_item(&ReadingItemRecord {
            item_id: "read-1".into(),
            node_id: "a".into(),
            rung: ReadingRung::Intuition5m,
            title: "Illustrated Attention".into(),
            venue: "Blog".into(),
            url: "https://example.com/attn".into(),
            why_relevant: "intuition".into(),
            verification_status: "verified_live".into(),
            http_status: Some(200),
            verified_at: Some(5_000),
            user_read_state: "unread".into(),
            created_at: 5_000,
        })
        .unwrap();

        let zero = db.get_neighborhood("a", 0).unwrap();
        assert!(zero.neighbors.is_empty());
        assert!(zero.edges.is_empty());
        assert_eq!(zero.aliases.len(), 1);
        assert_eq!(zero.reading_items.len(), 1);
        assert_eq!(zero.recent_observations.len(), 1);

        let one = db.get_neighborhood("a", 1).unwrap();
        assert_eq!(one.neighbors.len(), 1);
        assert_eq!(one.neighbors[0].node_id, "b");
        assert_eq!(one.edges.len(), 1);

        let two = db.get_neighborhood("a", 2).unwrap();
        let ids: Vec<_> = two
            .neighbors
            .iter()
            .map(|node| node.node_id.as_str())
            .collect();
        assert!(ids.contains(&"b") && ids.contains(&"c"));
        assert_eq!(two.edges.len(), 2);
        assert!(db.get_neighborhood("missing", 1).is_err());
    }
}
