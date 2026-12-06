pub mod db;
pub mod enrichment;
pub mod error;
pub mod filter;
pub mod graph_intel;
pub mod obsidian;
pub mod pig;
pub mod privacy;
pub mod resolution;
pub mod types;
pub mod vector;

use crate::db::KgbDatabase;
use crate::enrichment::{EnrichmentConfig, EnrichmentWorker};
use crate::error::{CortexError, CortexResult};
use crate::filter::Stage1Filter;
use crate::obsidian::ObsidianVaultConfig;
use crate::pig::{PigEngine, PigWeights};
use crate::privacy::PrivacyFirewall;
use crate::types::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const SESSION_GAP_MS: i64 = 10 * 60 * 1000;

#[derive(Debug, Clone)]
pub struct CortexConfig {
    pub db_path: PathBuf,
    pub vault: Option<ObsidianVaultConfig>,
    pub strictness: StrictnessProfile,
    pub daily_auto_promote_cap: usize,
    pub enrichment: EnrichmentConfig,
}

impl Default for CortexConfig {
    fn default() -> Self {
        Self {
            db_path: PathBuf::from("cortex_kgb.sqlite"),
            vault: None,
            strictness: StrictnessProfile::Balanced,
            daily_auto_promote_cap: 12,
            enrichment: EnrichmentConfig::default(),
        }
    }
}

pub struct CortexEngine {
    pub db: KgbDatabase,
    pub vault: Option<ObsidianVaultConfig>,
    pub privacy: Mutex<PrivacyFirewall>,
    pub filter: Stage1Filter,
    pub pig: Mutex<PigEngine>,
    pub enrichment: EnrichmentWorker,
    pub strictness: StrictnessProfile,
    pub daily_auto_promote_cap: usize,
}

impl CortexEngine {
    pub fn open(config: CortexConfig) -> CortexResult<Self> {
        let db = KgbDatabase::open(&config.db_path)?;
        Self::from_db(db, config)
    }

    pub fn open_in_memory(vault_root: Option<PathBuf>) -> CortexResult<Self> {
        let db = KgbDatabase::open_in_memory()?;
        let config = CortexConfig {
            vault: vault_root.map(ObsidianVaultConfig::new),
            ..CortexConfig::default()
        };
        Self::from_db(db, config)
    }

    fn from_db(db: KgbDatabase, config: CortexConfig) -> CortexResult<Self> {
        let (w_r, w_d, w_a, w_w) = db.get_calibration().unwrap_or((0.26, 0.34, 0.22, 0.18));
        let pig = PigEngine::with_weights(PigWeights {
            w_rarity: w_r,
            w_vault_dist: w_d,
            w_attention: w_a,
            w_cross_window: w_w,
        });
        let enrichment = EnrichmentWorker::new(config.enrichment.clone())?;
        Ok(Self {
            db,
            vault: config.vault,
            privacy: Mutex::new(PrivacyFirewall::new()),
            filter: Stage1Filter::new(),
            pig: Mutex::new(pig),
            enrichment,
            strictness: config.strictness,
            daily_auto_promote_cap: config.daily_auto_promote_cap,
        })
    }

    // ========================================================================
    // INGESTION PIPELINE: PRIVACY -> STAGE-1 -> RESOLUTION -> PIG -> KGB
    // ========================================================================

    pub fn ingest_window_snapshot(&self, snap: &WindowSnapshot) -> CortexResult<IngestOutcome> {
        let now = if snap.observed_at_ms > 0 {
            snap.observed_at_ms
        } else {
            now_ms()
        };
        let session = self.db.get_or_create_active_session(now, SESSION_GAP_MS)?;

        let decision = {
            let fw = self
                .privacy
                .lock()
                .map_err(|_| CortexError::Internal("Privacy lock poisoned".into()))?;
            fw.evaluate_snapshot(snap)
        };

        if !decision.allowed {
            return Ok(IngestOutcome {
                blocked_reason: decision.reason,
                active_session_id: session.session_id,
                raw_token_count: 0,
                stage1_candidate_spans: Vec::new(),
                promoted_or_updated: Vec::new(),
                suppressed_mastered_ids: Vec::new(),
            });
        }

        let raw_token_count = decision.redacted_text.split_whitespace().count();
        let candidates = self.filter.extract_candidates(
            &decision.redacted_text,
            decision.redacted_selected.as_deref(),
        );

        let all_nodes = self.db.list_all_nodes()?;
        let embeddings_map: HashMap<String, Vec<f32>> =
            self.db.load_all_embeddings()?.into_iter().collect();
        let session_obs = self.db.list_observations_for_session(&session.session_id)?;

        // Check if this window corresponds to a coding/IDE project node
        let active_project_id = self.maybe_register_project_node(snap, &decision.redacted_title)?;

        let mut promoted_or_updated = Vec::new();
        let mut suppressed_mastered_ids = Vec::new();
        let mut session_concept_ids = Vec::new();

        for span in &candidates {
            let outcome = self.db.resolve_or_create_node(
                &span.phrase,
                NodeType::Concept,
                None,
                None,
                &[],
            )?;
            let node = outcome.node;
            session_concept_ids.push(node.node_id.clone());

            let cand_vec = vector::embed(&format!("{} {}", span.phrase, span.context_sentence));
            let vault_distance =
                graph_intel::compute_vault_distance(&cand_vec, &all_nodes, &embeddings_map);
            let is_mastered = graph_intel::is_in_mastered_subgraph(&node);

            // Count distinct apps across prior observations for this node in the session
            let mut apps: std::collections::HashSet<String> = session_obs
                .iter()
                .filter(|o| o.node_id == node.node_id)
                .map(|o| o.app_name.clone())
                .collect();
            apps.insert(snap.app_name.clone());

            let attention = PigEngine::compute_attention_score(snap.dwell_sec);
            let cross_window = PigEngine::compute_cross_window_score(
                apps.len().max(1) as u32,
                (node.sighting_count as u32).min(5),
            );
            let friction_bonus =
                PigEngine::compute_friction_bonus(span.was_highlighted, snap.switch_count);

            let features = PigFeatures {
                rarity: span.zipf_rarity,
                vault_distance,
                attention,
                cross_window,
                friction_bonus,
            };

            let promoted_today = self.db.count_promoted_today()?;
            let (pig_score, routing) = {
                let pig_engine = self
                    .pig
                    .lock()
                    .map_err(|_| CortexError::Internal("PIG lock poisoned".into()))?;
                let score = pig_engine.score_concept(&features);
                let route = pig_engine.route_concept(
                    score,
                    self.strictness,
                    is_mastered,
                    promoted_today,
                    self.daily_auto_promote_cap,
                );
                (score, route)
            };

            // Record sanitized observation (NEVER stores raw viewport dump)
            let obs = ObservationRecord {
                obs_id: ulid::Ulid::new().to_string(),
                node_id: node.node_id.clone(),
                session_id: session.session_id.clone(),
                app_bundle_id: snap.bundle_id.clone(),
                app_name: snap.app_name.clone(),
                window_title_redacted: decision.redacted_title.clone(),
                source_locator: snap.source_locator.clone(),
                capture_tier: snap.capture_tier,
                attention_role: snap.role,
                dwell_sec: snap.dwell_sec as i64,
                switch_count: snap.switch_count as i64,
                was_highlighted: span.was_highlighted,
                context_sentence: Some(PrivacyFirewall::sanitize_for_llm(&span.context_sentence)),
                observed_at: now,
            };
            self.db.insert_observation(&obs)?;
            self.db.record_node_sighting(
                &node.node_id,
                snap.dwell_sec as i64,
                pig_score,
                vault_distance,
            )?;

            // Advance mastery state on first sighting
            if node.mastery_state == MasteryState::Unseen {
                let (next_m, next_stab, next_sc) = graph_intel::next_mastery_transition(
                    node.mastery_state,
                    node.mastery_stability,
                    node.mastery_score,
                    "sighting",
                );
                self.db
                    .update_node_mastery(&node.node_id, next_m, next_sc, next_stab)?;
            }

            // Link to active IDE/coding project if present in the session
            if let Some(ref proj_id) = active_project_id {
                if proj_id != &node.node_id {
                    self.db.upsert_edge(
                        &node.node_id,
                        proj_id,
                        RelationType::AppliedIn,
                        0.6,
                        0.82,
                        EdgeProvenance::Telemetry,
                        Some(&format!(
                            "Observed alongside active project window ({})",
                            snap.app_name
                        )),
                    )?;
                }
            }

            // Link to semantic Vault neighbors if strong cosine similarity exists
            self.link_vault_bridges(&node.node_id, &cand_vec, &all_nodes, &embeddings_map)?;

            match routing {
                RoutingDecision::SilentVaultBacklink => {
                    suppressed_mastered_ids.push(node.node_id.clone());
                }
                RoutingDecision::AutoPromoteVault => {
                    self.promote_node_internal(&node.node_id, true)?;
                    promoted_or_updated.push(ScoredConcept {
                        node_id: node.node_id,
                        display_name: node.display_name,
                        pig_score,
                        features,
                        decision: routing,
                    });
                }
                RoutingDecision::DailyFrontier => {
                    if node.lifecycle_state == LifecycleState::Radar {
                        self.db
                            .update_node_lifecycle(&node.node_id, LifecycleState::Frontier)?;
                    }
                    promoted_or_updated.push(ScoredConcept {
                        node_id: node.node_id,
                        display_name: node.display_name,
                        pig_score,
                        features,
                        decision: routing,
                    });
                }
                RoutingDecision::ShadowRadar | RoutingDecision::Drop => {
                    promoted_or_updated.push(ScoredConcept {
                        node_id: node.node_id,
                        display_name: node.display_name,
                        pig_score,
                        features,
                        decision: routing,
                    });
                }
            }
        }

        // Fuse co-occurring concepts within the same multi-window session
        let mut prior_node_ids: Vec<String> = session_obs
            .iter()
            .map(|o| o.node_id.clone())
            .collect();
        prior_node_ids.sort();
        prior_node_ids.dedup();

        for cid in &session_concept_ids {
            for other in prior_node_ids.iter().take(6) {
                if cid != other {
                    self.db.upsert_edge(
                        cid,
                        other,
                        RelationType::CoOccurredWith,
                        0.4,
                        0.75,
                        EdgeProvenance::Telemetry,
                        Some("Co-occurred within the same 10-minute multi-window work session."),
                    )?;
                }
            }
        }

        Ok(IngestOutcome {
            blocked_reason: None,
            active_session_id: session.session_id,
            raw_token_count,
            stage1_candidate_spans: candidates,
            promoted_or_updated,
            suppressed_mastered_ids,
        })
    }

    pub fn commit_mlx_extraction(
        &self,
        batch: &MlxConceptExtraction,
    ) -> CortexResult<Vec<ScoredConcept>> {
        self.db
            .update_session_topic(&batch.session_id, &batch.session_topic, None)?;

        let all_nodes = self.db.list_all_nodes()?;
        let embeddings_map: HashMap<String, Vec<f32>> =
            self.db.load_all_embeddings()?.into_iter().collect();
        let now = now_ms();
        let mut results = Vec::new();

        for concept in &batch.concepts {
            let alias_refs: Vec<&str> = concept.aliases.iter().map(|s| s.as_str()).collect();
            let resolved = self.db.resolve_or_create_node(
                &concept.canonical_name,
                concept.node_type,
                concept.domain_tag.as_deref(),
                concept.sense_disambig.as_deref(),
                &alias_refs,
            )?;
            let node = resolved.node;

            let cand_vec = vector::embed(&format!(
                "{} {}",
                concept.canonical_name, concept.context_sentence
            ));
            let vault_distance =
                graph_intel::compute_vault_distance(&cand_vec, &all_nodes, &embeddings_map);
            let is_mastered = graph_intel::is_in_mastered_subgraph(&node);

            let features = PigFeatures {
                rarity: concept.semantic_specificity.clamp(0.0, 1.0),
                vault_distance,
                attention: PigEngine::compute_attention_score(batch.dwell_sec),
                cross_window: PigEngine::compute_cross_window_score(2, 1),
                friction_bonus: PigEngine::compute_friction_bonus(
                    batch.was_highlighted,
                    batch.switch_count,
                ),
            };

            let promoted_today = self.db.count_promoted_today()?;
            let (pig_score, routing) = {
                let pig = self
                    .pig
                    .lock()
                    .map_err(|_| CortexError::Internal("PIG lock poisoned".into()))?;
                let s = pig.score_concept(&features);
                let r = pig.route_concept(
                    s,
                    self.strictness,
                    is_mastered,
                    promoted_today,
                    self.daily_auto_promote_cap,
                );
                (s, r)
            };

            let obs = ObservationRecord {
                obs_id: ulid::Ulid::new().to_string(),
                node_id: node.node_id.clone(),
                session_id: batch.session_id.clone(),
                app_bundle_id: batch.app_bundle_id.clone(),
                app_name: batch.app_name.clone(),
                window_title_redacted: batch.window_title_redacted.clone(),
                source_locator: batch.source_locator.clone(),
                capture_tier: CaptureTier::AxTree,
                attention_role: AttentionRole::Focused,
                dwell_sec: batch.dwell_sec as i64,
                switch_count: batch.switch_count as i64,
                was_highlighted: batch.was_highlighted,
                context_sentence: Some(PrivacyFirewall::sanitize_for_llm(
                    &concept.context_sentence,
                )),
                observed_at: now,
            };
            self.db.insert_observation(&obs)?;
            self.db.record_node_sighting(
                &node.node_id,
                batch.dwell_sec as i64,
                pig_score,
                vault_distance,
            )?;

            // Commit extracted typed relations
            for rel in &concept.relations {
                let target = self.db.resolve_or_create_node(
                    &rel.target_name,
                    NodeType::Concept,
                    concept.domain_tag.as_deref(),
                    None,
                    &[],
                )?;
                self.db.upsert_edge(
                    &node.node_id,
                    &target.node.node_id,
                    rel.relation_type,
                    rel.confidence,
                    rel.confidence,
                    EdgeProvenance::MlxLocal,
                    Some(&rel.rationale),
                )?;
            }

            if routing == RoutingDecision::AutoPromoteVault {
                self.promote_node_internal(&node.node_id, true)?;
            } else if routing == RoutingDecision::DailyFrontier
                && node.lifecycle_state == LifecycleState::Radar
            {
                self.db
                    .update_node_lifecycle(&node.node_id, LifecycleState::Frontier)?;
            }

            results.push(ScoredConcept {
                node_id: node.node_id,
                display_name: node.display_name,
                pig_score,
                features,
                decision: routing,
            });
        }

        Ok(results)
    }

    // ========================================================================
    // PROMOTION, ENRICHMENT & OBSIDIAN TWO-ZONE SYNC
    // ========================================================================

    pub fn promote_node(&self, node_id: &str, trigger_enrichment: bool) -> CortexResult<NodeRecord> {
        self.promote_node_internal(node_id, trigger_enrichment)?;
        self.db
            .get_node(node_id)?
            .ok_or_else(|| CortexError::NodeNotFound(node_id.to_string()))
    }

    fn promote_node_internal(&self, node_id: &str, trigger_enrichment: bool) -> CortexResult<()> {
        let node = self
            .db
            .get_node(node_id)?
            .ok_or_else(|| CortexError::NodeNotFound(node_id.to_string()))?;

        self.db
            .update_node_lifecycle(node_id, LifecycleState::Promoted)?;

        let (next_m, next_stab, next_sc) = graph_intel::next_mastery_transition(
            node.mastery_state,
            node.mastery_stability,
            node.mastery_score,
            "hud_promote",
        );
        self.db
            .update_node_mastery(node_id, next_m, next_sc, next_stab)?;
        self.db
            .insert_mastery_event(node_id, "hud_promote", next_stab - node.mastery_stability, None)?;

        if trigger_enrichment {
            let neighborhood = self.db.get_neighborhood(node_id, 1)?;
            let spent = self.db.monthly_spend_usd()?;
            if let Ok(enriched) = self.enrichment.enrich_concept(&neighborhood, spent) {
                let status = if enriched.audit_entry.is_some() {
                    EnrichmentStatus::Enriched
                } else {
                    EnrichmentStatus::LocalOnly
                };
                self.db.update_node_enrichment(
                    node_id,
                    &enriched.summary_short,
                    &enriched.vault_bridge_md,
                    status,
                )?;
                for item in enriched.reading_items {
                    self.db.upsert_reading_item(&item)?;
                }
                for (target_name, rel_type, rationale) in enriched.suggested_edges {
                    if let Ok(target_res) = self.db.resolve_or_create_node(
                        &target_name,
                        NodeType::Concept,
                        node.domain_tag.as_deref(),
                        None,
                        &[],
                    ) {
                        if target_res.node.node_id != node_id {
                            let _ = self.db.upsert_edge(
                                node_id,
                                &target_res.node.node_id,
                                rel_type,
                                0.85,
                                0.85,
                                EdgeProvenance::GroundedSearch,
                                Some(&rationale),
                            );
                        }
                    }
                }
                if let Some(audit) = enriched.audit_entry {
                    self.db.insert_audit_entry(&audit)?;
                }
            }
        }

        self.sync_node_to_obsidian(node_id)?;
        Ok(())
    }

    pub fn sync_node_to_obsidian(&self, node_id: &str) -> CortexResult<Option<String>> {
        let Some(ref vault_cfg) = self.vault else {
            return Ok(None);
        };
        let neighborhood = self.db.get_neighborhood(node_id, 1)?;
        let rel_path = neighborhood.center.vault_rel_path.clone().unwrap_or_else(|| {
            format!(
                "{}/{}.md",
                vault_cfg.concepts_dir,
                obsidian::sanitize_filename(&neighborhood.center.display_name)
            )
        });
        let abs_path = vault_cfg.vault_root.join(&rel_path);
        let existing = if abs_path.exists() {
            Some(std::fs::read_to_string(&abs_path)?)
        } else {
            None
        };

        let (rendered, z1_hash, z2_hash) =
            obsidian::render_or_update_note(existing.as_deref(), &neighborhood)?;
        obsidian::atomic_write_file(&abs_path, &rendered)?;
        self.db.update_node_vault_sync(
            node_id,
            Some(&rel_path),
            Some(&z1_hash),
            Some(&z2_hash),
        )?;
        Ok(Some(rel_path))
    }

    pub fn read_node_markdown(&self, node_id: &str) -> CortexResult<(Option<String>, String)> {
        let neighborhood = self.db.get_neighborhood(node_id, 1)?;
        if let (Some(ref vault_cfg), Some(ref rel_path)) =
            (&self.vault, &neighborhood.center.vault_rel_path)
        {
            let abs = vault_cfg.vault_root.join(rel_path);
            if abs.exists() {
                return Ok((Some(rel_path.clone()), std::fs::read_to_string(abs)?));
            }
        }
        let (rendered, _, _) = obsidian::render_or_update_note(None, &neighborhood)?;
        Ok((neighborhood.center.vault_rel_path, rendered))
    }

    pub fn sync_obsidian_vault_full(&self) -> CortexResult<VaultSyncStats> {
        let Some(ref vault_cfg) = self.vault else {
            return Ok(VaultSyncStats {
                scanned_files: 0,
                indexed_nodes: 0,
                updated_nodes: 0,
                edges_synced: 0,
                errors: vec!["No Obsidian vault configured.".to_string()],
            });
        };

        std::fs::create_dir_all(&vault_cfg.vault_root)?;
        let scanned = obsidian::scan_obsidian_vault(&vault_cfg.vault_root)?;
        let mut indexed_nodes = 0usize;
        let mut updated_nodes = 0usize;
        let mut edges_synced = 0usize;
        let errors = Vec::new();
        let mut pending_links: Vec<(String, Vec<String>, Vec<(String, String)>)> = Vec::new();

        for file in &scanned {
            let parsed = &file.parsed;
            let title = Path::new(&file.rel_path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Untitled")
                .to_string();

            let existing = if let Some(ref cid) = parsed.cortex_id {
                self.db.get_node(cid)?
            } else {
                self.db.get_node_by_vault_path(&file.rel_path)?
            };

            let node_id = if let Some(node) = existing {
                updated_nodes += 1;
                if node.human_zone_hash.as_deref() != Some(parsed.zone1_hash.as_str()) {
                    let (nm, nstab, nsc) = graph_intel::next_mastery_transition(
                        node.mastery_state,
                        node.mastery_stability,
                        node.mastery_score,
                        "human_note_edit",
                    );
                    self.db
                        .update_node_mastery(&node.node_id, nm, nsc, nstab)?;
                    self.db.insert_mastery_event(
                        &node.node_id,
                        "human_note_edit",
                        nstab - node.mastery_stability,
                        None,
                    )?;
                }
                self.db.update_node_vault_sync(
                    &node.node_id,
                    Some(&file.rel_path),
                    Some(&parsed.zone1_hash),
                    None,
                )?;
                node.node_id
            } else {
                let alias_refs: Vec<&str> = parsed.aliases.iter().map(|s| s.as_str()).collect();
                let res = self.db.resolve_or_create_node(
                    &title,
                    NodeType::VaultNote,
                    parsed.tags.first().map(|s| s.as_str()),
                    None,
                    &alias_refs,
                )?;
                indexed_nodes += 1;
                self.db
                    .update_node_lifecycle(&res.node.node_id, LifecycleState::Promoted)?;
                // Existing human vault notes start with solid baseline mastery
                self.db.update_node_mastery(
                    &res.node.node_id,
                    MasteryState::Mastered,
                    0.85,
                    60.0,
                )?;
                self.db.update_node_vault_sync(
                    &res.node.node_id,
                    Some(&file.rel_path),
                    Some(&parsed.zone1_hash),
                    None,
                )?;
                let emb = vector::embed(&format!("{} {}", title, parsed.zone1_human));
                self.db
                    .save_embedding(&res.node.node_id, vector::MODEL_ID, &emb)?;
                res.node.node_id
            };

            pending_links.push((node_id, parsed.wikilinks.clone(), parsed.typed_edges.clone()));
        }

        // Second pass: sync human [[wikilinks]] and typed YAML edges into KGB
        for (src_id, wikilinks, typed_edges) in pending_links {
            for target_title in wikilinks {
                if let Some(target_node) = self
                    .db
                    .find_node_by_alias_norm(&normalize_term(&target_title))?
                {
                    if target_node.node_id != src_id {
                        self.db.upsert_edge(
                            &src_id,
                            &target_node.node_id,
                            RelationType::BridgesVault,
                            1.0,
                            0.95,
                            EdgeProvenance::ObsidianHuman,
                            Some("Linked explicitly via Obsidian [[wikilink]]."),
                        )?;
                        edges_synced += 1;
                    }
                }
            }
            for (rel_str, target_title) in typed_edges {
                if let Ok(rel_type) = rel_str.parse::<RelationType>() {
                    if let Some(target_node) = self
                        .db
                        .find_node_by_alias_norm(&normalize_term(&target_title))?
                    {
                        if target_node.node_id != src_id {
                            self.db.upsert_edge(
                                &src_id,
                                &target_node.node_id,
                                rel_type,
                                1.0,
                                0.95,
                                EdgeProvenance::ObsidianHuman,
                                Some("Typed edge declared in Obsidian YAML frontmatter."),
                            )?;
                            edges_synced += 1;
                        }
                    }
                }
            }
        }

        Ok(VaultSyncStats {
            scanned_files: scanned.len(),
            indexed_nodes,
            updated_nodes,
            edges_synced,
            errors,
        })
    }

    // ========================================================================
    // GRAPH INTELLIGENCE QUERIES & USER ACTIONS
    // ========================================================================

    pub fn mark_mastered(&self, node_id: &str) -> CortexResult<()> {
        let node = self
            .db
            .get_node(node_id)?
            .ok_or_else(|| CortexError::NodeNotFound(node_id.to_string()))?;
        let (nm, nstab, nsc) = graph_intel::next_mastery_transition(
            node.mastery_state,
            node.mastery_stability,
            node.mastery_score,
            "mark_mastered",
        );
        self.db.update_node_mastery(node_id, nm, nsc, nstab)?;
        self.db.insert_mastery_event(
            node_id,
            "mark_mastered",
            nstab - node.mastery_stability,
            None,
        )?;
        let _ = self.sync_node_to_obsidian(node_id);
        Ok(())
    }

    pub fn dismiss_node(&self, node_id: &str) -> CortexResult<()> {
        self.db
            .update_node_lifecycle(node_id, LifecycleState::Suppressed)?;
        self.db
            .insert_mastery_event(node_id, "hud_dismiss", 0.0, None)?;
        Ok(())
    }

    pub fn search_kgb(&self, query: &str, filters: &SearchFilters) -> CortexResult<Vec<NodeRecord>> {
        let limit = filters.limit.unwrap_or(25);
        if query.trim().is_empty() {
            return self.db.list_nodes(filters);
        }
        let mut results = self.db.search_fts(query, limit)?;
        if results.len() < limit {
            let q_vec = vector::embed(query);
            let all_embs = self.db.load_all_embeddings()?;
            let top = vector::top_k_similar(&q_vec, &all_embs, limit);
            for (nid, sim) in top {
                if sim > 0.25 && !results.iter().any(|n| n.node_id == nid) {
                    if let Some(node) = self.db.get_node(&nid)? {
                        results.push(node);
                    }
                }
            }
        }
        results.retain(|n| {
            filters.node_type.map_or(true, |t| n.node_type == t)
                && filters
                    .lifecycle_state
                    .map_or(true, |l| n.lifecycle_state == l)
                && filters.mastery_state.map_or(true, |m| n.mastery_state == m)
                && filters
                    .domain_tag
                    .as_ref()
                    .map_or(true, |d| n.domain_tag.as_deref() == Some(d.as_str()))
        });
        results.truncate(limit);
        Ok(results)
    }

    pub fn find_learning_path(&self, target_node_id: &str) -> CortexResult<Vec<NodeRecord>> {
        let nodes = self.db.list_all_nodes()?;
        let edges = self.db.list_all_edges()?;
        Ok(graph_intel::find_learning_path(target_node_id, &nodes, &edges))
    }

    pub fn get_knowledge_debt(&self, limit: usize) -> CortexResult<Vec<KnowledgeDebtItem>> {
        let nodes = self.db.list_all_nodes()?;
        let mut items = graph_intel::detect_knowledge_debt(&nodes);
        items.truncate(limit);
        Ok(items)
    }

    pub fn get_structural_holes(&self, limit: usize) -> CortexResult<Vec<BridgeOpportunity>> {
        let nodes = self.db.list_all_nodes()?;
        let edges = self.db.list_all_edges()?;
        Ok(graph_intel::discover_structural_holes(&nodes, &edges, limit))
    }

    pub fn get_full_graph_snapshot(&self) -> CortexResult<FullGraphSnapshot> {
        let stats = self
            .db
            .get_graph_stats(self.enrichment.config().monthly_budget_usd)?;
        let nodes = self.db.list_all_nodes()?;
        let edges = self.db.list_all_edges()?;
        let sessions = self.db.list_sessions(25)?;
        Ok(FullGraphSnapshot {
            stats,
            nodes,
            edges,
            sessions,
        })
    }

    pub fn export_session_canvas(&self, session_id: &str) -> CortexResult<(String, String)> {
        let sessions = self.db.list_sessions(50)?;
        let session = sessions
            .into_iter()
            .find(|s| s.session_id == session_id)
            .ok_or_else(|| CortexError::SessionNotFound(session_id.to_string()))?;
        let obs = self.db.list_observations_for_session(session_id)?;
        let node_ids: std::collections::HashSet<String> =
            obs.into_iter().map(|o| o.node_id).collect();
        let all_nodes = self.db.list_all_nodes()?;
        let all_edges = self.db.list_all_edges()?;

        let session_nodes: Vec<NodeRecord> = if node_ids.is_empty() {
            all_nodes.into_iter().take(12).collect()
        } else {
            all_nodes
                .into_iter()
                .filter(|n| node_ids.contains(&n.node_id))
                .collect()
        };
        let canvas_json = obsidian::generate_session_canvas(&session, &session_nodes, &all_edges)?;
        let date = chrono::Utc::now().format("%Y-%m-%d").to_string();
        let rel_path = format!(
            "Cortex/Canvases/{} Session Map.canvas",
            date
        );
        if let Some(ref vault_cfg) = self.vault {
            obsidian::write_canvas_file(&vault_cfg.vault_root, &rel_path, &canvas_json)?;
            self.db.update_session_canvas(session_id, &rel_path)?;
        }
        Ok((rel_path, canvas_json))
    }

    pub fn export_learning_path_canvas(&self, target_node_id: &str) -> CortexResult<(String, String)> {
        let target = self
            .db
            .get_node(target_node_id)?
            .ok_or_else(|| CortexError::NodeNotFound(target_node_id.to_string()))?;
        let path = self.find_learning_path(target_node_id)?;
        let edges = self.db.list_all_edges()?;
        let canvas_json =
            obsidian::generate_learning_path_canvas(&target.display_name, &path, &edges)?;
        let rel_path = format!(
            "Cortex/Canvases/Path - {}.canvas",
            obsidian::sanitize_filename(&target.display_name)
        );
        if let Some(ref vault_cfg) = self.vault {
            obsidian::write_canvas_file(&vault_cfg.vault_root, &rel_path, &canvas_json)?;
        }
        Ok((rel_path, canvas_json))
    }

    // ========================================================================
    // INTERNAL HELPERS
    // ========================================================================

    fn maybe_register_project_node(
        &self,
        snap: &WindowSnapshot,
        redacted_title: &str,
    ) -> CortexResult<Option<String>> {
        let app_lower = snap.app_name.to_lowercase();
        let is_ide = app_lower.contains("cursor")
            || app_lower.contains("code")
            || app_lower.contains("xcode")
            || app_lower.contains("zed")
            || app_lower.contains("warp")
            || app_lower.contains("terminal");
        if !is_ide {
            return Ok(None);
        }
        let proj_name = redacted_title
            .split(['—', '-', '|'])
            .last()
            .map(str::trim)
            .filter(|s| s.len() >= 2 && s.len() <= 48)
            .unwrap_or("active-workspace");

        let res = self.db.resolve_or_create_node(
            proj_name,
            NodeType::Project,
            Some("engineering"),
            Some("Local active coding workspace"),
            &[],
        )?;
        Ok(Some(res.node.node_id))
    }

    fn link_vault_bridges(
        &self,
        node_id: &str,
        cand_vec: &[f32],
        all_nodes: &[NodeRecord],
        embeddings_map: &HashMap<String, Vec<f32>>,
    ) -> CortexResult<()> {
        let mut best: Vec<(&NodeRecord, f64)> = Vec::new();
        for other in all_nodes {
            if other.node_id == node_id {
                continue;
            }
            if other.node_type != NodeType::VaultNote
                && other.lifecycle_state != LifecycleState::Promoted
            {
                continue;
            }
            if let Some(ov) = embeddings_map.get(&other.node_id) {
                let sim = vector::cosine_similarity(cand_vec, ov);
                if sim >= 0.42 {
                    best.push((other, sim));
                }
            }
        }
        best.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        for (neighbor, sim) in best.into_iter().take(2) {
            self.db.upsert_edge(
                node_id,
                &neighbor.node_id,
                RelationType::BridgesVault,
                sim,
                sim.clamp(0.5, 0.95),
                EdgeProvenance::MlxLocal,
                Some(&format!(
                    "High semantic bridge ({:.0}%) to existing vault note [[{}]].",
                    sim * 100.0,
                    neighbor.display_name
                )),
            )?;
        }
        Ok(())
    }

    // ========================================================================
    // RICH REALISTIC DEMO WORKSPACE SEEDER (MULTI-WINDOW KGB + VAULT FILES)
    // ========================================================================

    pub fn seed_demo_workspace(&self) -> CortexResult<(usize, usize, usize)> {
        let now = now_ms();

        // 1. Seed pre-existing human Obsidian Vault Notes if vault configured
        let mut vault_files_written = 0usize;
        if let Some(ref vault_cfg) = self.vault {
            let notes_dir = vault_cfg.vault_root.join("Notes");
            std::fs::create_dir_all(&notes_dir)?;
            let human_notes = [
                (
                    "LLM Sampling Strategies.md",
                    "---\ntags: [llm, inference]\n---\n\n# LLM Sampling Strategies\n\nMy personal notes comparing temperature scaling, top-p, and min-p decoding.\n\nOpen question: can draft models accelerate autoregressive decoding without introducing temperature drift?\n",
                ),
                (
                    "OS Virtual Memory Paging.md",
                    "---\ntags: [systems, os]\n---\n\n# OS Virtual Memory Paging\n\nPage tables decouple contiguous virtual address spaces from fragmented physical RAM frames, enabling copy-on-write forks.\n",
                ),
                (
                    "Local-First Architecture.md",
                    "---\ntags: [distributed-systems, sync]\n---\n\n# Local-First Architecture\n\nNotes on offline-first sync engines. Unresolved bug: concurrent paragraph insertion at the same cursor can interleave characters.\n",
                ),
                (
                    "Polynomial Interpolation.md",
                    "---\ntags: [math, cryptography]\n---\n\n# Polynomial Interpolation\n\nLagrange basis polynomials and the Schwartz-Zippel lemma for zero-knowledge soundness.\n",
                ),
            ];
            for (name, body) in human_notes {
                let p = notes_dir.join(name);
                if !p.exists() {
                    std::fs::write(&p, body)?;
                    vault_files_written += 1;
                }
            }
            let _ = self.sync_obsidian_vault_full()?;
        }

        // 2. Seed rich multi-domain Knowledge Graph Base nodes, edges, sessions & reading ladders
        let s1 = self.db.get_or_create_active_session(now, SESSION_GAP_MS)?;
        self.db.update_session_topic(
            &s1.session_id,
            "Speculative Decoding & Paged KV-Cache Rollback",
            None,
        )?;

        let specs: Vec<(&str, NodeType, &str, LifecycleState, MasteryState, f64, f64, i64, i64, &str)> = vec![
            ("LLM Sampling Strategies", NodeType::VaultNote, "llm-inference", LifecycleState::Promoted, MasteryState::Mastered, 0.35, 0.92, 12, 3, "Human vault hub on top-p, min-p, and autoregressive sampling."),
            ("OS Virtual Memory Paging", NodeType::VaultNote, "systems", LifecycleState::Promoted, MasteryState::Mastered, 0.28, 0.90, 9, 2, "Human vault hub on virtual-to-physical page tables and copy-on-write."),
            ("Local-First Architecture", NodeType::VaultNote, "distributed-systems", LifecycleState::Promoted, MasteryState::Mastered, 0.31, 0.88, 11, 3, "Human vault hub on offline-first replication and sync engines."),
            ("Polynomial Interpolation", NodeType::VaultNote, "cryptography", LifecycleState::Promoted, MasteryState::Mastered, 0.29, 0.86, 8, 2, "Human vault hub on Lagrange bases and Schwartz-Zippel lemma."),
            ("kv-cache-engine", NodeType::Project, "llm-inference", LifecycleState::Promoted, MasteryState::Applied, 0.72, 0.78, 14, 2, "Active Rust repository implementing paged KV-cache block allocation and rollback."),
            ("Importance Sampling", NodeType::Algorithm, "llm-inference", LifecycleState::Promoted, MasteryState::Learning, 0.74, 0.45, 4, 2, "Monte Carlo density-ratio estimation underlying speculative acceptance criteria."),
            ("Modified Rejection Sampling", NodeType::Algorithm, "llm-inference", LifecycleState::Promoted, MasteryState::Learning, 0.91, 0.40, 5, 3, "Accepts draft tokens with probability min(1, p(x)/q(x)) and resamples from norm(max(0, p-q)), guaranteeing exact target distribution equivalence."),
            ("Arithmetic Intensity", NodeType::MentalModel, "systems", LifecycleState::Promoted, MasteryState::Learning, 0.84, 0.42, 4, 2, "FLOPs executed per byte moved from HBM; explains why verifying K draft tokens in parallel costs roughly 1 token of memory-bound latency."),
            ("PagedAttention Block Table", NodeType::DataStructure, "llm-inference", LifecycleState::Frontier, MasteryState::Encountered, 0.86, 0.20, 6, 3, "Virtual-memory-inspired indirection table mapping logical KV blocks to non-contiguous GPU pages, bridging OS Paging and LLM Inference."),
            ("Medusa Heads", NodeType::Algorithm, "llm-inference", LifecycleState::Frontier, MasteryState::Encountered, 0.76, 0.15, 4, 2, "Parallel multi-token decoding heads attached directly to the target backbone, avoiding a separate draft model."),
            ("Fugue CRDT", NodeType::DataStructure, "distributed-systems", LifecycleState::Promoted, MasteryState::Learning, 0.93, 0.38, 5, 2, "Maximal non-interleaving tree CRDT preventing concurrent paragraph interleaving in offline collaborative editing."),
            ("Hybrid Logical Clock", NodeType::Protocol, "distributed-systems", LifecycleState::Frontier, MasteryState::Encountered, 0.82, 0.25, 6, 3, "Combines physical NTP wall-clock timestamps with Lamport counters for bounded causal ordering in 64 bits."),
            ("Causal Stability", NodeType::Concept, "distributed-systems", LifecycleState::Frontier, MasteryState::Encountered, 0.79, 0.15, 4, 2, "Point at which all replicas have observed an operation, safely unlocking CRDT tombstone garbage collection."),
            ("Bilinear Elliptic Pairings", NodeType::Concept, "cryptography", LifecycleState::Frontier, MasteryState::Encountered, 0.81, 0.20, 4, 2, "Cryptographic map e(g^a, h^b) = e(g,h)^{ab} enabling constant-size polynomial opening verification."),
            ("KZG Polynomial Commitments", NodeType::Protocol, "cryptography", LifecycleState::Promoted, MasteryState::Learning, 0.95, 0.35, 7, 3, "Constant-size 48-byte polynomial commitment scheme with O(1) opening proofs using bilinear pairings."),
            ("PlonK Permutation Argument", NodeType::Algorithm, "cryptography", LifecycleState::Frontier, MasteryState::Encountered, 0.89, 0.12, 5, 2, "Grand product accumulator Z(X) enforcing arithmetic circuit wire copy-constraints over multiplicative subgroups."),
        ];

        let mut ids: HashMap<String, String> = HashMap::new();
        for (name, ntype, domain, lc, mastery, pig, mscore, sightings, apps, summary) in specs {
            let res = self
                .db
                .resolve_or_create_node(name, ntype, Some(domain), Some(summary), &[])?;
            let nid = res.node.node_id.clone();
            self.db.update_node_lifecycle(&nid, lc)?;
            let stab = if mastery == MasteryState::Mastered { 75.0 } else { 14.0 };
            self.db.update_node_mastery(&nid, mastery, mscore, stab)?;
            self.db.update_node_enrichment(
                &nid,
                summary,
                &format!("Contextual bridge computed across your `{domain}` knowledge cluster."),
                EnrichmentStatus::Enriched,
            )?;
            // Seed sighting counts & distinct apps directly for realistic Knowledge Debt & stats
            self.db.with_conn(|conn| {
                conn.execute(
                    "UPDATE nodes SET pig_score = ?1, sighting_count = ?2, distinct_apps_count = ?3, total_dwell_sec = ?4 WHERE node_id = ?5",
                    rusqlite::params![pig, sightings, apps, sightings * 48, nid],
                )?;
                Ok(())
            })?;
            ids.insert(name.to_string(), nid);
        }

        // Typed Semantic & Multi-Window Edges (including cross-cluster Structural Holes!)
        let edge_specs: Vec<(&str, &str, RelationType, f64, &str)> = vec![
            ("Importance Sampling", "Modified Rejection Sampling", RelationType::PrerequisiteOf, 1.4, "Foundational density-ratio estimator behind min(1, p(x)/q(x))."),
            ("Modified Rejection Sampling", "LLM Sampling Strategies", RelationType::BridgesVault, 1.6, "Resolves open temperature-drift question in existing vault note."),
            ("Modified Rejection Sampling", "kv-cache-engine", RelationType::AppliedIn, 1.5, "Co-active Cursor session implementing block rollback in kv_cache.rs."),
            ("Modified Rejection Sampling", "Medusa Heads", RelationType::ContrastsWith, 1.1, "Separate draft model vs parallel backbone decoding heads."),
            ("Modified Rejection Sampling", "Arithmetic Intensity", RelationType::CoOccurredWith, 1.3, "Seen together across Arc arXiv paper and Warp HBM profiler."),
            ("OS Virtual Memory Paging", "PagedAttention Block Table", RelationType::PrerequisiteOf, 1.5, "Logical-to-physical page indirection generalizes OS paging to GPU KV blocks."),
            ("PagedAttention Block Table", "kv-cache-engine", RelationType::AppliedIn, 1.6, "Bridges OS systems cluster directly into active LLM inference codebase."),
            ("PagedAttention Block Table", "Arithmetic Intensity", RelationType::CoOccurredWith, 1.2, "Memory fragmentation and HBM bandwidth co-occur in inference profiling."),
            ("Fugue CRDT", "Local-First Architecture", RelationType::BridgesVault, 1.7, "Fixes concurrent character interleaving issue logged in your vault."),
            ("Hybrid Logical Clock", "Fugue CRDT", RelationType::CoOccurredWith, 1.3, "Observed across Keynote slide (Vision OCR) and Cursor crdt_merge.ts."),
            ("Causal Stability", "Fugue CRDT", RelationType::Extends, 1.2, "Enables safe tombstone garbage collection for long-lived CRDT trees."),
            ("Hybrid Logical Clock", "OS Virtual Memory Paging", RelationType::CoOccurredWith, 0.8, "Shared distributed-systems/OS systems engineering vocabulary."),
            ("Polynomial Interpolation", "Bilinear Elliptic Pairings", RelationType::PrerequisiteOf, 1.3, "Algebraic foundation before pairing-based polynomial commitments."),
            ("Bilinear Elliptic Pairings", "KZG Polynomial Commitments", RelationType::PrerequisiteOf, 1.6, "Pairing check e(g^a, h^b) powers O(1) KZG opening proofs."),
            ("KZG Polynomial Commitments", "Polynomial Interpolation", RelationType::BridgesVault, 1.5, "Directly builds on Lagrange bases in your existing math note."),
            ("KZG Polynomial Commitments", "PlonK Permutation Argument", RelationType::PrerequisiteOf, 1.4, "Commits to the grand product accumulator polynomial Z(X)."),
        ];

        for (src, dst, rel, weight, rationale) in &edge_specs {
            if let (Some(sid), Some(tid)) = (ids.get(*src), ids.get(*dst)) {
                self.db.upsert_edge(
                    sid,
                    tid,
                    *rel,
                    *weight,
                    0.92,
                    EdgeProvenance::FrontierAi,
                    Some(rationale),
                )?;
            }
        }

        // Seed realistic Observations & Verified 3-Rung Reading Ladders
        if let Some(mrs_id) = ids.get("Modified Rejection Sampling") {
            self.db.insert_observation(&ObservationRecord {
                obs_id: ulid::Ulid::new().to_string(),
                node_id: mrs_id.clone(),
                session_id: s1.session_id.clone(),
                app_bundle_id: "company.thebrowser.Browser".into(),
                app_name: "Arc".into(),
                window_title_redacted: "arXiv:2302.01318 — Speculative Sampling".into(),
                source_locator: Some("https://arxiv.org/abs/2302.01318".into()),
                capture_tier: CaptureTier::AxTree,
                attention_role: AttentionRole::Focused,
                dwell_sec: 214,
                switch_count: 6,
                was_highlighted: true,
                context_sentence: Some(
                    "Modified rejection sampling preserves exact target distribution while amortizing KV-cache bandwidth.".into(),
                ),
                observed_at: now - 300_000,
            })?;
            self.db.insert_observation(&ObservationRecord {
                obs_id: ulid::Ulid::new().to_string(),
                node_id: mrs_id.clone(),
                session_id: s1.session_id.clone(),
                app_bundle_id: "com.todesktop.cursor".into(),
                app_name: "Cursor".into(),
                window_title_redacted: "kv_cache.rs — kv-cache-engine".into(),
                source_locator: Some("src/kv_cache.rs:142".into()),
                capture_tier: CaptureTier::AxTree,
                attention_role: AttentionRole::CoActive,
                dwell_sec: 148,
                switch_count: 5,
                was_highlighted: false,
                context_sentence: Some("rollback_paged_blocks reclaims rejected speculative draft token slots.".into()),
                observed_at: now - 120_000,
            })?;

            let ladders = [
                (ReadingRung::Intuition5m, "Assisted Generation & Speculative Sampling Visualized", "Hugging Face Blog", "https://huggingface.co/blog/assisted-generation", "Walks through p(x)/q(x) acceptance intuition visually."),
                (ReadingRung::CanonicalSource, "Accelerating Large Language Model Decoding with Speculative Sampling", "arXiv:2302.01318", "https://arxiv.org/abs/2302.01318", "Theorem 1 formalizes lossless target distribution equivalence."),
                (ReadingRung::HandsOnCode, "vLLM Speculative Decoding Worker", "GitHub (vllm-project/vllm)", "https://github.com/vllm-project/vllm", "Production KV-cache block rollback implementation."),
            ];
            for (rung, title, venue, url, why) in ladders {
                self.db.upsert_reading_item(&ReadingItemRecord {
                    item_id: ulid::Ulid::new().to_string(),
                    node_id: mrs_id.clone(),
                    rung,
                    title: title.into(),
                    venue: venue.into(),
                    url: url.into(),
                    why_relevant: why.into(),
                    verification_status: "verified_live".into(),
                    http_status: Some(200),
                    verified_at: Some(now),
                    user_read_state: "unread".into(),
                    created_at: now,
                })?;
            }
        }

        if let Some(kzg_id) = ids.get("KZG Polynomial Commitments") {
            let ladders = [
                (ReadingRung::Intuition5m, "KZG Polynomial Commitments Explained", "Dankrad Feist", "https://dankradfeist.de/ethereum/2020/06/16/kate-polynomial-commitments.html", "Builds clear intuition from secret tau evaluation."),
                (ReadingRung::CanonicalSource, "Constant-Size Commitments to Polynomials", "ASIACRYPT 2010", "https://www.iacr.org/archive/asiacrypt2010/6477178/6477178.pdf", "Original Kate-Zaverucha-Goldberg construction."),
                (ReadingRung::HandsOnCode, "arkworks-rs/poly-commit KZG10", "GitHub (Rust)", "https://github.com/arkworks-rs/poly-commit", "Production Rust BLS12-381 KZG implementation."),
            ];
            for (rung, title, venue, url, why) in ladders {
                self.db.upsert_reading_item(&ReadingItemRecord {
                    item_id: ulid::Ulid::new().to_string(),
                    node_id: kzg_id.clone(),
                    rung,
                    title: title.into(),
                    venue: venue.into(),
                    url: url.into(),
                    why_relevant: why.into(),
                    verification_status: "verified_live".into(),
                    http_status: Some(200),
                    verified_at: Some(now),
                    user_read_state: "unread".into(),
                    created_at: now,
                })?;
            }
        }

        // Write promoted notes & session canvas to Obsidian vault if configured
        for promoted_name in [
            "Modified Rejection Sampling",
            "Arithmetic Intensity",
            "Fugue CRDT",
            "KZG Polynomial Commitments",
        ] {
            if let Some(nid) = ids.get(promoted_name) {
                if self.sync_node_to_obsidian(nid)?.is_some() {
                    vault_files_written += 1;
                }
            }
        }
        let _ = self.export_session_canvas(&s1.session_id);

        // Seed 1 sample Outbound Audit entry so Audit View shows exact data-minimized JSON
        if let Some(mrs_id) = ids.get("Modified Rejection Sampling") {
            let nh = self.db.get_neighborhood(mrs_id, 1)?;
            let payload = enrichment::OutboundEnrichmentPayload::from_neighborhood(&nh);
            let payload_json = payload.to_outbound_json().unwrap_or_else(|_| "{}".into());
            self.db.insert_audit_entry(&AuditEntryRecord {
                audit_id: ulid::Ulid::new().to_string(),
                provider: "air_gapped_local_demo".into(),
                model_name: Some("mlx-qwen-4b-4bit".into()),
                node_id: Some(mrs_id.clone()),
                payload_json,
                input_tokens: 312,
                output_tokens: 428,
                estimated_cost_usd: 0.0042,
                sent_at: now - 60_000,
            })?;
        }

        let stats = self.db.get_graph_stats(5.0)?;
        Ok((stats.total_nodes, stats.total_edges, vault_files_written))
    }
}

pub type SharedEngine = Arc<CortexEngine>;
