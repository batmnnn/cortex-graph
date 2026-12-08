export interface Concept {
  id: number;
  name: string;
  slug: string;
  summary: string;
  rarity_score: number;
  sighting_count: number;
  ai_enriched: boolean;
  first_seen_at: string;
  last_seen_at: string;
}

export interface ConceptLink {
  source_id: number;
  target_id: number;
  relation: string;
  weight: number;
}

export interface Sighting {
  id: number;
  concept_id: number;
  app_name: string;
  window_title: string;
  snippet: string;
  seen_at: string;
}

export interface ReadingLink {
  id: number;
  concept_id: number;
  title: string;
  url: string;
  note: string;
}

export interface GraphStats {
  total_concepts: number;
  total_links: number;
  total_sightings: number;
  enriched_concepts: number;
}

export interface GraphSnapshot {
  stats: GraphStats;
  concepts: Concept[];
  links: ConceptLink[];
}

export interface ConceptDetail {
  concept: Concept;
  neighbors: Concept[];
  sightings: Sighting[];
  reading_links: ReadingLink[];
  markdown: string;
}

export interface ExtractedTerm {
  name: string;
  slug: string;
  rarity_score: number;
  occurrences: number;
}

export interface CaptureRequest {
  app_name: string;
  window_title: string;
  text: string;
}

export interface CaptureResponse {
  blocked: boolean;
  blocked_rule: string | null;
  total_tokens: number;
  stopwords_removed: number;
  extracted_terms: ExtractedTerm[];
  saved_concepts: Concept[];
  links_created: number;
}

export interface VaultNote {
  concept_id: number;
  concept_name: string;
  file_name: string;
  rel_path: string;
  markdown: string;
}

export interface PrivacyState {
  blocked_rules: string[];
  recent_sightings: Sighting[];
}

export interface InstalledApp {
  name: string;
  path: string;
  enabled: boolean;
}

export interface CaptureAppsState {
  capture_mode: "allowlist" | "all" | string;
  installed_apps: InstalledApp[];
  allowed_apps: string[];
}

export interface EnrichResponse {
  detail: ConceptDetail;
  source: string;
}

export type AiProviderId = "groq" | "openrouter" | "openai";

export interface ProviderStatus {
  id: AiProviderId | string;
  label: string;
  has_key: boolean;
  key_preview: string | null;
  from_env: boolean;
  model: string;
  default_model: string;
  suggested_models: string[];
}

export interface AiSettings {
  enabled: boolean;
  provider: AiProviderId | string;
  active_ready: boolean;
  providers: ProviderStatus[];
}

export interface UpdateAiSettingsRequest {
  enabled?: boolean;
  provider?: AiProviderId | string;
  model?: string;
  api_key?: string;
  clear_key?: boolean;
}

export interface AiTestResponse {
  ok: boolean;
  provider: string;
  model: string;
  latency_ms: number;
  message: string;
}

export interface SessionConceptRef {
  id: number;
  name: string;
  rarity_score: number;
}

export interface SessionEvent {
  id: number;
  timestamp: string;
  kind: "captured" | "blocked" | "skipped" | "started" | "stopped" | string;
  app_name: string;
  window_title: string;
  source_url: string | null;
  concepts: SessionConceptRef[];
  links_created: number;
  detail: string;
}

export interface SessionSnapshot {
  active: boolean;
  watcher_managed: boolean;
  watcher_pid: number | null;
  watcher_available: boolean;
  watcher_error: string | null;
  started_at: string | null;
  stopped_at: string | null;
  elapsed_seconds: number;
  captures_count: number;
  concepts_count: number;
  links_count: number;
  blocked_count: number;
  last_app: string | null;
  last_window: string | null;
  session_concepts: SessionConceptRef[];
  events: SessionEvent[];
}
