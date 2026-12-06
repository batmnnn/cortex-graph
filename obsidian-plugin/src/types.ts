/**
 * TypeScript mirror of the Cortex OS Knowledge Graph Base DTOs.
 * Field names and enum strings match the Rust serde contract in cortex-core
 * (`rename_all = "snake_case"` on enums, snake_case struct fields).
 */

export const CORTEX_VIEW_TYPE = "cortex-os-inspector";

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

export type EdgeProvenance =
  | "telemetry"
  | "mlx_local"
  | "frontier_ai"
  | "obsidian_human"
  | "grounded_search";

export type AttentionRole = "focused" | "co_active" | "background";

export type CaptureTier = "ax_tree" | "vision_ocr" | "obsidian_sync" | "manual_hud";

export type ReadingRung = "intuition_5m" | "canonical_source" | "hands_on_code";

export type ReadingVerification = "verified_live" | "unverified" | "dead";

export type ReadingProgress = "unread" | "opened" | "completed" | "dismissed";

export type AliasSource = "obsidian_yaml" | "mlx" | "frontier_ai" | "human" | "lexical";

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
  source: AliasSource | string;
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

export interface ReadingItemRecord {
  item_id: string;
  node_id: string;
  rung: ReadingRung;
  title: string;
  venue: string;
  url: string;
  why_relevant: string;
  verification_status: ReadingVerification | string;
  http_status: number | null;
  verified_at: number | null;
  user_read_state: ReadingProgress | string;
  created_at: number;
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

/** 2-hop (or server-chosen depth) typed neighborhood for one node. */
export interface GraphNeighborhood {
  center: NodeRecord;
  neighbors: NodeRecord[];
  edges: EdgeRecord[];
  reading_items: ReadingItemRecord[];
  recent_observations: ObservationRecord[];
  aliases: NodeAliasRecord[];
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

/** Ordered prerequisite chain from `kgb.graph.learningPath`, plus an optional canvas the engine already wrote. */
export interface LearningPathResult {
  target: string;
  nodes: NodeRecord[];
  canvas_rel_path: string | null;
}

/** Daily frontier digest returned by `kgb.frontier.today`. */
export interface FrontierBriefing {
  date: string;
  frontier: NodeRecord[];
  knowledge_debt: KnowledgeDebtItem[];
  note_rel_path: string | null;
  markdown: string | null;
}

export interface SessionWindow {
  app_bundle_id: string;
  app_name: string;
  window_title_redacted: string;
  attention_role: AttentionRole;
}

/** Live multi-window work session from `kgb.session.current`. */
export interface SessionPulse {
  session_id: string | null;
  inferred_topic: string | null;
  started_at: number | null;
  windows: SessionWindow[];
  concepts: NodeRecord[];
}

export interface NeighborhoodSnapshot {
  neighborhood: GraphNeighborhood;
  halfLifeDays: number;
  structuralHoleScore: number | null;
  transport: "http" | "uds";
}

/** Relation groups the sidebar always offers first. Other ontology edges follow when present. */
export const PRIMARY_RELATIONS: readonly RelationType[] = [
  "prerequisite_of",
  "contrasts_with",
  "applied_in",
  "bridges_vault",
  "co_occurred_with",
];

export const ALL_RELATIONS: readonly RelationType[] = [
  ...PRIMARY_RELATIONS,
  "extends",
  "part_of",
  "generalizes",
  "instantiates",
  "answers",
  "sourced_from",
  "authored_by",
];

export const SYMMETRIC_RELATIONS: ReadonlySet<string> = new Set([
  "contrasts_with",
  "co_occurred_with",
]);

export const READING_RUNGS: readonly ReadingRung[] = [
  "intuition_5m",
  "canonical_source",
  "hands_on_code",
];

const RELATION_LABELS: Record<string, string> = {
  prerequisite_of: "Prerequisite of",
  contrasts_with: "Contrasts with",
  applied_in: "Applied in",
  bridges_vault: "Bridges vault",
  co_occurred_with: "Co-occurred with",
  extends: "Extends",
  part_of: "Part of",
  generalizes: "Generalizes",
  instantiates: "Instantiates",
  answers: "Answers",
  sourced_from: "Sourced from",
  authored_by: "Authored by",
};

export const RUNG_LABELS: Record<ReadingRung, string> = {
  intuition_5m: "5-Min Intuition",
  canonical_source: "Canonical Source",
  hands_on_code: "Hands-On / Code",
};

export function relationLabel(relation: string): string {
  return RELATION_LABELS[relation] ?? relation.replace(/_/g, " ");
}

const MS_PER_DAY = 86_400_000;

/**
 * Modified Ebbinghaus recall.
 * R(t) = exp(-ln(2) * Δt / S), where S is mastery stability in days (the half-life).
 */
export function recallProbability(
  stabilityDays: number,
  lastAnchorMs: number | null,
  nowMs = Date.now(),
): number {
  if (!Number.isFinite(stabilityDays) || stabilityDays <= 0 || lastAnchorMs == null) return 0;
  const deltaDays = Math.max(0, (nowMs - lastAnchorMs) / MS_PER_DAY);
  const recall = Math.exp((-Math.LN2 * deltaDays) / stabilityDays);
  if (!Number.isFinite(recall)) return 0;
  return Math.min(1, Math.max(0, recall));
}

export function clamp01(value: number): number {
  if (!Number.isFinite(value)) return 0;
  return Math.min(1, Math.max(0, value));
}

export function isVerifiedReading(item: ReadingItemRecord): boolean {
  return item.verification_status === "verified_live";
}
