import type {
  AttentionRole,
  CaptureTier,
  EdgeProvenance,
  EnrichmentStatus,
  LifecycleState,
  MasteryState,
  NodeType,
  ReadingRung,
  RelationType,
  RoutingDecision,
} from "../types";

export const NODE_TYPES: NodeType[] = [
  "concept",
  "mental_model",
  "algorithm",
  "data_structure",
  "protocol",
  "source",
  "project",
  "person",
  "question",
  "vault_note",
];

export const RELATION_TYPES: RelationType[] = [
  "prerequisite_of",
  "extends",
  "contrasts_with",
  "part_of",
  "generalizes",
  "instantiates",
  "answers",
  "bridges_vault",
  "co_occurred_with",
  "applied_in",
  "sourced_from",
  "authored_by",
];

export const MASTERY_STATES: MasteryState[] = [
  "unseen",
  "encountered",
  "learning",
  "applied",
  "mastered",
  "fading",
];

export const LIFECYCLE_STATES: LifecycleState[] = [
  "radar",
  "frontier",
  "promoted",
  "archived",
  "suppressed",
];

export const READING_RUNGS: ReadingRung[] = ["intuition_5m", "canonical_source", "hands_on_code"];

export const NODE_TYPE_LABEL: Record<NodeType, string> = {
  concept: "Concept",
  mental_model: "Mental model",
  algorithm: "Algorithm",
  data_structure: "Data structure",
  protocol: "Protocol",
  source: "Source",
  project: "Project",
  person: "Person",
  question: "Question",
  vault_note: "Vault note",
};

export const NODE_TYPE_CODE: Record<NodeType, string> = {
  concept: "CON",
  mental_model: "MM",
  algorithm: "ALG",
  data_structure: "DS",
  protocol: "PRT",
  source: "SRC",
  project: "PRJ",
  person: "PER",
  question: "Q",
  vault_note: "VLT",
};

export const NODE_TYPE_COLOR: Record<NodeType, string> = {
  concept: "#8ea4b8",
  mental_model: "#c6a36a",
  algorithm: "#8faf9c",
  data_structure: "#b0a2c4",
  protocol: "#7f9aa6",
  source: "#c4aa96",
  project: "#9db8a6",
  person: "#d7a08c",
  question: "#cbb98a",
  vault_note: "#d9d3c5",
};

export const RELATION_LABEL: Record<RelationType, string> = {
  prerequisite_of: "prerequisite of",
  extends: "extends",
  contrasts_with: "contrasts with",
  part_of: "part of",
  generalizes: "generalizes",
  instantiates: "instantiates",
  answers: "answers",
  bridges_vault: "bridges vault",
  co_occurred_with: "co-occurred with",
  applied_in: "applied in",
  sourced_from: "sourced from",
  authored_by: "authored by",
};

export const RELATION_COLOR: Record<RelationType, string> = {
  prerequisite_of: "#c6a36a",
  extends: "#8eabbf",
  contrasts_with: "#d7a08c",
  part_of: "#7f9aa3",
  generalizes: "#b0a2c4",
  instantiates: "#8fb39a",
  answers: "#cbb98a",
  bridges_vault: "#e4d7bf",
  co_occurred_with: "#8b938c",
  applied_in: "#7d9a86",
  sourced_from: "#c4aa96",
  authored_by: "#c4a3a3",
};

export const MASTERY_LABEL: Record<MasteryState, string> = {
  unseen: "Unseen",
  encountered: "Encountered",
  learning: "Learning",
  applied: "Applied",
  mastered: "Mastered",
  fading: "Fading",
};

export const MASTERY_COLOR: Record<MasteryState, string> = {
  unseen: "#4e555c",
  encountered: "#6e8194",
  learning: "#a68445",
  applied: "#5e8a72",
  mastered: "#d9d3c5",
  fading: "#a56b58",
};

export const LIFECYCLE_LABEL: Record<LifecycleState, string> = {
  radar: "Radar",
  frontier: "Frontier",
  promoted: "Promoted",
  archived: "Archived",
  suppressed: "Suppressed",
};

export const LIFECYCLE_COLOR: Record<LifecycleState, string> = {
  radar: "#8b938c",
  frontier: "#c6a36a",
  promoted: "#8faf9c",
  archived: "#6e766f",
  suppressed: "#d7a08c",
};

export const ENRICHMENT_LABEL: Record<EnrichmentStatus, string> = {
  none: "None",
  queued: "Queued",
  local_only: "Local only",
  enriched: "Enriched",
  failed: "Failed",
};

export const PROVENANCE_LABEL: Record<EdgeProvenance, string> = {
  telemetry: "Telemetry",
  mlx_local: "MLX local",
  frontier_ai: "Frontier AI",
  obsidian_human: "Obsidian human",
  grounded_search: "Grounded search",
};

export const ATTENTION_LABEL: Record<AttentionRole, string> = {
  focused: "Focused",
  co_active: "Co-active",
  background: "Background",
};

export const CAPTURE_LABEL: Record<CaptureTier, string> = {
  ax_tree: "Accessibility tree",
  vision_ocr: "Vision OCR",
  obsidian_sync: "Obsidian sync",
  manual_hud: "Manual HUD",
};

export const RUNG_LABEL: Record<ReadingRung, string> = {
  intuition_5m: "5-Min Intuition",
  canonical_source: "Canonical Source",
  hands_on_code: "Hands-On / Code",
};

export const RUNG_BLURB: Record<ReadingRung, string> = {
  intuition_5m: "A short visual or official guide.",
  canonical_source: "The paper, RFC, or chapter that defines it.",
  hands_on_code: "A readable implementation or notebook.",
};

export const DECISION_LABEL: Record<RoutingDecision, string> = {
  drop: "Drop",
  shadow_radar: "Shadow radar",
  daily_frontier: "Daily frontier",
  auto_promote_vault: "Auto-promote",
  silent_vault_backlink: "Silent backlink",
};

export const DECISION_COLOR: Record<RoutingDecision, string> = {
  drop: "#6e766f",
  shadow_radar: "#8b938c",
  daily_frontier: "#c6a36a",
  auto_promote_vault: "#8faf9c",
  silent_vault_backlink: "#d9d3c5",
};

export function verificationTone(status: string, http: number | null): "ok" | "bad" | "neutral" {
  const text = status.toLowerCase();
  if (text.includes("fail") || text.includes("reject") || (http != null && http >= 400)) return "bad";
  if (text.includes("verif") || text.includes("ok") || http === 200) return "ok";
  return "neutral";
}
