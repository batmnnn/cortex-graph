import { sampleStore } from "./sampleStore";
import type {
  AuditEntryRecord,
  BridgeOpportunity,
  CanvasExport,
  CanvasExportRequest,
  ForgetRequest,
  ForgetStats,
  FullGraphSnapshot,
  GraphNeighborhood,
  IngestOutcome,
  KnowledgeDebtItem,
  NodeRecord,
  NoteMarkdown,
  OkResult,
  PromoteResult,
  SeedResult,
  VaultSyncStats,
  WindowSnapshot,
} from "./types";

const configured = import.meta.env.VITE_API_URL?.trim() ?? "";

export type DataSource = "unknown" | "live" | "sample";
let source: DataSource = "unknown";

export function dataSource(): DataSource {
  return source;
}

export const apiBaseLabel = configured
  ? configured.replace(/\/$/, "")
  : "/api → http://127.0.0.1:14780";

export function apiUrl(path: string): string {
  if (!configured) return path;
  return `${configured.replace(/\/$/, "")}${path}`;
}

export class ApiError extends Error {
  status: number;

  constructor(status: number, message: string) {
    super(message);
    this.name = "ApiError";
    this.status = status;
  }
}

export function errorMessage(err: unknown): string {
  if (err instanceof DOMException && err.name === "AbortError") return "Cancelled";
  if (err instanceof ApiError) return err.message;
  if (err instanceof TypeError) {
    return "cortex-server did not answer. Start it on port 14780.";
  }
  if (err instanceof Error && err.message) return err.message;
  return "Request failed";
}

function explainStatus(status: number, text: string): string {
  const trimmed = text.trim();
  if (!trimmed) return `HTTP ${status}`;
  try {
    const data = JSON.parse(trimmed) as { error?: unknown; message?: unknown };
    const msg = typeof data.error === "string" ? data.error : typeof data.message === "string" ? data.message : "";
    if (msg) return `${status} · ${msg}`;
  } catch {
    /* body is not JSON */
  }
  const short = trimmed.length > 280 ? `${trimmed.slice(0, 280)}…` : trimmed;
  return `${status} · ${short}`;
}

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const headers = new Headers(init?.headers);
  headers.set("Accept", "application/json");
  if (init?.body && !headers.has("Content-Type")) {
    headers.set("Content-Type", "application/json");
  }
  let response: Response;
  try {
    response = await fetch(apiUrl(path), {
      ...init,
      headers,
      cache: "no-store",
    });
  } catch (err) {
    if (err instanceof DOMException && err.name === "AbortError") throw err;
    throw new TypeError("cortex-server did not answer. Start it on port 14780.");
  }
  if (!response.ok) {
    const text = await response.text();
    throw new ApiError(response.status, explainStatus(response.status, text));
  }
  if (response.status === 204) return undefined as T;
  return (await response.json()) as T;
}

function nodePath(id: string, suffix = ""): string {
  return `/api/nodes/${encodeURIComponent(id)}${suffix}`;
}

async function liveOrSample<T>(path: string, init: RequestInit | undefined, sample: () => T, signal?: AbortSignal): Promise<T> {
  if (source === "sample") return sample();
  try {
    const value = await request<T>(path, { ...init, signal });
    source = "live";
    return value;
  } catch (err) {
    if (err instanceof DOMException && err.name === "AbortError") throw err;
    if (source === "live") throw err;
    if (err instanceof ApiError && err.status !== 404 && err.status !== 502) throw err;
    source = "sample";
    return sample();
  }
}

export const api = {
  graph: (signal?: AbortSignal) => liveOrSample<FullGraphSnapshot>("/api/graph", undefined, () => sampleStore.graph(), signal),
  search: (q: string, signal?: AbortSignal) =>
    liveOrSample<NodeRecord[]>(`/api/search?q=${encodeURIComponent(q)}`, undefined, () => sampleStore.search(q), signal),
  neighborhood: (id: string, signal?: AbortSignal) =>
    liveOrSample<GraphNeighborhood>(nodePath(id), undefined, () => sampleStore.neighborhood(id), signal),
  markdown: (id: string, signal?: AbortSignal) =>
    liveOrSample<NoteMarkdown>(nodePath(id, "/markdown"), undefined, () => sampleStore.markdown(id), signal),
  promote: (id: string) => liveOrSample<PromoteResult>(nodePath(id, "/promote"), { method: "POST" }, () => sampleStore.promote(id)),
  master: (id: string) => liveOrSample<OkResult>(nodePath(id, "/master"), { method: "POST" }, () => sampleStore.master(id)),
  dismiss: (id: string) => liveOrSample<OkResult>(nodePath(id, "/dismiss"), { method: "POST" }, () => sampleStore.dismiss(id)),
  learningPath: (id: string, signal?: AbortSignal) =>
    liveOrSample<NodeRecord[]>(nodePath(id, "/learning-path"), undefined, () => sampleStore.learningPath(id), signal),
  debt: (signal?: AbortSignal) => liveOrSample<KnowledgeDebtItem[]>("/api/debt", undefined, () => sampleStore.debt(), signal),
  holes: (signal?: AbortSignal) => liveOrSample<BridgeOpportunity[]>("/api/holes", undefined, () => sampleStore.holes(), signal),
  audit: (signal?: AbortSignal) => liveOrSample<AuditEntryRecord[]>("/api/audit", undefined, () => sampleStore.audit, signal),
  ingest: (body: WindowSnapshot) =>
    liveOrSample<IngestOutcome>("/api/ingest", { method: "POST", body: JSON.stringify(body) }, () => sampleStore.ingest(body)),
  syncVault: () => liveOrSample<VaultSyncStats>("/api/vault/sync", { method: "POST" }, () => sampleStore.sync()),
  exportCanvas: (body: CanvasExportRequest) =>
    liveOrSample<CanvasExport>("/api/canvas/export", { method: "POST", body: JSON.stringify(body) }, () =>
      sampleStore.canvas(body.target_node_id),
    ),
  seed: () => liveOrSample<SeedResult>("/api/demo/seed", { method: "POST" }, () => sampleStore.seed()),
  forget: (body: ForgetRequest) =>
    liveOrSample<ForgetStats>("/api/forget", { method: "POST", body: JSON.stringify(body) }, () => sampleStore.forget(body)),
};
