import { sampleStore } from "./sampleStore";
import type {
  AiSettings,
  AiTestResponse,
  CaptureAppsState,
  CaptureRequest,
  CaptureResponse,
  ConceptDetail,
  EnrichResponse,
  GraphSnapshot,
  PrivacyState,
  SessionSnapshot,
  UpdateAiSettingsRequest,
  VaultNote,
} from "./types";

export type DataSource = "unknown" | "live" | "sample";
let source: DataSource = "unknown";

export function dataSource(): DataSource {
  return source;
}

class ApiError extends Error {
  status: number;
  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const headers = new Headers(init?.headers);
  headers.set("Accept", "application/json");
  if (init?.body && !headers.has("Content-Type")) {
    headers.set("Content-Type", "application/json");
  }
  const response = await fetch(path, { ...init, headers, cache: "no-store" });
  if (!response.ok) {
    const text = await response.text();
    throw new ApiError(response.status, text || `HTTP ${response.status}`);
  }
  return (await response.json()) as T;
}

async function liveOrSample<T>(path: string, init: RequestInit | undefined, fallback: () => T): Promise<T> {
  if (source === "sample") return fallback();
  try {
    const value = await request<T>(path, init);
    source = "live";
    return value;
  } catch (err) {
    if (source === "live") throw err;
    if (err instanceof ApiError && err.status !== 404 && err.status !== 502) throw err;
    source = "sample";
    return fallback();
  }
}

export const api = {
  graph: () => liveOrSample<GraphSnapshot>("/api/graph", undefined, () => sampleStore.graph()),

  conceptDetail: (id: number) =>
    liveOrSample<ConceptDetail>(`/api/concepts/${id}`, undefined, () => sampleStore.conceptDetail(id)),

  deleteConcept: (id: number) =>
    liveOrSample<{ ok: boolean }>(`/api/concepts/${id}`, { method: "DELETE" }, () => sampleStore.deleteConcept(id)),

  upsertLink: (source_id: number, target_id: number, relation = "related") =>
    liveOrSample<GraphSnapshot>(
      "/api/links",
      { method: "POST", body: JSON.stringify({ source_id, target_id, relation }) },
      () => sampleStore.upsertLink(source_id, target_id, relation),
    ),

  deleteLink: (source_id: number, target_id: number) =>
    liveOrSample<GraphSnapshot>(`/api/links/${source_id}/${target_id}`, { method: "DELETE" }, () =>
      sampleStore.deleteLink(source_id, target_id),
    ),

  capture: (body: CaptureRequest) =>
    liveOrSample<CaptureResponse>("/api/capture", { method: "POST", body: JSON.stringify(body) }, () =>
      sampleStore.capture(body),
    ),

  enrich: (id: number) =>
    liveOrSample<EnrichResponse>(`/api/concepts/${id}/enrich`, { method: "POST" }, () => sampleStore.enrich(id)),

  vault: () => liveOrSample<VaultNote[]>("/api/vault", undefined, () => sampleStore.vault()),

  privacy: () => liveOrSample<PrivacyState>("/api/privacy", undefined, () => sampleStore.privacy()),

  addPrivacyRule: (pattern: string) =>
    liveOrSample<string[]>("/api/privacy", { method: "POST", body: JSON.stringify({ pattern }) }, () =>
      sampleStore.addPrivacyRule(pattern),
    ),

  removePrivacyRule: (pattern: string) =>
    liveOrSample<string[]>(`/api/privacy/${encodeURIComponent(pattern)}`, { method: "DELETE" }, () =>
      sampleStore.removePrivacyRule(pattern),
    ),

  captureApps: () => liveOrSample<CaptureAppsState>("/api/apps", undefined, () => sampleStore.captureApps()),

  updateCaptureApps: (body: { capture_mode?: "allowlist" | "all"; allowed_apps?: string[] }) =>
    liveOrSample<CaptureAppsState>("/api/apps", { method: "PUT", body: JSON.stringify(body) }, () =>
      sampleStore.updateCaptureApps(body),
    ),

  aiSettings: () => liveOrSample<AiSettings>("/api/ai/settings", undefined, () => sampleStore.aiSettings()),

  updateAiSettings: (body: UpdateAiSettingsRequest) =>
    liveOrSample<AiSettings>("/api/ai/settings", { method: "PUT", body: JSON.stringify(body) }, () =>
      sampleStore.updateAiSettings(body),
    ),

  testAiSettings: () =>
    liveOrSample<AiTestResponse>("/api/ai/test", { method: "POST" }, () => sampleStore.testAiSettings()),

  aiModels: () =>
    liveOrSample<string[]>("/api/ai/models", undefined, () => sampleStore.aiModels()),

  session: () => liveOrSample<SessionSnapshot>("/api/session", undefined, () => sampleStore.session()),

  startSession: () =>
    liveOrSample<SessionSnapshot>("/api/session/start", { method: "POST" }, () => sampleStore.startSession()),

  stopSession: () =>
    liveOrSample<SessionSnapshot>("/api/session/stop", { method: "POST" }, () => sampleStore.stopSession()),

  resetDemo: () => liveOrSample<GraphSnapshot>("/api/demo/reset", { method: "POST" }, () => sampleStore.reset()),
};
