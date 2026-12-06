/**
 * Local Cortex OS client.
 *
 * Auto mode tries the loopback HTTP API first (`http://127.0.0.1:14780/api/...`)
 * and, only when that connection never reaches a live server, the Unix socket
 * at `~/.cortex/cortex.sock` speaking JSON-RPC 2.0. Mutations are not retried
 * after a timeout or a 5xx, so a half-applied write is not sent twice.
 */

import * as http from "http";
import * as net from "net";
import * as os from "os";
import * as path from "path";
import type {
  EdgeRecord,
  FrontierBriefing,
  GraphNeighborhood,
  KnowledgeDebtItem,
  LearningPathResult,
  NeighborhoodSnapshot,
  NodeAliasRecord,
  NodeRecord,
  ObservationRecord,
  ReadingItemRecord,
  SessionPulse,
  SessionWindow,
  VaultSyncStats,
} from "./types";

export const DEFAULT_HTTP_BASE = "http://127.0.0.1:14780";
export const DEFAULT_SOCKET_PATH = "~/.cortex/cortex.sock";
export const DEFAULT_TIMEOUT_MS = 1200;

export type CortexTransport = "auto" | "http" | "uds";

export interface CortexClientOptions {
  httpBaseUrl: string;
  socketPath: string;
  timeoutMs: number;
  transport: CortexTransport;
}

const HTTP_PATHS: Record<string, string> = {
  "kgb.node.byVaultPath": "/api/kgb/node/by-vault-path",
  "kgb.node.promote": "/api/kgb/node/promote",
  "kgb.node.markMastered": "/api/kgb/node/mark-mastered",
  "kgb.node.refreshSynthesis": "/api/kgb/node/refresh-synthesis",
  "kgb.graph.learningPath": "/api/kgb/graph/learning-path",
  "kgb.session.current": "/api/kgb/session/current",
  "kgb.search": "/api/kgb/search",
  "kgb.vault.sync": "/api/kgb/vault/sync",
  "kgb.frontier.today": "/api/kgb/frontier/today",
};

const CONNECT_CODES = new Set([
  "ECONNREFUSED",
  "ENOENT",
  "ENOTFOUND",
  "EAI_AGAIN",
  "EHOSTUNREACH",
  "EACCES",
  "EPERM",
  "ECONNRESET",
  "EPIPE",
  "ENETUNREACH",
]);

const OFFLINE_BACKOFF_MS = 10_000;

export class CortexOfflineError extends Error {
  readonly offline = true;

  constructor(message = "Cortex OS is offline. The vault stays fully usable.") {
    super(message);
    this.name = "CortexOfflineError";
  }
}

export class CortexRpcError extends Error {
  constructor(
    message: string,
    readonly rpcCode?: number,
    readonly status?: number,
  ) {
    super(message);
    this.name = "CortexRpcError";
  }
}

class TransportError extends Error {
  readonly transport = true;

  constructor(
    message: string,
    readonly code: string | null,
    readonly timeout = false,
  ) {
    super(message);
    this.name = "TransportError";
  }
}

interface CallOptions {
  mutate?: boolean;
  force?: boolean;
}

export function clampTimeout(value: number): number {
  if (!Number.isFinite(value)) return DEFAULT_TIMEOUT_MS;
  return Math.min(30_000, Math.max(250, Math.round(value)));
}

export class CortexClient {
  private httpBaseUrl: string;
  private socketPath: string;
  private timeoutMs: number;
  private transport: CortexTransport;
  private nextId = 1;
  private offlineUntil = 0;

  lastTransport: "http" | "uds" | null = null;
  lastErrorDetail: string | null = null;

  constructor(options: CortexClientOptions) {
    this.httpBaseUrl = options.httpBaseUrl;
    this.socketPath = options.socketPath;
    this.timeoutMs = clampTimeout(options.timeoutMs);
    this.transport = options.transport;
  }

  update(options: CortexClientOptions): void {
    this.httpBaseUrl = options.httpBaseUrl;
    this.socketPath = options.socketPath;
    this.timeoutMs = clampTimeout(options.timeoutMs);
    this.transport = options.transport;
    this.offlineUntil = 0;
    this.lastErrorDetail = null;
  }

  get httpBase(): string {
    return this.httpBaseUrl.trim() || DEFAULT_HTTP_BASE;
  }

  get socketDisplay(): string {
    return this.socketPath.trim() || DEFAULT_SOCKET_PATH;
  }

  async neighborhoodByVaultPath(relPath: string, force = false): Promise<NeighborhoodSnapshot> {
    const payload = await this.call<unknown>(
      "kgb.node.byVaultPath",
      { rel_path: relPath },
      { force },
    );
    const neighborhood = normalizeNeighborhood(payload);
    const halfLife = readFinite(payload, "mastery_half_life_days") ?? neighborhood.center.mastery_stability;
    return {
      neighborhood,
      halfLifeDays: halfLife,
      structuralHoleScore: readFinite(payload, "structural_hole_score"),
      transport: this.lastTransport ?? "http",
    };
  }

  async markMastered(nodeId: string): Promise<void> {
    await this.call("kgb.node.markMastered", { node_id: nodeId }, { mutate: true, force: true });
  }

  async refreshSynthesis(nodeId: string): Promise<void> {
    await this.call("kgb.node.refreshSynthesis", { node_id: nodeId }, { mutate: true, force: true });
  }

  async promote(nodeId: string): Promise<string> {
    const result = await this.call<unknown>(
      "kgb.node.promote",
      { node_id: nodeId, trigger_enrichment: true },
      { mutate: true, force: true },
    );
    if (typeof result === "string") return result;
    const record = asRecord(result);
    const rel = record?.vault_rel_path ?? record?.path;
    return typeof rel === "string" ? rel : "";
  }

  async learningPath(input: {
    target: string;
    nodeId?: string | null;
    exportCanvas?: boolean;
  }): Promise<LearningPathResult> {
    const params: Record<string, unknown> = { target: input.target };
    if (input.nodeId) params.node_id = input.nodeId;
    if (input.exportCanvas) params.export_canvas = true;
    const payload = await this.call<unknown>("kgb.graph.learningPath", params, {
      mutate: Boolean(input.exportCanvas),
      force: true,
    });
    return normalizeLearningPath(input.target, payload);
  }

  async currentSession(): Promise<SessionPulse> {
    const payload = await this.call<unknown>("kgb.session.current", {}, { force: true });
    return normalizeSession(payload);
  }

  async search(query: string, limit = 25): Promise<NodeRecord[]> {
    const payload = await this.call<unknown>("kgb.search", { query, limit }, { force: true });
    return normalizeNodeList(payload);
  }

  async syncVault(): Promise<VaultSyncStats> {
    const payload = await this.call<unknown>("kgb.vault.sync", {}, { mutate: true, force: true });
    return normalizeSyncStats(payload);
  }

  async frontierToday(): Promise<FrontierBriefing> {
    const payload = await this.call<unknown>("kgb.frontier.today", {}, { force: true });
    return normalizeFrontier(payload);
  }

  private async call<T>(method: string, params: unknown, options: CallOptions = {}): Promise<T> {
    if (!options.force && Date.now() < this.offlineUntil) {
      throw new CortexOfflineError();
    }
    const order = this.transportOrder();
    let lastError: unknown;
    for (let index = 0; index < order.length; index += 1) {
      const transport = order[index];
      if (!transport) continue;
      try {
        const value = await this.dispatch(transport, method, params);
        this.lastTransport = transport;
        this.offlineUntil = 0;
        this.lastErrorDetail = null;
        return value as T;
      } catch (error) {
        lastError = error;
        const another = index < order.length - 1;
        if (!another || !canFailover(error, Boolean(options.mutate))) break;
      }
    }
    if (lastError instanceof CortexRpcError) throw lastError;
    this.offlineUntil = Date.now() + OFFLINE_BACKOFF_MS;
    this.lastErrorDetail = lastError instanceof Error ? lastError.message : "unreachable";
    throw new CortexOfflineError();
  }

  private transportOrder(): Array<"http" | "uds"> {
    if (this.transport === "http") return ["http"];
    if (this.transport === "uds") return ["uds"];
    return ["http", "uds"];
  }

  private async dispatch(transport: "http" | "uds", method: string, params: unknown): Promise<unknown> {
    if (transport === "http") return this.dispatchHttp(method, params);
    return this.dispatchSocket(method, params);
  }

  private async dispatchHttp(method: string, params: unknown): Promise<unknown> {
    const route = HTTP_PATHS[method];
    if (!route) throw new CortexRpcError(`Unknown Cortex method: ${method}`);
    let origin: URL;
    try {
      origin = loopbackOrigin(this.httpBase);
    } catch (error) {
      const message = error instanceof Error ? error.message : "Invalid Cortex server URL.";
      throw new TransportError(message, "EINVAL");
    }
    const body = JSON.stringify(params ?? {});
    const response = await httpRequest(origin, route, body, this.timeoutMs);
    if (response.status === 0) {
      throw new TransportError("Cortex HTTP connection closed.", "ECONNRESET");
    }
    const parsed = parseJson(response.body);
    if (response.status >= 400) {
      throw new CortexRpcError(errorMessage(parsed) ?? `Cortex HTTP ${response.status}`, undefined, response.status);
    }
    return unwrapPayload(parsed, null);
  }

  private async dispatchSocket(method: string, params: unknown): Promise<unknown> {
    const socketPath = expandHome(this.socketDisplay);
    const id = this.nextId;
    this.nextId += 1;
    const request = JSON.stringify({
      jsonrpc: "2.0",
      id,
      method,
      params: params ?? {},
    });
    const body = await socketRequest(socketPath, request, this.timeoutMs);
    const parsed = parseJson(body);
    return unwrapPayload(parsed, id);
  }
}

function canFailover(error: unknown, mutate: boolean): boolean {
  if (!(error instanceof TransportError)) return false;
  if (error.timeout) return !mutate;
  return true;
}

function loopbackOrigin(input: string): URL {
  let url: URL;
  try {
    url = new URL(input.trim());
  } catch {
    throw new Error("Cortex server URL is not a valid address.");
  }
  if (url.protocol !== "http:") {
    throw new Error("Cortex HTTP must use http:// on localhost.");
  }
  const host = url.hostname.replace(/^\[|\]$/g, "");
  if (host !== "127.0.0.1" && host !== "localhost" && host !== "::1") {
    throw new Error("Cortex HTTP is limited to 127.0.0.1, localhost, or ::1.");
  }
  url.username = "";
  url.password = "";
  url.pathname = "";
  url.search = "";
  url.hash = "";
  return url;
}

function expandHome(socketPath: string): string {
  const trimmed = socketPath.trim();
  if (trimmed === "~") return os.homedir();
  if (trimmed.startsWith("~/")) return path.join(os.homedir(), trimmed.slice(2));
  return trimmed;
}

function httpRequest(origin: URL, route: string, body: string, timeoutMs: number): Promise<{ status: number; body: string }> {
  return new Promise((resolve, reject) => {
    const request = http.request(
      {
        protocol: origin.protocol,
        hostname: origin.hostname,
        port: origin.port || 80,
        path: route,
        method: "POST",
        agent: false,
        timeout: timeoutMs,
        headers: {
          "Content-Type": "application/json",
          Accept: "application/json",
          "Content-Length": Buffer.byteLength(body),
          "User-Agent": "cortex-os-obsidian/0.1.0",
        },
      },
      (response) => {
        const chunks: Buffer[] = [];
        response.on("data", (chunk: Buffer | string) => {
          chunks.push(typeof chunk === "string" ? Buffer.from(chunk) : chunk);
        });
        response.on("error", (error) => reject(toTransportError(error)));
        response.on("end", () => {
          resolve({
            status: response.statusCode ?? 0,
            body: Buffer.concat(chunks).toString("utf8"),
          });
        });
      },
    );
    request.on("timeout", () => {
      request.destroy(timeoutError(timeoutMs));
    });
    request.on("error", (error) => reject(toTransportError(error)));
    request.write(body);
    request.end();
  });
}

function socketRequest(socketPath: string, payload: string, timeoutMs: number): Promise<string> {
  return new Promise((resolve, reject) => {
    if (!socketPath || socketPath.includes("\0")) {
      reject(new TransportError("Unix socket path is empty.", "EINVAL"));
      return;
    }
    const socket = net.createConnection({ path: socketPath });
    const chunks: Buffer[] = [];
    let settled = false;
    const finish = (error?: Error, data?: string) => {
      if (settled) return;
      settled = true;
      socket.destroy();
      if (error) reject(error);
      else resolve(data ?? "");
    };
    socket.setTimeout(timeoutMs, () => finish(toTransportError(timeoutError(timeoutMs))));
    socket.on("connect", () => {
      socket.end(`${payload}\n`);
    });
    socket.on("data", (chunk: Buffer | string) => {
      chunks.push(typeof chunk === "string" ? Buffer.from(chunk) : chunk);
      const text = Buffer.concat(chunks).toString("utf8");
      if (completeJson(text) !== undefined) finish(undefined, text);
    });
    socket.on("end", () => finish(undefined, Buffer.concat(chunks).toString("utf8")));
    socket.on("error", (error) => finish(toTransportError(error)));
  });
}

function timeoutError(timeoutMs: number): NodeJS.ErrnoException {
  const error = new Error(`Timed out after ${timeoutMs}ms`) as NodeJS.ErrnoException;
  error.code = "ETIMEDOUT";
  return error;
}

function toTransportError(error: unknown): TransportError {
  if (error instanceof TransportError) return error;
  const nodeError = error as NodeJS.ErrnoException;
  const code = typeof nodeError?.code === "string" ? nodeError.code : null;
  const message = error instanceof Error ? error.message : "Cortex transport failed.";
  const timeout = code === "ETIMEDOUT" || /timed out/i.test(message);
  if (timeout) return new TransportError(message, code ?? "ETIMEDOUT", true);
  if (code && CONNECT_CODES.has(code)) return new TransportError(message, code, false);
  return new TransportError(message, code, false);
}

function parseJson(body: string): unknown {
  const trimmed = body.trim();
  if (!trimmed) return null;
  const direct = completeJson(trimmed);
  if (direct !== undefined) return direct;
  const line = trimmed.split(/\r?\n/).find((entry) => entry.trim().length > 0);
  if (!line) return null;
  const parsed = completeJson(line);
  if (parsed !== undefined) return parsed;
  throw new CortexRpcError("Cortex returned a response that is not JSON.");
}

function completeJson(text: string): unknown | undefined {
  const trimmed = text.trim();
  if (!trimmed) return undefined;
  try {
    return JSON.parse(trimmed) as unknown;
  } catch {
    return undefined;
  }
}

function unwrapPayload(parsed: unknown, requestId: number | null): unknown {
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return parsed;
  const obj = parsed as Record<string, unknown>;
  const isRpc = obj.jsonrpc === "2.0" || (obj.error != null && typeof obj.error === "object" && "id" in obj);
  if (isRpc) {
    if (requestId != null && obj.id != null && obj.id !== requestId) {
      throw new CortexRpcError("Cortex response id did not match the request.");
    }
    if (obj.error != null) {
      const err = asRecord(obj.error);
      const message = typeof err?.message === "string" ? err.message : errorMessage(parsed) ?? "Cortex RPC error";
      const code = typeof err?.code === "number" ? err.code : undefined;
      throw new CortexRpcError(message, code);
    }
    return obj.result ?? null;
  }
  if (typeof obj.error === "string" && !("center" in obj) && !("neighborhood" in obj) && !("nodes" in obj)) {
    throw new CortexRpcError(obj.error, undefined, 404);
  }
  return parsed;
}

function errorMessage(parsed: unknown): string | null {
  if (!parsed || typeof parsed !== "object") {
    return typeof parsed === "string" && parsed.trim() ? parsed.trim().slice(0, 240) : null;
  }
  const obj = parsed as Record<string, unknown>;
  if (typeof obj.message === "string") return obj.message;
  if (typeof obj.error === "string") return obj.error;
  const nested = asRecord(obj.error);
  if (typeof nested?.message === "string") return nested.message;
  return null;
}

export function normalizeNeighborhood(payload: unknown): GraphNeighborhood {
  const root = asRecord(payload);
  const source = asRecord(root?.neighborhood) ?? root;
  if (!source) throw new CortexRpcError("Cortex returned an empty neighborhood.");
  const center = asNodeRecord(source.center);
  if (!center) throw new CortexRpcError("This note isn't in the Knowledge Graph Base yet.", undefined, 404);
  return {
    center,
    neighbors: asNodeList(source.neighbors),
    edges: asArray(source.edges).map(asEdgeRecord).filter(isPresent),
    reading_items: asArray(source.reading_items ?? source.readingItems).map(asReadingItem).filter(isPresent),
    recent_observations: asArray(source.recent_observations ?? source.recentObservations ?? source.provenance)
      .map(asObservation)
      .filter(isPresent),
    aliases: asArray(source.aliases).map(asAlias).filter(isPresent),
  };
}

function normalizeLearningPath(target: string, payload: unknown): LearningPathResult {
  if (Array.isArray(payload)) {
    return { target, nodes: payload.map(asNodeRecord).filter(isPresent), canvas_rel_path: null };
  }
  const record = asRecord(payload);
  if (!record) return { target, nodes: [], canvas_rel_path: null };
  const nodes = asNodeList(record.nodes ?? record.ordered ?? record.path ?? record.chain);
  const canvas = record.canvas_rel_path ?? record.canvasRelPath ?? record.canvas_path;
  const named = record.target;
  return {
    target: typeof named === "string" && named.trim() ? named : target,
    nodes,
    canvas_rel_path: typeof canvas === "string" && canvas.trim() ? canvas : null,
  };
}

function normalizeFrontier(payload: unknown): FrontierBriefing {
  if (Array.isArray(payload)) {
    return {
      date: "",
      frontier: payload.map(asNodeRecord).filter(isPresent),
      knowledge_debt: [],
      note_rel_path: null,
      markdown: null,
    };
  }
  const record = asRecord(payload);
  if (!record) {
    return { date: "", frontier: [], knowledge_debt: [], note_rel_path: null, markdown: null };
  }
  const note = record.note_rel_path ?? record.noteRelPath ?? record.path;
  const markdown = record.markdown ?? record.body;
  return {
    date: typeof record.date === "string" ? record.date : "",
    frontier: asNodeList(record.frontier ?? record.nodes),
    knowledge_debt: asDebtList(record.knowledge_debt ?? record.knowledgeDebt ?? record.debt),
    note_rel_path: typeof note === "string" && note.trim() ? note : null,
    markdown: typeof markdown === "string" && markdown.trim() ? markdown : null,
  };
}

function normalizeSession(payload: unknown): SessionPulse {
  const record = asRecord(payload) ?? {};
  const windows = asArray(record.windows ?? record.active_windows ?? record.activeWindows).map(asWindow).filter(isPresent);
  return {
    session_id: typeof record.session_id === "string" ? record.session_id : null,
    inferred_topic: typeof record.inferred_topic === "string" ? record.inferred_topic : null,
    started_at: asNumberOrNull(record.started_at),
    windows,
    concepts: asNodeList(record.concepts ?? record.nodes),
  };
}

function normalizeSyncStats(payload: unknown): VaultSyncStats {
  const record = asRecord(payload) ?? {};
  return {
    scanned_files: asNumber(record.scanned_files),
    indexed_nodes: asNumber(record.indexed_nodes),
    updated_nodes: asNumber(record.updated_nodes),
    edges_synced: asNumber(record.edges_synced),
    errors: asArray(record.errors).filter((entry): entry is string => typeof entry === "string"),
  };
}

function normalizeNodeList(payload: unknown): NodeRecord[] {
  if (Array.isArray(payload)) return payload.map(asNodeRecord).filter(isPresent);
  const record = asRecord(payload);
  return asNodeList(record?.nodes ?? record?.results ?? record?.hits);
}

function asNodeList(value: unknown): NodeRecord[] {
  return asArray(value).map(asNodeRecord).filter(isPresent);
}

function asDebtList(value: unknown): KnowledgeDebtItem[] {
  return asArray(value).map(asDebtItem).filter(isPresent);
}

function asDebtItem(value: unknown): KnowledgeDebtItem | null {
  const record = asRecord(value);
  if (!record) return null;
  if (record.node) {
    const node = asNodeRecord(record.node);
    if (!node) return null;
    return {
      node,
      debt_score: asNumber(record.debt_score ?? record.debtScore),
      reason: asString(record.reason),
    };
  }
  const node = asNodeRecord(value);
  if (!node) return null;
  return { node, debt_score: asNumber(record.debt_score), reason: asString(record.reason) };
}

function asNodeRecord(value: unknown): NodeRecord | null {
  const record = asRecord(value);
  if (!record || typeof record.node_id !== "string" || typeof record.display_name !== "string") return null;
  return {
    node_id: record.node_id,
    canonical_key: asString(record.canonical_key),
    display_name: record.display_name,
    node_type: asString(record.node_type, "concept") as NodeRecord["node_type"],
    domain_tag: asStringOrNull(record.domain_tag),
    sense_disambig: asStringOrNull(record.sense_disambig),
    summary_short: asStringOrNull(record.summary_short),
    vault_bridge_md: asStringOrNull(record.vault_bridge_md),
    lifecycle_state: asString(record.lifecycle_state, "radar") as NodeRecord["lifecycle_state"],
    mastery_state: asString(record.mastery_state, "unseen") as NodeRecord["mastery_state"],
    pig_score: asNumber(record.pig_score),
    zipf_rarity: asNumber(record.zipf_rarity, 0.5),
    vault_distance: asNumber(record.vault_distance, 1),
    mastery_stability: asNumber(record.mastery_stability, 7),
    mastery_score: asNumber(record.mastery_score),
    sighting_count: asNumber(record.sighting_count),
    distinct_apps_count: asNumber(record.distinct_apps_count),
    total_dwell_sec: asNumber(record.total_dwell_sec),
    vault_rel_path: asStringOrNull(record.vault_rel_path),
    human_zone_hash: asStringOrNull(record.human_zone_hash),
    managed_zone_hash: asStringOrNull(record.managed_zone_hash),
    last_vault_sync_at: asNumberOrNull(record.last_vault_sync_at),
    enrichment_status: asString(record.enrichment_status, "none") as NodeRecord["enrichment_status"],
    enriched_at: asNumberOrNull(record.enriched_at),
    first_seen_at: asNumber(record.first_seen_at),
    last_seen_at: asNumber(record.last_seen_at),
    last_reviewed_at: asNumberOrNull(record.last_reviewed_at),
    created_at: asNumber(record.created_at),
    updated_at: asNumber(record.updated_at),
  };
}

function asEdgeRecord(value: unknown): EdgeRecord | null {
  const record = asRecord(value);
  if (!record || typeof record.edge_id !== "string") return null;
  if (typeof record.source_node_id !== "string" || typeof record.target_node_id !== "string") return null;
  if (typeof record.relation_type !== "string") return null;
  return {
    edge_id: record.edge_id,
    source_node_id: record.source_node_id,
    target_node_id: record.target_node_id,
    relation_type: record.relation_type as EdgeRecord["relation_type"],
    weight: asNumber(record.weight, 1),
    confidence: asNumber(record.confidence, 0.8),
    provenance: asString(record.provenance, "telemetry") as EdgeRecord["provenance"],
    rationale: asStringOrNull(record.rationale),
    co_occurrence_count: asNumber(record.co_occurrence_count, 1),
    first_seen_at: asNumber(record.first_seen_at),
    last_seen_at: asNumber(record.last_seen_at),
  };
}

function asReadingItem(value: unknown): ReadingItemRecord | null {
  const record = asRecord(value);
  if (!record || typeof record.item_id !== "string" || typeof record.title !== "string") return null;
  return {
    item_id: record.item_id,
    node_id: asString(record.node_id),
    rung: asString(record.rung, "intuition_5m") as ReadingItemRecord["rung"],
    title: record.title,
    venue: asString(record.venue),
    url: asString(record.url),
    why_relevant: asString(record.why_relevant),
    verification_status: asString(record.verification_status, "unverified"),
    http_status: asNumberOrNull(record.http_status),
    verified_at: asNumberOrNull(record.verified_at),
    user_read_state: asString(record.user_read_state, "unread"),
    created_at: asNumber(record.created_at),
  };
}

function asObservation(value: unknown): ObservationRecord | null {
  const record = asRecord(value);
  if (!record || typeof record.obs_id !== "string") return null;
  return {
    obs_id: record.obs_id,
    node_id: asString(record.node_id),
    session_id: asString(record.session_id),
    app_bundle_id: asString(record.app_bundle_id),
    app_name: asString(record.app_name, "Unknown"),
    window_title_redacted: asString(record.window_title_redacted),
    source_locator: asStringOrNull(record.source_locator),
    capture_tier: asString(record.capture_tier, "ax_tree") as ObservationRecord["capture_tier"],
    attention_role: asString(record.attention_role, "focused") as ObservationRecord["attention_role"],
    dwell_sec: asNumber(record.dwell_sec),
    switch_count: asNumber(record.switch_count),
    was_highlighted: asBool(record.was_highlighted),
    context_sentence: asStringOrNull(record.context_sentence),
    observed_at: asNumber(record.observed_at),
  };
}

function asAlias(value: unknown): NodeAliasRecord | null {
  const record = asRecord(value);
  if (!record || typeof record.alias_id !== "string") return null;
  return {
    alias_id: record.alias_id,
    node_id: asString(record.node_id),
    alias_norm: asString(record.alias_norm),
    alias_display: asString(record.alias_display),
    source: asString(record.source, "lexical"),
    confidence: asNumber(record.confidence, 1),
    created_at: asNumber(record.created_at),
  };
}

function asWindow(value: unknown): SessionWindow | null {
  const record = asRecord(value);
  if (!record) return null;
  const appName = asString(record.app_name);
  if (!appName) return null;
  return {
    app_bundle_id: asString(record.app_bundle_id),
    app_name: appName,
    window_title_redacted: asString(record.window_title_redacted),
    attention_role: asString(record.attention_role, "focused") as SessionWindow["attention_role"],
  };
}

function readFinite(payload: unknown, key: string): number | null {
  const root = asRecord(payload);
  if (!root) return null;
  const direct = finiteNumber(root[key]);
  if (direct != null) return direct;
  const nested = asRecord(root.neighborhood);
  if (!nested) return null;
  return finiteNumber(nested[key]);
}

function finiteNumber(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

function asRecord(value: unknown): Record<string, unknown> | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) return null;
  return value as Record<string, unknown>;
}

function asArray(value: unknown): unknown[] {
  return Array.isArray(value) ? value : [];
}

function asString(value: unknown, fallback = ""): string {
  return typeof value === "string" ? value : fallback;
}

function asStringOrNull(value: unknown): string | null {
  return typeof value === "string" && value.length > 0 ? value : null;
}

function asNumber(value: unknown, fallback = 0): number {
  if (typeof value === "number" && Number.isFinite(value)) return value;
  if (typeof value === "string" && value.trim() && Number.isFinite(Number(value))) return Number(value);
  return fallback;
}

function asNumberOrNull(value: unknown): number | null {
  if (value == null || value === "") return null;
  const numeric = asNumber(value, Number.NaN);
  return Number.isFinite(numeric) ? numeric : null;
}

function asBool(value: unknown): boolean {
  return value === true || value === 1 || value === "1" || value === "true";
}

function isPresent<T>(value: T | null): value is T {
  return value != null;
}
