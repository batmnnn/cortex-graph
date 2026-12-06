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

export const api = {
  graph: (signal?: AbortSignal) => request<FullGraphSnapshot>("/api/graph", { signal }),
  search: (q: string, signal?: AbortSignal) =>
    request<NodeRecord[]>(`/api/search?q=${encodeURIComponent(q)}`, { signal }),
  neighborhood: (id: string, signal?: AbortSignal) =>
    request<GraphNeighborhood>(nodePath(id), { signal }),
  markdown: (id: string, signal?: AbortSignal) =>
    request<NoteMarkdown>(nodePath(id, "/markdown"), { signal }),
  promote: (id: string) => request<PromoteResult>(nodePath(id, "/promote"), { method: "POST" }),
  master: (id: string) => request<OkResult>(nodePath(id, "/master"), { method: "POST" }),
  dismiss: (id: string) => request<OkResult>(nodePath(id, "/dismiss"), { method: "POST" }),
  learningPath: (id: string, signal?: AbortSignal) =>
    request<NodeRecord[]>(nodePath(id, "/learning-path"), { signal }),
  debt: (signal?: AbortSignal) => request<KnowledgeDebtItem[]>("/api/debt", { signal }),
  holes: (signal?: AbortSignal) => request<BridgeOpportunity[]>("/api/holes", { signal }),
  audit: (signal?: AbortSignal) => request<AuditEntryRecord[]>("/api/audit", { signal }),
  ingest: (body: WindowSnapshot) =>
    request<IngestOutcome>("/api/ingest", { method: "POST", body: JSON.stringify(body) }),
  syncVault: () => request<VaultSyncStats>("/api/vault/sync", { method: "POST" }),
  exportCanvas: (body: CanvasExportRequest) =>
    request<CanvasExport>("/api/canvas/export", { method: "POST", body: JSON.stringify(body) }),
  seed: () => request<SeedResult>("/api/demo/seed", { method: "POST" }),
  forget: (body: ForgetRequest) =>
    request<ForgetStats>("/api/forget", { method: "POST", body: JSON.stringify(body) }),
};
