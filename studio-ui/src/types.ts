/** JSON contracts from crates/cortex-core/src/types.rs (serde rename_all = snake_case). */

export type NodeType =
  | "concept"
  | "mental_model"
  | "algorithm"
  | "data_structure"
  | "protocol"
  | "source"
  | "project"
  | "person"
  | "question"
  | "vault_note";

export type RelationType =
  | "prerequisite_of"
  | "extends"
  | "contrasts_with"
  | "part_of"
  | "generalizes"
  | "instantiates"
  | "answers"
  | "bridges_vault"
  | "co_occurred_with"
  | "applied_in"
  | "sourced_from"
  | "authored_by";

export type LifecycleState = "radar" | "frontier" | "promoted" | "archived" | "suppressed";

export type MasteryState = "unseen" | "encountered" | "learning" | "applied" | "mastered" | "fading";

export type EnrichmentStatus = "none" | "queued" | "local_only" | "enriched" | "failed";

export type EdgeProvenance = "telemetry" | "mlx_local" | "frontier_ai" | "obsidian_human" | "grounded_search";

export type AttentionRole = "focused" | "co_active" | "background";

export type CaptureTier = "ax_tree" | "vision_ocr" | "obsidian_sync" | "manual_hud";

export type ReadingRung = "intuition_5m" | "canonical_source" | "hands_on_code";

export type StrictnessProfile = "exploratory" | "balanced" | "strict";

export type RoutingDecision =
  | "drop"
  | "shadow_radar"
  | "daily_frontier"
  | "auto_promote_vault"
  | "silent_vault_backlink";

export interface NodeRecord {
  node_id: string;
  canonical_key: string;
  display_name: string;
  node_type: NodeType;
  domain_tag: string | null;
  sense_disambig: string | null;
  summary_short: string | null;
  vault_bridge_md: string | null;
  lifecycle_state: LifecycleState;
  mastery_state: MasteryState;
  pig_score: number;
  zipf_rarity: number;
  vault_distance: number;
  mastery_stability: number;
  mastery_score: number;
  sighting_count: number;
  distinct_apps_count: number;
  total_dwell_sec: number;
  vault_rel_path: string | null;
  human_zone_hash: string | null;
  managed_zone_hash: string | null;
  last_vault_sync_at: number | null;
  enrichment_status: EnrichmentStatus;
  enriched_at: number | null;
  first_seen_at: number;
  last_seen_at: number;
  last_reviewed_at: number | null;
  created_at: number;
  updated_at: number;
}

export interface NodeAliasRecord {
  alias_id: string;
  node_id: string;
  alias_norm: string;
  alias_display: string;
  source: string;
  confidence: number;
  created_at: number;
}

export interface EdgeRecord {
  edge_id: string;
  source_node_id: string;
  target_node_id: string;
  relation_type: RelationType;
  weight: number;
  confidence: number;
  provenance: EdgeProvenance;
  rationale: string | null;
  co_occurrence_count: number;
  first_seen_at: number;
  last_seen_at: number;
}

export interface WorkSessionRecord {
  session_id: string;
  inferred_topic: string | null;
  primary_project_id: string | null;
  started_at: number;
  ended_at: number | null;
  total_active_sec: number;
  canvas_rel_path: string | null;
}

export interface ObservationRecord {
  obs_id: string;
  node_id: string;
  session_id: string;
  app_bundle_id: string;
  app_name: string;
  window_title_redacted: string;
  source_locator: string | null;
  capture_tier: CaptureTier;
  attention_role: AttentionRole;
  dwell_sec: number;
  switch_count: number;
  was_highlighted: boolean;
  context_sentence: string | null;
  observed_at: number;
}

export interface ReadingItemRecord {
  item_id: string;
  node_id: string;
  rung: ReadingRung;
  title: string;
  venue: string;
  url: string;
  why_relevant: string;
  verification_status: string;
  http_status: number | null;
  verified_at: number | null;
  user_read_state: string;
  created_at: number;
}

export interface AuditEntryRecord {
  audit_id: string;
  provider: string;
  model_name: string | null;
  node_id: string | null;
  payload_json: string;
  input_tokens: number;
  output_tokens: number;
  estimated_cost_usd: number;
  sent_at: number;
}

export interface WindowSnapshot {
  bundle_id: string;
  app_name: string;
  window_title: string;
  source_locator: string | null;
  role: AttentionRole;
  capture_tier: CaptureTier;
  dwell_sec: number;
  switch_count: number;
  is_private_window: boolean;
  selected_text: string | null;
  viewport_text: string;
  observed_at_ms: number;
}

export interface CandidateSpan {
  phrase: string;
  normalized: string;
  zipf_rarity: number;
  context_sentence: string;
  was_highlighted: boolean;
}

export interface PigFeatures {
  rarity: number;
  vault_distance: number;
  attention: number;
  cross_window: number;
  friction_bonus: number;
}

export interface ScoredConcept {
  node_id: string;
  display_name: string;
  pig_score: number;
  features: PigFeatures;
  decision: RoutingDecision;
}

export interface IngestOutcome {
  blocked_reason: string | null;
  active_session_id: string;
  raw_token_count: number;
  stage1_candidate_spans: CandidateSpan[];
  promoted_or_updated: ScoredConcept[];
  suppressed_mastered_ids: string[];
}

export interface GraphNeighborhood {
  center: NodeRecord;
  neighbors: NodeRecord[];
  edges: EdgeRecord[];
  reading_items: ReadingItemRecord[];
  recent_observations: ObservationRecord[];
  aliases: NodeAliasRecord[];
}

export interface BridgeOpportunity {
  node: NodeRecord;
  betweenness_score: number;
  connected_clusters: string[];
  bridge_rationale: string;
}

export interface KnowledgeDebtItem {
  node: NodeRecord;
  debt_score: number;
  reason: string;
}

export interface VaultSyncStats {
  scanned_files: number;
  indexed_nodes: number;
  updated_nodes: number;
  edges_synced: number;
  errors: string[];
}

export interface ForgetStats {
  observations_deleted: number;
  orphan_radar_deleted: number;
}

export interface GraphStats {
  total_nodes: number;
  promoted_nodes: number;
  frontier_nodes: number;
  radar_nodes: number;
  mastered_nodes: number;
  total_edges: number;
  total_sessions: number;
  total_observations: number;
  monthly_spend_usd: number;
  monthly_budget_usd: number;
}

export interface FullGraphSnapshot {
  stats: GraphStats;
  nodes: NodeRecord[];
  edges: EdgeRecord[];
  sessions: WorkSessionRecord[];
}

export interface NoteMarkdown {
  rel_path: string | null;
  markdown: string;
}

export interface PromoteResult {
  node_id: string;
  vault_rel_path: string | null;
  enrichment_status: EnrichmentStatus;
}

export interface OkResult {
  ok: boolean;
}

export interface CanvasExport {
  rel_path: string;
  canvas_json: string;
}

export interface SeedResult {
  seeded_nodes: number;
  seeded_edges: number;
  vault_files: number;
}

export interface ForgetRequest {
  minutes?: number;
  domain_or_app?: string;
}

export interface CanvasExportRequest {
  session_id?: string;
  target_node_id?: string;
}
