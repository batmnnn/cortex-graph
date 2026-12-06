import { ItemView, MarkdownView, TFile, WorkspaceLeaf } from "obsidian";
import { CortexOfflineError, CortexRpcError } from "./client";
import type { CortexOsPlugin } from "./main";
import { openNoteLink, openVaultFile } from "./navigate";
import {
  ALL_RELATIONS,
  CORTEX_VIEW_TYPE,
  READING_RUNGS,
  RUNG_LABELS,
  SYMMETRIC_RELATIONS,
  clamp01,
  isVerifiedReading,
  recallProbability,
  relationLabel,
  type EdgeRecord,
  type NeighborhoodSnapshot,
  type NodeRecord,
  type ReadingItemRecord,
} from "./types";

type Phase = "idle" | "loading" | "ready" | "offline" | "missing" | "error";

/**
 * Right sidebar inspector for the active note: mastery half-life, PIG,
 * typed edges, the verified 3-rung ladder, and the episodic provenance trail.
 */
export class CortexSidebarView extends ItemView {
  private readonly plugin: CortexOsPlugin;
  private pendingTimer: ReturnType<typeof globalThis.setTimeout> | null = null;
  private queuedFile: TFile | null = null;
  private queuedForce = false;
  private requestGen = 0;
  private currentFile: TFile | null = null;
  private snapshot: NeighborhoodSnapshot | null = null;
  private snapshotPath: string | null = null;
  private phase: Phase = "idle";
  private message = "";
  private updating = false;
  private busy = false;

  constructor(leaf: WorkspaceLeaf, plugin: CortexOsPlugin) {
    super(leaf);
    this.plugin = plugin;
    this.navigation = false;
  }

  public override getViewType(): string {
    return CORTEX_VIEW_TYPE;
  }

  public override getDisplayText(): string {
    return "Cortex OS";
  }

  public override getIcon(): string {
    return "brain";
  }

  public override async onOpen(): Promise<void> {
    this.addAction("refresh-cw", "Reload knowledge graph", () => {
      this.refresh(true);
    });
    this.scheduleShow(this.initialFile(), false);
  }

  public override async onClose(): Promise<void> {
    this.requestGen += 1;
    this.clearPending();
    this.contentEl.empty();
  }

  /** Active-leaf updates. Leaves that are not notes keep the current inspection. */
  onActiveLeafChanged(leaf: WorkspaceLeaf | null): void {
    if (!leaf || leaf.view.getViewType() === CORTEX_VIEW_TYPE) return;
    const file = fileOf(leaf);
    if (!file) return;
    this.scheduleShow(file, false);
  }

  onFileOpen(file: TFile | null): void {
    this.scheduleShow(file, false);
  }

  refresh(force = false): void {
    this.scheduleShow(this.currentFile ?? this.initialFile(), force);
  }

  inspectedFile(): TFile | null {
    return this.currentFile;
  }

  private scheduleShow(file: TFile | null, force: boolean): void {
    this.queuedFile = file;
    if (force) this.queuedForce = true;
    this.clearPending();
    this.pendingTimer = globalThis.setTimeout(() => {
      this.pendingTimer = null;
      const next = this.queuedFile;
      const nextForce = this.queuedForce;
      this.queuedForce = false;
      void this.loadFile(next, nextForce);
    }, force ? 0 : 80);
  }

  private clearPending(): void {
    if (this.pendingTimer !== null) {
      globalThis.clearTimeout(this.pendingTimer);
      this.pendingTimer = null;
    }
  }

  private async loadFile(file: TFile | null, force: boolean): Promise<void> {
    const gen = ++this.requestGen;
    this.currentFile = file;
    if (!file) {
      this.snapshot = null;
      this.snapshotPath = null;
      this.phase = "idle";
      this.message = "";
      this.updating = false;
      this.render();
      return;
    }

    const same = this.snapshot !== null && this.snapshotPath === file.path;
    if (!same) {
      this.updating = false;
      this.phase = "loading";
      this.snapshot = null;
      this.message = "";
      this.render();
    } else {
      this.updating = true;
      this.render();
    }

    try {
      const snapshot = await this.plugin.client.neighborhoodByVaultPath(file.path, force);
      if (gen !== this.requestGen) return;
      this.snapshot = snapshot;
      this.snapshotPath = file.path;
      this.phase = "ready";
      this.message = "";
    } catch (error) {
      if (gen !== this.requestGen) return;
      const detail = error instanceof Error ? error.message : "Could not load this note.";
      if (same && this.snapshot) {
        this.phase = "ready";
        this.message = detail;
      } else if (error instanceof CortexOfflineError) {
        this.phase = "offline";
        this.message = detail;
      } else if (isMissing(error)) {
        this.phase = "missing";
        this.message = "This note isn't in the Knowledge Graph Base yet.";
      } else {
        this.phase = "error";
        this.message = detail;
      }
    } finally {
      if (gen === this.requestGen) {
        this.updating = false;
        this.render();
      }
    }
  }

  private initialFile(): TFile | null {
    const active = this.app.workspace.getActiveFile();
    if (active) return active;
    for (const leaf of this.app.workspace.getLeavesOfType("markdown")) {
      const view = leaf.view;
      if (view instanceof MarkdownView && view.file) return view.file;
    }
    return null;
  }

  private render(): void {
    this.contentEl.empty();
    const root = this.contentEl.createDiv({ cls: "cortex-root" });
    this.renderStatus(root);
    if (this.phase === "loading") {
      root.createDiv({ cls: "cortex-empty", text: "Loading knowledge graph…" });
      return;
    }
    if (this.phase === "idle") {
      root.createDiv({ cls: "cortex-empty", text: "Open a note to inspect its knowledge graph." });
      return;
    }
    if (this.phase === "offline") {
      this.renderOffline(root);
      return;
    }
    if (this.phase === "missing") {
      this.renderMissing(root);
      return;
    }
    if (this.phase === "error") {
      root.createDiv({ cls: "cortex-empty", text: this.message || "Could not load this note." });
      this.renderReload(root);
      return;
    }
    if (this.snapshot) this.renderSnapshot(root, this.snapshot);
  }

  private renderStatus(root: HTMLElement): void {
    const head = root.createDiv({ cls: "cortex-head" });
    const transport = this.snapshot ? (this.snapshot.transport === "uds" ? "Unix socket" : "local HTTP") : null;
    const bits = [this.updating ? "Updating…" : "Cortex OS"];
    if (transport && this.phase === "ready") bits.push(transport);
    head.createDiv({ cls: "cortex-status", text: bits.join(" · ") });
    const reload = head.createEl("button", { text: "Reload", cls: "cortex-inline" });
    reload.type = "button";
    reload.disabled = this.busy;
    reload.addEventListener("click", () => this.refresh(true));
  }

  private renderOffline(root: HTMLElement): void {
    if (this.currentFile) root.createDiv({ cls: "cortex-title", text: this.currentFile.basename });
    const card = root.createDiv({ cls: "cortex-offline" });
    card.createDiv({ text: this.message || "Cortex OS is offline. This note stays fully usable." });
    card.createDiv({ cls: "cortex-endpoint", text: this.plugin.client.httpBase });
    card.createDiv({ cls: "cortex-endpoint", text: this.plugin.client.socketDisplay });
    if (this.plugin.client.lastErrorDetail) {
      card.createDiv({ cls: "cortex-meta", text: this.plugin.client.lastErrorDetail });
    }
    this.renderReload(root);
  }

  private renderMissing(root: HTMLElement): void {
    if (this.currentFile) root.createDiv({ cls: "cortex-title", text: this.currentFile.basename });
    root.createDiv({
      cls: "cortex-empty",
      text: "This note isn't in the Knowledge Graph Base yet. Sync the vault to index it.",
    });
    const actions = root.createDiv({ cls: "cortex-actions" });
    this.wire(actions, "Sync vault", false, () => this.plugin.syncVault());
  }

  private renderReload(root: HTMLElement): void {
    const actions = root.createDiv({ cls: "cortex-actions" });
    this.wire(actions, "Reload", false, async () => {
      this.refresh(true);
    });
  }

  private renderSnapshot(root: HTMLElement, snapshot: NeighborhoodSnapshot): void {
    const { neighborhood } = snapshot;
    const center = neighborhood.center;
    root.createDiv({ cls: "cortex-title", text: center.display_name });
    const meta = [labelize(center.node_type), center.lifecycle_state, center.mastery_state];
    if (center.domain_tag) meta.push(center.domain_tag);
    if (center.enrichment_status !== "none") meta.push(`synthesis ${labelize(center.enrichment_status)}`);
    root.createDiv({ cls: "cortex-meta", text: meta.join(" · ") });
    if (center.vault_rel_path) root.createDiv({ cls: "cortex-meta", text: center.vault_rel_path });
    if (neighborhood.aliases.length > 0) {
      const names = neighborhood.aliases.slice(0, 6).map((alias) => alias.alias_display).filter(Boolean);
      if (names.length > 0) root.createDiv({ cls: "cortex-meta", text: `Also known as ${names.join(", ")}` });
    }
    if (center.summary_short) root.createDiv({ cls: "cortex-summary", text: center.summary_short });
    if (this.message) root.createDiv({ cls: "cortex-meta", text: this.message });

    this.renderHalfLife(root, snapshot);
    this.renderPig(root, center);
    if (snapshot.structuralHoleScore != null) {
      const section = this.section(root, "Structural hole");
      section.createDiv({ cls: "cortex-value", text: snapshot.structuralHoleScore.toFixed(2) });
    }
    this.renderActions(root, center);
    this.renderEdges(root, snapshot);
    this.renderLadder(root, snapshot);
    this.renderProvenance(root, snapshot);
  }

  private renderHalfLife(root: HTMLElement, snapshot: NeighborhoodSnapshot): void {
    const center = snapshot.neighborhood.center;
    const section = this.section(root, "Mastery half-life");
    const stability = snapshot.halfLifeDays;
    section.createDiv({ cls: "cortex-value", text: formatDays(stability) });
    const anchor = center.last_reviewed_at ?? center.last_seen_at;
    const recall = anchor != null ? recallProbability(stability, anchor) : clamp01(center.mastery_score);
    this.meter(section, recall, "Recall remaining");
    section.createDiv({
      cls: "cortex-meta",
      text: `Recall ${formatPercent(recall)} · ${center.mastery_state} · ${reviewedLabel(center)}`,
    });
  }

  private renderPig(root: HTMLElement, center: NodeRecord): void {
    const section = this.section(root, "Personal information gain");
    section.createDiv({ cls: "cortex-value", text: center.pig_score.toFixed(2) });
    this.meter(section, clamp01(center.pig_score), "Personal information gain");
    const sightings = `${center.sighting_count} sighting${center.sighting_count === 1 ? "" : "s"}`;
    const apps = `${center.distinct_apps_count} app${center.distinct_apps_count === 1 ? "" : "s"}`;
    section.createDiv({
      cls: "cortex-meta",
      text: `Rarity ${center.zipf_rarity.toFixed(2)} · vault distance ${center.vault_distance.toFixed(2)} · ${sightings} · ${apps}`,
    });
  }

  private renderActions(root: HTMLElement, center: NodeRecord): void {
    const actions = root.createDiv({ cls: "cortex-actions" });
    this.wire(actions, "Mark Mastered", true, () => this.plugin.markNodeMastered(center.node_id, center.display_name));
    this.wire(actions, "Refresh Synthesis", false, () => this.plugin.refreshSynthesis(center.node_id));
    this.wire(actions, "Export Learning Path Canvas", false, () => this.plugin.generateLearningPathFor(center));
  }

  private renderEdges(root: HTMLElement, snapshot: NeighborhoodSnapshot): void {
    const section = this.section(root, "Typed edges");
    const { center, neighbors, edges } = snapshot.neighborhood;
    if (edges.length === 0) {
      section.createDiv({ cls: "cortex-meta", text: "No typed edges yet." });
      return;
    }
    const byId = new Map<string, NodeRecord>();
    byId.set(center.node_id, center);
    for (const neighbor of neighbors) byId.set(neighbor.node_id, neighbor);
    const present = new Set(edges.map((edge) => edge.relation_type));
    const order = ALL_RELATIONS.filter((relation) => present.has(relation));
    for (const relation of present) {
      if (!order.includes(relation)) order.push(relation);
    }
    for (const relation of order) {
      const groupEdges = edges.filter((edge) => edge.relation_type === relation);
      const group = section.createDiv({ cls: "cortex-edge-group" });
      group.createDiv({ cls: "cortex-group-label", text: `${relationLabel(relation)} · ${groupEdges.length}` });
      for (const edge of groupEdges) this.renderEdge(group, edge, center.node_id, byId);
    }
  }

  private renderEdge(group: HTMLElement, edge: EdgeRecord, centerId: string, byId: Map<string, NodeRecord>): void {
    const otherId = edge.source_node_id === centerId ? edge.target_node_id : edge.source_node_id;
    const other = byId.get(otherId) ?? null;
    const arrow = SYMMETRIC_RELATIONS.has(edge.relation_type)
      ? "↔"
      : edge.target_node_id === centerId
        ? "←"
        : "→";
    const label = `${arrow} ${other?.display_name ?? otherId}`;
    if (!other) {
      group.createDiv({ cls: "cortex-meta", text: label });
    } else {
      const button = group.createEl("button", { text: label, cls: "cortex-link" });
      button.type = "button";
      button.disabled = this.busy;
      button.addEventListener("click", () => {
        void this.openNeighbor(other);
      });
    }
    const detail = [edge.rationale, `${labelize(edge.provenance)} · ${edge.confidence.toFixed(2)}`].filter(Boolean).join(" · ");
    group.createDiv({ cls: "cortex-rationale", text: detail });
  }

  private async openNeighbor(node: NodeRecord): Promise<void> {
    if (node.vault_rel_path) {
      const file = this.app.vault.getAbstractFileByPath(node.vault_rel_path);
      if (file instanceof TFile) {
        await openVaultFile(this.app, file, this.currentFile?.path ?? null);
        return;
      }
    }
    await openNoteLink(this.app, node.display_name, this.currentFile?.path ?? "");
  }

  private renderLadder(root: HTMLElement, snapshot: NeighborhoodSnapshot): void {
    const section = this.section(root, "Verified reading ladder");
    const items = snapshot.neighborhood.reading_items;
    const withheld = items.filter((item) => !isVerifiedReading(item)).length;
    const knownRungs = new Set<string>(READING_RUNGS);
    READING_RUNGS.forEach((rung, index) => {
      const matches = items.filter((item) => item.rung === rung && isVerifiedReading(item));
      const row = section.createDiv({ cls: "cortex-rung" });
      row.createDiv({ cls: "cortex-label", text: `${index + 1} · ${RUNG_LABELS[rung]}` });
      if (matches.length === 0) {
        row.createDiv({ cls: "cortex-meta", text: "No verified source yet." });
        return;
      }
      for (const item of matches) this.renderReading(row, item);
    });
    const extras = items.filter((item) => isVerifiedReading(item) && !knownRungs.has(item.rung));
    for (const item of extras) {
      const row = section.createDiv({ cls: "cortex-rung" });
      row.createDiv({ cls: "cortex-label", text: labelize(item.rung) });
      this.renderReading(row, item);
    }
    if (withheld > 0) {
      section.createDiv({
        cls: "cortex-meta",
        text: withheld === 1 ? "1 unverified link is withheld." : `${withheld} unverified links are withheld.`,
      });
    }
  }

  private renderReading(row: HTMLElement, item: ReadingItemRecord): void {
    const href = safeHttpUrl(item.url);
    if (href) {
      const anchor = row.createEl("a", { text: item.title, href });
      anchor.rel = "noopener noreferrer";
      anchor.addEventListener("click", (event) => {
        event.preventDefault();
        window.open(href, "_blank", "noopener,noreferrer");
      });
    } else {
      row.createDiv({ text: item.title });
    }
    const bits = [item.venue, item.user_read_state !== "unread" ? item.user_read_state : ""].filter(Boolean);
    if (bits.length > 0) row.createDiv({ cls: "cortex-meta", text: bits.join(" · ") });
    if (item.why_relevant) row.createDiv({ cls: "cortex-rationale", text: item.why_relevant });
  }

  private renderProvenance(root: HTMLElement, snapshot: NeighborhoodSnapshot): void {
    const section = this.section(root, "Episodic provenance");
    const observations = [...snapshot.neighborhood.recent_observations].sort((a, b) => b.observed_at - a.observed_at);
    if (observations.length === 0) {
      section.createDiv({ cls: "cortex-meta", text: "No sightings recorded for this note." });
      return;
    }
    const visible = observations.slice(0, 12);
    for (const observation of visible) {
      const row = section.createDiv({ cls: "cortex-row" });
      const bits = [
        formatWhen(observation.observed_at),
        observation.app_name || "Unknown app",
        formatDwell(observation.dwell_sec),
      ];
      if (observation.was_highlighted) bits.push("highlighted");
      if (observation.attention_role !== "focused") bits.push(labelize(observation.attention_role));
      row.createDiv({ text: bits.join(" · ") });
      if (observation.source_locator) row.createDiv({ cls: "cortex-meta", text: observation.source_locator });
      if (observation.window_title_redacted) {
        row.createDiv({ cls: "cortex-meta", text: observation.window_title_redacted });
      }
      if (observation.context_sentence) row.createDiv({ cls: "cortex-context", text: observation.context_sentence });
    }
    if (observations.length > visible.length) {
      section.createDiv({ cls: "cortex-meta", text: `Showing ${visible.length} most recent sightings.` });
    }
  }

  private section(parent: HTMLElement, title: string): HTMLDivElement {
    const section = parent.createDiv({ cls: "cortex-section" });
    section.createDiv({ cls: "cortex-label", text: title });
    return section;
  }

  private meter(parent: HTMLElement, ratio: number, label: string): void {
    const pct = Math.round(clamp01(ratio) * 100);
    const track = parent.createDiv({ cls: "cortex-meter" });
    track.setAttribute("role", "meter");
    track.setAttribute("aria-label", label);
    track.setAttribute("aria-valuemin", "0");
    track.setAttribute("aria-valuemax", "100");
    track.setAttribute("aria-valuenow", String(pct));
    const fill = track.createDiv({ cls: "cortex-meter-fill" });
    fill.style.width = `${pct}%`;
  }

  private wire(parent: HTMLElement, text: string, primary: boolean, task: () => Promise<void>): void {
    const button = parent.createEl("button", { text, cls: primary ? "mod-cta" : undefined });
    button.type = "button";
    button.disabled = this.busy;
    button.addEventListener("click", () => {
      if (this.busy) return;
      this.busy = true;
      button.disabled = true;
      void task().finally(() => {
        this.busy = false;
        if (this.contentEl.isConnected) this.render();
      });
    });
  }
}

function fileOf(leaf: WorkspaceLeaf): TFile | null {
  const view = leaf.view;
  if (view instanceof MarkdownView) return view.file;
  const candidate = (view as { file?: unknown }).file;
  return candidate instanceof TFile ? candidate : null;
}

function isMissing(error: unknown): boolean {
  if (!(error instanceof CortexRpcError)) return false;
  if (error.status === 404) return true;
  return /isn't in the knowledge graph|not found|unknown note|no node/i.test(error.message);
}

function labelize(value: string): string {
  return value.replace(/_/g, " ");
}

function formatPercent(value: number): string {
  return `${Math.round(clamp01(value) * 100)}%`;
}

function formatDays(days: number): string {
  if (!Number.isFinite(days) || days <= 0) return "No half-life yet";
  const rounded = Math.round(days * 10) / 10;
  const shown = Number.isInteger(rounded) ? String(rounded) : rounded.toFixed(1);
  return `${shown} ${rounded === 1 ? "day" : "days"}`;
}

function reviewedLabel(node: NodeRecord): string {
  const anchor = node.last_reviewed_at ?? node.last_seen_at;
  if (anchor == null || anchor <= 0) return "no review timestamp";
  const verb = node.last_reviewed_at ? "reviewed" : "seen";
  const days = Math.max(0, (Date.now() - anchor) / 86_400_000);
  if (days < 1 / 24) return `${verb} just now`;
  if (days < 1) return `${verb} ${Math.max(1, Math.round(days * 24))}h ago`;
  const whole = Math.round(days);
  return `${verb} ${whole} ${whole === 1 ? "day" : "days"} ago`;
}

function formatWhen(ms: number): string {
  if (!Number.isFinite(ms) || ms <= 0) return "unknown time";
  const date = new Date(ms);
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

function formatDwell(seconds: number): string {
  const total = Math.max(0, Math.round(seconds));
  const minutes = Math.floor(total / 60);
  const remain = total % 60;
  if (minutes <= 0) return `${remain}s`;
  if (remain === 0) return `${minutes}m`;
  return `${minutes}m ${remain}s`;
}

function safeHttpUrl(raw: string): string | null {
  try {
    const url = new URL(raw);
    if (url.protocol !== "https:" && url.protocol !== "http:") return null;
    return url.toString();
  } catch {
    return null;
  }
}
