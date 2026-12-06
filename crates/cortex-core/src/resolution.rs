//! Four-step entity resolution and a reversible merge ledger.
//!
//! 1. Normalized exact alias hit.
//! 2. Canonical-key equality or FTS candidates scored with Jaro-Winkler >= 0.92.
//! 3. Dense cosine >= 0.88 against a domain-compatible node, recorded in `merge_ledger`.
//! 4. Create a new node, primary alias, embedding, and FTS row.

use crate::db::nodes::new_entity_id;
use crate::db::KgbDatabase;
use crate::error::{CortexError, CortexResult};
use crate::types::{
    make_canonical_key, normalize_term, now_ms, EnrichmentStatus, LifecycleState, MasteryState,
    NodeRecord, NodeType,
};
use crate::vector::{embed, top_k_similar, MODEL_ID};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub const FUZZY_MATCH_THRESHOLD: f64 = 0.92;
pub const VECTOR_MATCH_THRESHOLD: f64 = 0.88;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResolutionStep {
    ExactAlias,
    FuzzyLexical,
    VectorMerge,
    Created,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolutionOutcome {
    pub node: NodeRecord,
    pub created: bool,
    pub merged: bool,
    pub step: ResolutionStep,
    /// 1.0 for an exact alias or canonical-key hit, the Jaro-Winkler or cosine
    /// score for a fuzzy/vector hit, and 0.0 when a brand-new node is created.
    pub similarity: f64,
}

struct LexCandidate {
    node_id: String,
    node_type: String,
    domain_tag: Option<String>,
    display_name: String,
    canonical_key: String,
    surfaces: Vec<String>,
}

impl KgbDatabase {
    pub fn resolve_or_create_node(
        &self,
        display_name: &str,
        node_type: NodeType,
        domain_tag: Option<&str>,
        sense_disambig: Option<&str>,
        aliases: &[&str],
    ) -> CortexResult<ResolutionOutcome> {
        let display_name = display_name.trim();
        if normalize_term(display_name).is_empty() {
            return Err(CortexError::InvalidInput(
                "Concept name normalizes to an empty string".into(),
            ));
        }
        let sense = sense_disambig
            .map(str::trim)
            .filter(|text| !text.is_empty());

        if let Some(node) = self.find_node_by_alias_norm(display_name)? {
            self.attach_aliases(&node.node_id, aliases, 0.95)?;
            return Ok(ResolutionOutcome {
                node,
                created: false,
                merged: false,
                step: ResolutionStep::ExactAlias,
                similarity: 1.0,
            });
        }

        let canonical_key = make_canonical_key(node_type, display_name);
        if let Some(node) = self.get_node_by_canonical_key(&canonical_key)? {
            self.attach_aliases(&node.node_id, &[display_name], 1.0)?;
            self.attach_aliases(&node.node_id, aliases, 1.0)?;
            return Ok(ResolutionOutcome {
                node,
                created: false,
                merged: false,
                step: ResolutionStep::FuzzyLexical,
                similarity: 1.0,
            });
        }

        if let Some((node_id, score)) =
            self.best_fuzzy_candidate(display_name, node_type, domain_tag)?
        {
            let alias = self.add_alias(&node_id, display_name, "lexical", score.clamp(0.0, 1.0))?;
            self.attach_aliases(&node_id, aliases, 0.9)?;
            let node = self
                .get_node(&alias.node_id)?
                .ok_or_else(|| CortexError::NodeNotFound(node_id))?;
            return Ok(ResolutionOutcome {
                node,
                created: false,
                merged: false,
                step: ResolutionStep::FuzzyLexical,
                similarity: score,
            });
        }

        let query = embed(&concept_embed_text(display_name, sense));
        let stored = self.load_all_embeddings()?;
        for (node_id, score) in top_k_similar(&query, &stored, 5) {
            if score < VECTOR_MATCH_THRESHOLD {
                continue;
            }
            let Some(node) = self.get_node(&node_id)? else {
                continue;
            };
            if node.node_type != node_type {
                continue;
            }
            if !domains_compatible(domain_tag, node.domain_tag.as_deref()) {
                continue;
            }
            let alias = self.add_alias(
                &node.node_id,
                display_name,
                "lexical",
                score.clamp(0.0, 1.0),
            )?;
            self.record_merge(&alias.alias_id, &node.node_id, display_name, score)?;
            self.attach_aliases(&node.node_id, aliases, 0.9)?;
            let node = self
                .get_node(&node.node_id)?
                .ok_or_else(|| CortexError::NodeNotFound(node_id))?;
            return Ok(ResolutionOutcome {
                node,
                created: false,
                merged: true,
                step: ResolutionStep::VectorMerge,
                similarity: score,
            });
        }

        self.create_resolved_node(
            display_name,
            node_type,
            domain_tag,
            sense,
            aliases,
            &canonical_key,
        )
    }

    pub fn record_merge(
        &self,
        source_alias_id: &str,
        target_node_id: &str,
        merged_term: &str,
        similarity_score: f64,
    ) -> CortexResult<String> {
        let merge_id = new_entity_id();
        let now = now_ms();
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO merge_ledger (
                    merge_id, source_alias_id, target_node_id, merged_term, similarity_score, merged_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    merge_id,
                    source_alias_id,
                    target_node_id,
                    merged_term,
                    similarity_score,
                    now
                ],
            )?;
            Ok(())
        })?;
        Ok(merge_id)
    }

    /// Undo one ledger entry: the alias becomes its own node and the ledger row is removed.
    pub fn split_merged_alias(&self, alias_id: &str) -> CortexResult<NodeRecord> {
        let (alias_display, parent_id) = self.with_conn(|conn| {
            let alias: Option<(String, String)> = conn
                .query_row(
                    "SELECT alias_display, node_id FROM node_aliases WHERE alias_id = ?1",
                    params![alias_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional_node()?;
            let Some((alias_display, parent_id)) = alias else {
                return Err(CortexError::InvalidInput(format!(
                    "Unknown alias_id: {alias_id}"
                )));
            };
            let ledgered: i64 = conn.query_row(
                "SELECT COUNT(*) FROM merge_ledger WHERE source_alias_id = ?1",
                params![alias_id],
                |row| row.get(0),
            )?;
            if ledgered == 0 {
                return Err(CortexError::InvalidInput(format!(
                    "Alias was not produced by a reversible merge: {alias_id}"
                )));
            }
            Ok((alias_display, parent_id))
        })?;

        let parent = self
            .get_node(&parent_id)?
            .ok_or_else(|| CortexError::NodeNotFound(parent_id.clone()))?;
        let new_id = new_entity_id();
        let mut canonical_key = make_canonical_key(parent.node_type, &alias_display);
        if self.get_node_by_canonical_key(&canonical_key)?.is_some() {
            let suffix = &new_id[new_id.len().saturating_sub(6)..];
            canonical_key = format!("{canonical_key}--{suffix}");
        }
        let now = now_ms();
        let record = NodeRecord {
            node_id: new_id.clone(),
            canonical_key,
            display_name: alias_display.clone(),
            node_type: parent.node_type,
            domain_tag: parent.domain_tag.clone(),
            sense_disambig: parent.sense_disambig.clone(),
            summary_short: None,
            vault_bridge_md: None,
            lifecycle_state: LifecycleState::Radar,
            mastery_state: MasteryState::Unseen,
            pig_score: 0.0,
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
        };
        self.insert_node(&record)?;
        self.with_conn(|conn| {
            let tx = conn.unchecked_transaction()?;
            tx.execute(
                "UPDATE node_aliases SET node_id = ?1 WHERE alias_id = ?2",
                params![new_id, alias_id],
            )?;
            tx.execute(
                "DELETE FROM merge_ledger WHERE source_alias_id = ?1",
                params![alias_id],
            )?;
            tx.commit()?;
            Ok(())
        })?;
        self.rebuild_fts_for_node(&parent.node_id)?;
        self.rebuild_fts_for_node(&new_id)?;
        let embed_text = concept_embed_text(&alias_display, parent.sense_disambig.as_deref());
        self.save_embedding(&new_id, MODEL_ID, &embed(&embed_text))?;
        self.get_node(&new_id)?
            .ok_or_else(|| CortexError::NodeNotFound(new_id))
    }

    fn attach_aliases(&self, node_id: &str, aliases: &[&str], confidence: f64) -> CortexResult<()> {
        let mut seen = HashSet::new();
        for alias in aliases {
            let norm = normalize_term(alias);
            if norm.is_empty() || !seen.insert(norm) {
                continue;
            }
            self.add_alias(node_id, alias.trim(), "lexical", confidence)?;
        }
        Ok(())
    }

    fn best_fuzzy_candidate(
        &self,
        display_name: &str,
        node_type: NodeType,
        domain_tag: Option<&str>,
    ) -> CortexResult<Option<(String, f64)>> {
        let fts_hits = self.search_fts(display_name, 25)?;
        let fts_ids: HashSet<String> = fts_hits.into_iter().map(|node| node.node_id).collect();
        let candidates = self.load_lexical_candidates()?;
        let mut best: Option<(String, f64, bool)> = None;
        for candidate in &candidates {
            if candidate.node_type != node_type.as_str() {
                continue;
            }
            if !domains_compatible(domain_tag, candidate.domain_tag.as_deref()) {
                continue;
            }
            let mut score = lexical_similarity(display_name, &candidate.display_name);
            if let Some((_, slug)) = candidate.canonical_key.split_once("::") {
                score = score.max(lexical_similarity(display_name, slug));
            }
            for surface in &candidate.surfaces {
                score = score.max(lexical_similarity(display_name, surface));
            }
            if score < FUZZY_MATCH_THRESHOLD {
                continue;
            }
            let in_fts = fts_ids.contains(&candidate.node_id);
            let replace = match &best {
                None => true,
                Some((best_id, best_score, best_fts)) => {
                    if score > *best_score + 1e-9 {
                        true
                    } else if (score - *best_score).abs() <= 1e-9 {
                        if in_fts != *best_fts {
                            in_fts
                        } else {
                            candidate.node_id < *best_id
                        }
                    } else {
                        false
                    }
                }
            };
            if replace {
                best = Some((candidate.node_id.clone(), score, in_fts));
            }
        }
        Ok(best.map(|(id, score, _)| (id, score)))
    }

    fn load_lexical_candidates(&self) -> CortexResult<Vec<LexCandidate>> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT node_id, node_type, domain_tag, display_name, canonical_key FROM nodes",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok(LexCandidate {
                    node_id: row.get(0)?,
                    node_type: row.get(1)?,
                    domain_tag: row.get(2)?,
                    display_name: row.get(3)?,
                    canonical_key: row.get(4)?,
                    surfaces: Vec::new(),
                })
            })?;
            let mut by_id: HashMap<String, LexCandidate> = HashMap::new();
            for row in rows {
                let candidate = row?;
                by_id.insert(candidate.node_id.clone(), candidate);
            }
            let mut alias_stmt =
                conn.prepare("SELECT node_id, alias_norm, alias_display FROM node_aliases")?;
            let alias_rows = alias_stmt.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?;
            for row in alias_rows {
                let (node_id, alias_norm, alias_display) = row?;
                if let Some(candidate) = by_id.get_mut(&node_id) {
                    candidate.surfaces.push(alias_norm);
                    candidate.surfaces.push(alias_display);
                }
            }
            Ok(by_id.into_values().collect())
        })
    }

    fn create_resolved_node(
        &self,
        display_name: &str,
        node_type: NodeType,
        domain_tag: Option<&str>,
        sense: Option<&str>,
        aliases: &[&str],
        canonical_key: &str,
    ) -> CortexResult<ResolutionOutcome> {
        let now = now_ms();
        let node_id = new_entity_id();
        let record = NodeRecord {
            node_id: node_id.clone(),
            canonical_key: canonical_key.to_string(),
            display_name: display_name.to_string(),
            node_type,
            domain_tag: domain_tag.map(str::to_string),
            sense_disambig: sense.map(str::to_string),
            summary_short: None,
            vault_bridge_md: None,
            lifecycle_state: LifecycleState::Radar,
            mastery_state: MasteryState::Unseen,
            pig_score: 0.0,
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
        };
        if let Err(error) = self.insert_node(&record) {
            if let Some(existing) = self.get_node_by_canonical_key(canonical_key)? {
                self.attach_aliases(&existing.node_id, &[display_name], 1.0)?;
                self.attach_aliases(&existing.node_id, aliases, 1.0)?;
                return Ok(ResolutionOutcome {
                    node: existing,
                    created: false,
                    merged: false,
                    step: ResolutionStep::FuzzyLexical,
                    similarity: 1.0,
                });
            }
            return Err(error);
        }
        self.add_alias(&node_id, display_name, "lexical", 1.0)?;
        self.attach_aliases(&node_id, aliases, 0.95)?;
        self.save_embedding(
            &node_id,
            MODEL_ID,
            &embed(&concept_embed_text(display_name, sense)),
        )?;
        let node = self
            .get_node(&node_id)?
            .ok_or_else(|| CortexError::NodeNotFound(node_id))?;
        Ok(ResolutionOutcome {
            node,
            created: true,
            merged: false,
            step: ResolutionStep::Created,
            similarity: 0.0,
        })
    }
}

fn concept_embed_text(name: &str, sense: Option<&str>) -> String {
    match sense.map(str::trim).filter(|text| !text.is_empty()) {
        Some(sense) => format!("{name}: {sense}"),
        None => name.to_string(),
    }
}

fn domains_compatible(incoming: Option<&str>, existing: Option<&str>) -> bool {
    let clean = |value: &str| {
        let norm = normalize_term(value);
        if norm.is_empty() {
            None
        } else {
            Some(norm)
        }
    };
    match (incoming.and_then(clean), existing.and_then(clean)) {
        (None, _) | (_, None) => true,
        (Some(left), Some(right)) => {
            if left == right || left.contains(&right) || right.contains(&left) {
                return true;
            }
            let left_tokens: HashSet<&str> = left.split_whitespace().collect();
            let right_tokens: HashSet<&str> = right.split_whitespace().collect();
            left_tokens.intersection(&right_tokens).next().is_some()
        }
    }
}

fn lexical_similarity(left: &str, right: &str) -> f64 {
    let left_norm = normalize_term(left);
    let right_norm = normalize_term(right);
    if left_norm.is_empty() || right_norm.is_empty() {
        return 0.0;
    }
    if left_norm == right_norm {
        return 1.0;
    }
    let spaced = jaro_winkler(&left_norm, &right_norm);
    let compact = jaro_winkler(&left_norm.replace(' ', ""), &right_norm.replace(' ', ""));
    spaced.max(compact)
}

fn jaro(left: &str, right: &str) -> f64 {
    if left == right {
        return 1.0;
    }
    let left: Vec<char> = left.chars().collect();
    let right: Vec<char> = right.chars().collect();
    let left_len = left.len();
    let right_len = right.len();
    if left_len == 0 || right_len == 0 {
        return 0.0;
    }
    let match_distance = (left_len.max(right_len) / 2).saturating_sub(1);
    let mut left_matches = vec![false; left_len];
    let mut right_matches = vec![false; right_len];
    let mut matches = 0usize;
    for i in 0..left_len {
        let start = i.saturating_sub(match_distance);
        let end = (i + match_distance + 1).min(right_len);
        for j in start..end {
            if right_matches[j] || left[i] != right[j] {
                continue;
            }
            left_matches[i] = true;
            right_matches[j] = true;
            matches += 1;
            break;
        }
    }
    if matches == 0 {
        return 0.0;
    }
    let mut k = 0usize;
    let mut transpositions = 0.0f64;
    for i in 0..left_len {
        if !left_matches[i] {
            continue;
        }
        while !right_matches[k] {
            k += 1;
        }
        if left[i] != right[k] {
            transpositions += 1.0;
        }
        k += 1;
    }
    let matched = matches as f64;
    (matched / left_len as f64
        + matched / right_len as f64
        + (matched - transpositions / 2.0) / matched)
        / 3.0
}

fn jaro_winkler(left: &str, right: &str) -> f64 {
    let jaro_score = jaro(left, right);
    let left_chars: Vec<char> = left.chars().collect();
    let right_chars: Vec<char> = right.chars().collect();
    let mut prefix = 0usize;
    for index in 0..left_chars.len().min(right_chars.len()).min(4) {
        if left_chars[index] == right_chars[index] {
            prefix += 1;
        } else {
            break;
        }
    }
    jaro_score + (prefix as f64) * 0.1 * (1.0 - jaro_score)
}

/// Local helper so resolution can turn "no row" into `None` without pulling the
/// rusqlite trait into every call site above. Implemented as a method on Result.
trait OptionalNode<T> {
    fn optional_node(self) -> Result<Option<T>, rusqlite::Error>;
}

impl<T> OptionalNode<T> for Result<T, rusqlite::Error> {
    fn optional_node(self) -> Result<Option<T>, rusqlite::Error> {
        match self {
            Ok(value) => Ok(Some(value)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::KgbDatabase;
    use crate::types::{LifecycleState, NodeType};

    fn ledger_count(db: &KgbDatabase) -> i64 {
        db.with_conn(|conn| {
            let count: i64 =
                conn.query_row("SELECT COUNT(*) FROM merge_ledger", [], |row| row.get(0))?;
            Ok(count)
        })
        .unwrap()
    }

    #[test]
    fn jaro_winkler_matches_published_examples() {
        assert!((jaro_winkler("MARTHA", "MARHTA") - 0.9611).abs() < 1e-3);
        assert!((jaro_winkler("DIXON", "DICKSONX") - 0.8133).abs() < 1e-3);
        assert!((jaro_winkler("JELLYFISH", "SMELLYFISH") - 0.8963).abs() < 1e-3);
        assert!((lexical_similarity("colour space", "color space") - 0.9833).abs() < 1e-3);
    }

    #[test]
    fn waterfall_exact_fuzzy_vector_create_and_split() {
        let db = KgbDatabase::open_in_memory().unwrap();

        let created = db
            .resolve_or_create_node(
                "KV Cache",
                NodeType::Concept,
                Some("llm-inference"),
                None,
                &["KVC"],
            )
            .unwrap();
        assert!(created.created);
        assert_eq!(created.step, ResolutionStep::Created);
        assert_eq!(created.node.display_name, "KV Cache");
        assert_eq!(created.node.lifecycle_state, LifecycleState::Radar);
        assert!(db
            .load_all_embeddings()
            .unwrap()
            .iter()
            .any(|(id, _)| id == &created.node.node_id));

        let exact = db
            .resolve_or_create_node("kv-cache", NodeType::Concept, None, None, &[])
            .unwrap();
        assert!(!exact.created);
        assert_eq!(exact.step, ResolutionStep::ExactAlias);
        assert_eq!(exact.node.node_id, created.node.node_id);

        let fuzzy = db
            .resolve_or_create_node("Colour Space", NodeType::Concept, None, None, &[])
            .unwrap();
        assert!(fuzzy.created);
        let spelling = db
            .resolve_or_create_node("Color Space", NodeType::Concept, None, None, &[])
            .unwrap();
        assert!(!spelling.created);
        assert_eq!(spelling.step, ResolutionStep::FuzzyLexical);
        assert_eq!(spelling.node.node_id, fuzzy.node.node_id);
        assert!(spelling.similarity >= FUZZY_MATCH_THRESHOLD);
        assert_eq!(ledger_count(&db), 0);

        let vector = db
            .resolve_or_create_node(
                "Key-Value Cache",
                NodeType::Concept,
                Some("llm-inference"),
                None,
                &[],
            )
            .unwrap();
        assert!(!vector.created);
        assert!(vector.merged);
        assert_eq!(vector.step, ResolutionStep::VectorMerge);
        assert_eq!(vector.node.node_id, created.node.node_id);
        assert!(vector.similarity >= VECTOR_MATCH_THRESHOLD);
        assert_eq!(ledger_count(&db), 1);

        let paged = db
            .resolve_or_create_node(
                "PagedAttention KV Blocks",
                NodeType::Concept,
                Some("llm-inference"),
                None,
                &[],
            )
            .unwrap();
        assert_eq!(paged.step, ResolutionStep::VectorMerge);
        assert_eq!(paged.node.node_id, created.node.node_id);

        let alias = db
            .list_aliases(&created.node.node_id)
            .unwrap()
            .into_iter()
            .find(|alias| alias.alias_display == "PagedAttention KV Blocks")
            .unwrap();
        let split = db.split_merged_alias(&alias.alias_id).unwrap();
        assert_ne!(split.node_id, created.node.node_id);
        assert_eq!(split.display_name, "PagedAttention KV Blocks");
        assert_eq!(
            db.find_node_by_alias_norm("PagedAttention KV Blocks")
                .unwrap()
                .unwrap()
                .node_id,
            split.node_id
        );
        assert_eq!(
            db.find_node_by_alias_norm("kv cache")
                .unwrap()
                .unwrap()
                .node_id,
            created.node.node_id
        );
        assert!(db.split_merged_alias(&alias.alias_id).is_err());

        let fresh = db
            .resolve_or_create_node(
                "Photosynthesis Calvin Cycle",
                NodeType::Concept,
                None,
                None,
                &[],
            )
            .unwrap();
        assert!(fresh.created);
        assert_eq!(fresh.step, ResolutionStep::Created);
        assert_ne!(fresh.node.node_id, created.node.node_id);
        assert!(db
            .search_fts("photosynthesis", 5)
            .unwrap()
            .iter()
            .any(|node| node.node_id == fresh.node.node_id));

        assert!(db
            .resolve_or_create_node("   ---  ", NodeType::Concept, None, None, &[])
            .is_err());
        assert!(db.find_node_by_alias_norm("kvc").unwrap().is_some());
    }

    #[test]
    fn vector_merge_respects_domain_and_type() {
        let db = KgbDatabase::open_in_memory().unwrap();
        let kv = db
            .resolve_or_create_node(
                "KV Cache",
                NodeType::Concept,
                Some("llm-inference"),
                None,
                &[],
            )
            .unwrap();
        let other_domain = db
            .resolve_or_create_node(
                "PagedAttention KV Blocks",
                NodeType::Concept,
                Some("gastronomy"),
                None,
                &[],
            )
            .unwrap();
        assert!(other_domain.created);
        assert_ne!(other_domain.node.node_id, kv.node.node_id);
        assert_eq!(ledger_count(&db), 0);

        let other_type = db
            .resolve_or_create_node(
                "Key-Value Cache",
                NodeType::DataStructure,
                Some("llm-inference"),
                None,
                &[],
            )
            .unwrap();
        assert!(other_type.created);
        assert_eq!(other_type.node.node_type, NodeType::DataStructure);
        assert_ne!(other_type.node.node_id, kv.node.node_id);
    }

    #[test]
    fn record_merge_roundtrip_splits_back_into_a_node() {
        let db = KgbDatabase::open_in_memory().unwrap();
        let node = db
            .resolve_or_create_node("Hybrid Logical Clock", NodeType::Protocol, None, None, &[])
            .unwrap();
        let alias = db
            .add_alias(&node.node.node_id, "HLC", "human", 0.99)
            .unwrap();
        let merge_id = db
            .record_merge(&alias.alias_id, &node.node.node_id, "HLC", 0.99)
            .unwrap();
        assert_eq!(merge_id.len(), 26);
        let split = db.split_merged_alias(&alias.alias_id).unwrap();
        assert_eq!(split.display_name, "HLC");
        assert_ne!(split.node_id, node.node.node_id);
        assert_eq!(split.node_type, NodeType::Protocol);
        assert_eq!(ledger_count(&db), 0);
    }
}
