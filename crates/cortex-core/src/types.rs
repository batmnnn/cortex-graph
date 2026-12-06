use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

// ============================================================================
// ONTOLOGY ENUMS — 10 FIRST-CLASS NODE TYPES & 12 TYPED RELATIONS
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeType {
    Concept,
    MentalModel,
    Algorithm,
    DataStructure,
    Protocol,
    Source,
    Project,
    Person,
    Question,
    VaultNote,
}

impl NodeType {
    pub fn as_str(&self) -> &'static str {
        match self {
            NodeType::Concept => "concept",
            NodeType::MentalModel => "mental_model",
            NodeType::Algorithm => "algorithm",
            NodeType::DataStructure => "data_structure",
            NodeType::Protocol => "protocol",
            NodeType::Source => "source",
            NodeType::Project => "project",
            NodeType::Person => "person",
            NodeType::Question => "question",
            NodeType::VaultNote => "vault_note",
        }
    }
}

impl fmt::Display for NodeType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for NodeType {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_lowercase().as_str() {
            "concept" => Ok(NodeType::Concept),
            "mental_model" => Ok(NodeType::MentalModel),
            "algorithm" => Ok(NodeType::Algorithm),
            "data_structure" => Ok(NodeType::DataStructure),
            "protocol" => Ok(NodeType::Protocol),
            "source" => Ok(NodeType::Source),
            "project" => Ok(NodeType::Project),
            "person" => Ok(NodeType::Person),
            "question" => Ok(NodeType::Question),
            "vault_note" => Ok(NodeType::VaultNote),
            other => Err(format!("Unknown node_type: {other}")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelationType {
    PrerequisiteOf,
    Extends,
    ContrastsWith,
    PartOf,
    Generalizes,
    Instantiates,
    Answers,
    BridgesVault,
    CoOccurredWith,
    AppliedIn,
    SourcedFrom,
    AuthoredBy,
}

impl RelationType {
    pub fn as_str(&self) -> &'static str {
        match self {
            RelationType::PrerequisiteOf => "prerequisite_of",
            RelationType::Extends => "extends",
            RelationType::ContrastsWith => "contrasts_with",
            RelationType::PartOf => "part_of",
            RelationType::Generalizes => "generalizes",
            RelationType::Instantiates => "instantiates",
            RelationType::Answers => "answers",
            RelationType::BridgesVault => "bridges_vault",
            RelationType::CoOccurredWith => "co_occurred_with",
            RelationType::AppliedIn => "applied_in",
            RelationType::SourcedFrom => "sourced_from",
            RelationType::AuthoredBy => "authored_by",
        }
    }
}

impl fmt::Display for RelationType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for RelationType {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_lowercase().as_str() {
            "prerequisite_of" => Ok(RelationType::PrerequisiteOf),
            "extends" => Ok(RelationType::Extends),
            "contrasts_with" => Ok(RelationType::ContrastsWith),
            "part_of" => Ok(RelationType::PartOf),
            "generalizes" => Ok(RelationType::Generalizes),
            "instantiates" => Ok(RelationType::Instantiates),
            "answers" => Ok(RelationType::Answers),
            "bridges_vault" => Ok(RelationType::BridgesVault),
            "co_occurred_with" => Ok(RelationType::CoOccurredWith),
            "applied_in" => Ok(RelationType::AppliedIn),
            "sourced_from" => Ok(RelationType::SourcedFrom),
            "authored_by" => Ok(RelationType::AuthoredBy),
            other => Err(format!("Unknown relation_type: {other}")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleState {
    Radar,
    Frontier,
    Promoted,
    Archived,
    Suppressed,
}

impl LifecycleState {
    pub fn as_str(&self) -> &'static str {
        match self {
            LifecycleState::Radar => "radar",
            LifecycleState::Frontier => "frontier",
            LifecycleState::Promoted => "promoted",
            LifecycleState::Archived => "archived",
            LifecycleState::Suppressed => "suppressed",
        }
    }
}

impl FromStr for LifecycleState {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_lowercase().as_str() {
            "radar" => Ok(LifecycleState::Radar),
            "frontier" => Ok(LifecycleState::Frontier),
            "promoted" => Ok(LifecycleState::Promoted),
            "archived" => Ok(LifecycleState::Archived),
            "suppressed" => Ok(LifecycleState::Suppressed),
            other => Err(format!("Unknown lifecycle_state: {other}")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MasteryState {
    Unseen,
    Encountered,
    Learning,
    Applied,
    Mastered,
    Fading,
}

impl MasteryState {
    pub fn as_str(&self) -> &'static str {
        match self {
            MasteryState::Unseen => "unseen",
            MasteryState::Encountered => "encountered",
            MasteryState::Learning => "learning",
            MasteryState::Applied => "applied",
            MasteryState::Mastered => "mastered",
            MasteryState::Fading => "fading",
        }
    }
}

impl FromStr for MasteryState {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_lowercase().as_str() {
            "unseen" => Ok(MasteryState::Unseen),
            "encountered" => Ok(MasteryState::Encountered),
            "learning" => Ok(MasteryState::Learning),
            "applied" => Ok(MasteryState::Applied),
            "mastered" => Ok(MasteryState::Mastered),
            "fading" => Ok(MasteryState::Fading),
            other => Err(format!("Unknown mastery_state: {other}")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnrichmentStatus {
    None,
    Queued,
    LocalOnly,
    Enriched,
    Failed,
}

impl EnrichmentStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            EnrichmentStatus::None => "none",
            EnrichmentStatus::Queued => "queued",
            EnrichmentStatus::LocalOnly => "local_only",
            EnrichmentStatus::Enriched => "enriched",
            EnrichmentStatus::Failed => "failed",
        }
    }
}

impl FromStr for EnrichmentStatus {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_lowercase().as_str() {
            "none" => Ok(EnrichmentStatus::None),
            "queued" => Ok(EnrichmentStatus::Queued),
            "local_only" => Ok(EnrichmentStatus::LocalOnly),
            "enriched" => Ok(EnrichmentStatus::Enriched),
            "failed" => Ok(EnrichmentStatus::Failed),
            other => Err(format!("Unknown enrichment_status: {other}")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeProvenance {
    Telemetry,
    MlxLocal,
    FrontierAi,
    ObsidianHuman,
    GroundedSearch,
}

impl EdgeProvenance {
    pub fn as_str(&self) -> &'static str {
        match self {
            EdgeProvenance::Telemetry => "telemetry",
            EdgeProvenance::MlxLocal => "mlx_local",
            EdgeProvenance::FrontierAi => "frontier_ai",
            EdgeProvenance::ObsidianHuman => "obsidian_human",
            EdgeProvenance::GroundedSearch => "grounded_search",
        }
    }
}

impl FromStr for EdgeProvenance {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_lowercase().as_str() {
            "telemetry" => Ok(EdgeProvenance::Telemetry),
            "mlx_local" => Ok(EdgeProvenance::MlxLocal),
            "frontier_ai" => Ok(EdgeProvenance::FrontierAi),
            "obsidian_human" => Ok(EdgeProvenance::ObsidianHuman),
            "grounded_search" => Ok(EdgeProvenance::GroundedSearch),
            other => Err(format!("Unknown provenance: {other}")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttentionRole {
    Focused,
    CoActive,
    Background,
}

impl AttentionRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            AttentionRole::Focused => "focused",
            AttentionRole::CoActive => "co_active",
            AttentionRole::Background => "background",
        }
    }
}

impl FromStr for AttentionRole {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_lowercase().as_str() {
            "focused" => Ok(AttentionRole::Focused),
            "co_active" => Ok(AttentionRole::CoActive),
            "background" => Ok(AttentionRole::Background),
            other => Err(format!("Unknown attention_role: {other}")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureTier {
    AxTree,
    VisionOcr,
    ObsidianSync,
    ManualHud,
}

impl CaptureTier {
    pub fn as_str(&self) -> &'static str {
        match self {
            CaptureTier::AxTree => "ax_tree",
            CaptureTier::VisionOcr => "vision_ocr",
            CaptureTier::ObsidianSync => "obsidian_sync",
            CaptureTier::ManualHud => "manual_hud",
        }
    }
}

impl FromStr for CaptureTier {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_lowercase().as_str() {
            "ax_tree" => Ok(CaptureTier::AxTree),
            "vision_ocr" => Ok(CaptureTier::VisionOcr),
            "obsidian_sync" => Ok(CaptureTier::ObsidianSync),
            "manual_hud" => Ok(CaptureTier::ManualHud),
            other => Err(format!("Unknown capture_tier: {other}")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadingRung {
    Intuition5m,
    CanonicalSource,
    HandsOnCode,
}

impl ReadingRung {
    pub fn as_str(&self) -> &'static str {
        match self {
            ReadingRung::Intuition5m => "intuition_5m",
            ReadingRung::CanonicalSource => "canonical_source",
            ReadingRung::HandsOnCode => "hands_on_code",
        }
    }

    pub fn display_label(&self) -> &'static str {
        match self {
            ReadingRung::Intuition5m => "5-Min Intuition",
            ReadingRung::CanonicalSource => "Canonical Source",
            ReadingRung::HandsOnCode => "Hands-On / Code",
        }
    }
}

impl FromStr for ReadingRung {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_lowercase().as_str() {
            "intuition_5m" => Ok(ReadingRung::Intuition5m),
            "canonical_source" => Ok(ReadingRung::CanonicalSource),
            "hands_on_code" => Ok(ReadingRung::HandsOnCode),
            other => Err(format!("Unknown reading rung: {other}")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StrictnessProfile {
    Exploratory,
    Balanced,
    Strict,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoutingDecision {
    Drop,
    ShadowRadar,
    DailyFrontier,
    AutoPromoteVault,
    SilentVaultBacklink,
}

// ============================================================================
// CANONICAL DATABASE & API RECORD STRUCTS
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeRecord {
    pub node_id: String,
    pub canonical_key: String,
    pub display_name: String,
    pub node_type: NodeType,
    pub domain_tag: Option<String>,
    pub sense_disambig: Option<String>,
    pub summary_short: Option<String>,
    pub vault_bridge_md: Option<String>,
    pub lifecycle_state: LifecycleState,
    pub mastery_state: MasteryState,
    pub pig_score: f64,
    pub zipf_rarity: f64,
    pub vault_distance: f64,
    pub mastery_stability: f64,
    pub mastery_score: f64,
    pub sighting_count: i64,
    pub distinct_apps_count: i64,
    pub total_dwell_sec: i64,
    pub vault_rel_path: Option<String>,
    pub human_zone_hash: Option<String>,
    pub managed_zone_hash: Option<String>,
    pub last_vault_sync_at: Option<i64>,
    pub enrichment_status: EnrichmentStatus,
    pub enriched_at: Option<i64>,
    pub first_seen_at: i64,
    pub last_seen_at: i64,
    pub last_reviewed_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeAliasRecord {
    pub alias_id: String,
    pub node_id: String,
    pub alias_norm: String,
    pub alias_display: String,
    pub source: String,
    pub confidence: f64,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EdgeRecord {
    pub edge_id: String,
    pub source_node_id: String,
    pub target_node_id: String,
    pub relation_type: RelationType,
    pub weight: f64,
    pub confidence: f64,
    pub provenance: EdgeProvenance,
    pub rationale: Option<String>,
    pub co_occurrence_count: i64,
    pub first_seen_at: i64,
    pub last_seen_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkSessionRecord {
    pub session_id: String,
    pub inferred_topic: Option<String>,
    pub primary_project_id: Option<String>,
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub total_active_sec: i64,
    pub canvas_rel_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObservationRecord {
    pub obs_id: String,
    pub node_id: String,
    pub session_id: String,
    pub app_bundle_id: String,
    pub app_name: String,
    pub window_title_redacted: String,
    pub source_locator: Option<String>,
    pub capture_tier: CaptureTier,
    pub attention_role: AttentionRole,
    pub dwell_sec: i64,
    pub switch_count: i64,
    pub was_highlighted: bool,
    pub context_sentence: Option<String>,
    pub observed_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadingItemRecord {
    pub item_id: String,
    pub node_id: String,
    pub rung: ReadingRung,
    pub title: String,
    pub venue: String,
    pub url: String,
    pub why_relevant: String,
    pub verification_status: String,
    pub http_status: Option<i64>,
    pub verified_at: Option<i64>,
    pub user_read_state: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEntryRecord {
    pub audit_id: String,
    pub provider: String,
    pub model_name: Option<String>,
    pub node_id: Option<String>,
    pub payload_json: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub estimated_cost_usd: f64,
    pub sent_at: i64,
}

// ============================================================================
// PIPELINE INPUT / OUTPUT DTOs
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowSnapshot {
    pub bundle_id: String,
    pub app_name: String,
    pub window_title: String,
    pub source_locator: Option<String>,
    pub role: AttentionRole,
    pub capture_tier: CaptureTier,
    pub dwell_sec: u32,
    pub switch_count: u32,
    pub is_private_window: bool,
    pub selected_text: Option<String>,
    pub viewport_text: String,
    pub observed_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CandidateSpan {
    pub phrase: String,
    pub normalized: String,
    pub zipf_rarity: f64,
    pub context_sentence: String,
    pub was_highlighted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IngestOutcome {
    pub blocked_reason: Option<String>,
    pub active_session_id: String,
    pub raw_token_count: usize,
    pub stage1_candidate_spans: Vec<CandidateSpan>,
    pub promoted_or_updated: Vec<ScoredConcept>,
    pub suppressed_mastered_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractedRelation {
    pub target_name: String,
    pub relation_type: RelationType,
    pub confidence: f64,
    pub rationale: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractedConcept {
    pub canonical_name: String,
    pub aliases: Vec<String>,
    pub node_type: NodeType,
    pub domain_tag: Option<String>,
    pub sense_disambig: Option<String>,
    pub context_sentence: String,
    pub semantic_specificity: f64,
    pub relations: Vec<ExtractedRelation>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MlxConceptExtraction {
    pub session_id: String,
    pub session_topic: String,
    pub app_bundle_id: String,
    pub app_name: String,
    pub window_title_redacted: String,
    pub source_locator: Option<String>,
    pub dwell_sec: u32,
    pub switch_count: u32,
    pub was_highlighted: bool,
    pub concepts: Vec<ExtractedConcept>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PigFeatures {
    pub rarity: f64,
    pub vault_distance: f64,
    pub attention: f64,
    pub cross_window: f64,
    pub friction_bonus: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoredConcept {
    pub node_id: String,
    pub display_name: String,
    pub pig_score: f64,
    pub features: PigFeatures,
    pub decision: RoutingDecision,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphNeighborhood {
    pub center: NodeRecord,
    pub neighbors: Vec<NodeRecord>,
    pub edges: Vec<EdgeRecord>,
    pub reading_items: Vec<ReadingItemRecord>,
    pub recent_observations: Vec<ObservationRecord>,
    pub aliases: Vec<NodeAliasRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BridgeOpportunity {
    pub node: NodeRecord,
    pub betweenness_score: f64,
    pub connected_clusters: Vec<String>,
    pub bridge_rationale: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KnowledgeDebtItem {
    pub node: NodeRecord,
    pub debt_score: f64,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchFilters {
    pub node_type: Option<NodeType>,
    pub lifecycle_state: Option<LifecycleState>,
    pub mastery_state: Option<MasteryState>,
    pub domain_tag: Option<String>,
    pub limit: Option<usize>,
}

impl Default for SearchFilters {
    fn default() -> Self {
        Self {
            node_type: None,
            lifecycle_state: None,
            mastery_state: None,
            domain_tag: None,
            limit: Some(25),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultSyncStats {
    pub scanned_files: usize,
    pub indexed_nodes: usize,
    pub updated_nodes: usize,
    pub edges_synced: usize,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForgetStats {
    pub observations_deleted: usize,
    pub orphan_radar_deleted: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphStats {
    pub total_nodes: usize,
    pub promoted_nodes: usize,
    pub frontier_nodes: usize,
    pub radar_nodes: usize,
    pub mastered_nodes: usize,
    pub total_edges: usize,
    pub total_sessions: usize,
    pub total_observations: usize,
    pub monthly_spend_usd: f64,
    pub monthly_budget_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FullGraphSnapshot {
    pub stats: GraphStats,
    pub nodes: Vec<NodeRecord>,
    pub edges: Vec<EdgeRecord>,
    pub sessions: Vec<WorkSessionRecord>,
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn normalize_term(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_space = true;
    for ch in raw.chars() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
            prev_space = false;
        } else if (ch.is_whitespace() || ch == '-' || ch == '_' || ch == '/') && !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    out.trim().to_string()
}

pub fn make_canonical_key(node_type: NodeType, display_name: &str) -> String {
    let slug = normalize_term(display_name).replace(' ', "-");
    format!("{}::{}", node_type.as_str(), slug)
}
