import { Notice, Plugin, PluginSettingTab, Setting, TFile } from "obsidian";
import {
  briefingRelPath,
  canvasDocumentFor,
  canvasRelPath,
  isSafeRelPath,
  localIsoDate,
  renderFrontierBriefing,
  safeDate,
} from "./artifacts";
import {
  CortexClient,
  CortexOfflineError,
  CortexRpcError,
  DEFAULT_HTTP_BASE,
  DEFAULT_SOCKET_PATH,
  DEFAULT_TIMEOUT_MS,
  clampTimeout,
  type CortexTransport,
} from "./client";
import { openVaultFile } from "./navigate";
import { CortexSidebarView } from "./sidebar";
import { CORTEX_VIEW_TYPE, type NodeRecord } from "./types";

interface CortexSettings {
  httpBaseUrl: string;
  socketPath: string;
  timeoutMs: number;
  transport: CortexTransport;
}

const DEFAULT_SETTINGS: CortexSettings = {
  httpBaseUrl: DEFAULT_HTTP_BASE,
  socketPath: DEFAULT_SOCKET_PATH,
  timeoutMs: DEFAULT_TIMEOUT_MS,
  transport: "auto",
};

export class CortexOsPlugin extends Plugin {
  override settings: CortexSettings = { ...DEFAULT_SETTINGS };
  client: CortexClient = new CortexClient(DEFAULT_SETTINGS);

  public override async onload(): Promise<void> {
    await this.loadSettings();
    this.client.update(this.settings);

    this.registerView(CORTEX_VIEW_TYPE, (leaf) => new CortexSidebarView(leaf, this));
    this.addRibbonIcon("brain", "Open Knowledge Graph Inspector", () => {
      void this.openInspector();
    });
    this.addSettingTab(new CortexSettingTab(this));
    this.addCommands();

    this.registerEvent(this.app.workspace.on("active-leaf-change", (leaf) => {
      this.sidebar()?.onActiveLeafChanged(leaf);
    }));
    this.registerEvent(this.app.workspace.on("file-open", (file) => {
      this.sidebar()?.onFileOpen(file);
    }));
  }

  public override onunload(): void {
    this.app.workspace.detachLeavesOfType(CORTEX_VIEW_TYPE);
  }

  async openInspector(): Promise<void> {
    const existing = this.app.workspace.getLeavesOfType(CORTEX_VIEW_TYPE)[0];
    if (existing) {
      await this.app.workspace.revealLeaf(existing);
      this.sidebar()?.refresh(true);
      return;
    }
    const leaf = this.app.workspace.getRightLeaf(false);
    if (!leaf) {
      new Notice("Could not open the Cortex sidebar.");
      return;
    }
    await leaf.setViewState({ type: CORTEX_VIEW_TYPE, active: true });
    await this.app.workspace.revealLeaf(leaf);
  }

  async markCurrentNoteMastered(): Promise<void> {
    const file = this.currentNote();
    if (!file) {
      new Notice("Open a note to mark it mastered.");
      return;
    }
    try {
      const snapshot = await this.client.neighborhoodByVaultPath(file.path, true);
      const center = snapshot.neighborhood.center;
      await this.markNodeMastered(center.node_id, center.display_name);
    } catch (error) {
      this.notifyError(error);
    }
  }

  async markNodeMastered(nodeId: string, displayName?: string): Promise<void> {
    try {
      await this.client.markMastered(nodeId);
      new Notice(displayName ? `Marked mastered: ${displayName}` : "Marked the note mastered.");
      this.sidebar()?.refresh(true);
    } catch (error) {
      this.notifyError(error);
    }
  }

  async refreshSynthesis(nodeId: string): Promise<void> {
    try {
      await this.client.refreshSynthesis(nodeId);
      new Notice("Synthesis refresh queued.");
      this.sidebar()?.refresh(true);
    } catch (error) {
      this.notifyError(error);
    }
  }

  async generateLearningPathForActiveFile(): Promise<void> {
    const file = this.currentNote();
    if (!file) {
      new Notice("Open a note to build its learning path.");
      return;
    }
    try {
      const snapshot = await this.client.neighborhoodByVaultPath(file.path, true);
      await this.generateLearningPathFor(snapshot.neighborhood.center);
    } catch (error) {
      if (!(error instanceof CortexRpcError)) {
        this.notifyError(error);
        return;
      }
      try {
        const result = await this.client.learningPath({ target: file.basename, exportCanvas: true });
        await this.presentLearningPath(result);
      } catch (inner) {
        this.notifyError(inner);
      }
    }
  }

  async generateLearningPathFor(node: NodeRecord): Promise<void> {
    try {
      const result = await this.client.learningPath({
        target: node.display_name,
        nodeId: node.node_id,
        exportCanvas: true,
      });
      await this.presentLearningPath(result);
    } catch (error) {
      this.notifyError(error);
    }
  }

  async openFrontierBriefing(): Promise<void> {
    try {
      const briefing = await this.client.frontierToday();
      const date = safeDate(briefing.date);
      const requested = briefing.note_rel_path && isSafeRelPath(briefing.note_rel_path)
        ? briefing.note_rel_path
        : briefingRelPath(date);
      const existing = this.app.vault.getAbstractFileByPath(requested);
      if (existing instanceof TFile) {
        await openVaultFile(this.app, existing, null);
        new Notice("Opened today's frontier briefing.");
        return;
      }
      const body = briefing.markdown ?? renderFrontierBriefing({ ...briefing, date });
      const file = await this.writeVaultFile(requested, body.endsWith("\n") ? body : `${body}\n`);
      await openVaultFile(this.app, file, null);
      new Notice("Opened today's frontier briefing.");
    } catch (error) {
      this.notifyError(error);
    }
  }

  async syncVault(): Promise<void> {
    try {
      const stats = await this.client.syncVault();
      const summary = `Vault synced. ${stats.indexed_nodes} indexed, ${stats.updated_nodes} updated, ${stats.edges_synced} edges.`;
      const problem = stats.errors[0] ? ` ${stats.errors[0].slice(0, 140)}` : "";
      new Notice(`${summary}${problem}`);
      this.sidebar()?.refresh(true);
    } catch (error) {
      this.notifyError(error);
    }
  }

  async saveSettings(): Promise<void> {
    await this.saveData(this.settings);
    this.client.update(this.settings);
  }

  private addCommands(): void {
    this.addCommand({
      id: "open-knowledge-graph-inspector",
      name: "Cortex: Open Knowledge Graph Inspector",
      icon: "brain",
      callback: () => {
        void this.openInspector();
      },
    });
    this.addCommand({
      id: "mark-current-note-mastered",
      name: "Cortex: Mark Current Note Mastered",
      icon: "check",
      checkCallback: (checking) => {
        if (!this.currentNote()) return false;
        if (!checking) void this.markCurrentNoteMastered();
        return true;
      },
    });
    this.addCommand({
      id: "generate-prerequisite-learning-path-canvas",
      name: "Cortex: Generate Prerequisite Learning Path Canvas",
      icon: "git-fork",
      checkCallback: (checking) => {
        if (!this.currentNote()) return false;
        if (!checking) void this.generateLearningPathForActiveFile();
        return true;
      },
    });
    this.addCommand({
      id: "open-todays-frontier-briefing",
      name: "Cortex: Open Today's Frontier Briefing",
      icon: "calendar",
      callback: () => {
        void this.openFrontierBriefing();
      },
    });
    this.addCommand({
      id: "sync-vault-with-knowledge-graph-base",
      name: "Cortex: Sync Vault with Knowledge Graph Base",
      icon: "refresh-cw",
      callback: () => {
        void this.syncVault();
      },
    });
  }

  private async presentLearningPath(result: { target: string; nodes: NodeRecord[]; canvas_rel_path: string | null }): Promise<void> {
    const serverPath = result.canvas_rel_path && isSafeRelPath(result.canvas_rel_path) ? result.canvas_rel_path : null;
    if (serverPath) {
      const existing = this.app.vault.getAbstractFileByPath(serverPath);
      if (existing instanceof TFile) {
        await openVaultFile(this.app, existing, null);
        new Notice("Opened the learning path canvas.");
        return;
      }
    }
    if (result.nodes.length === 0) {
      new Notice("No prerequisite path yet for this note.");
      return;
    }
    const rel = serverPath ?? canvasRelPath(localIsoDate(), result.target);
    const file = await this.writeVaultFile(rel, canvasDocumentFor(result));
    await openVaultFile(this.app, file, null);
    new Notice("Exported the learning path canvas.");
  }

  private async writeVaultFile(relPath: string, contents: string): Promise<TFile> {
    if (!isSafeRelPath(relPath)) throw new Error("Refusing to write outside the vault.");
    const parent = relPath.includes("/") ? relPath.slice(0, relPath.lastIndexOf("/")) : "";
    if (parent) await this.ensureFolder(parent);
    const existing = this.app.vault.getAbstractFileByPath(relPath);
    if (existing instanceof TFile) {
      await this.app.vault.modify(existing, contents);
      return existing;
    }
    return this.app.vault.create(relPath, contents);
  }

  private async ensureFolder(folderPath: string): Promise<void> {
    const parts = folderPath.split("/").filter(Boolean);
    let current = "";
    for (const part of parts) {
      current = current ? `${current}/${part}` : part;
      if (this.app.vault.getAbstractFileByPath(current)) continue;
      try {
        await this.app.vault.createFolder(current);
      } catch (error) {
        if (!this.app.vault.getAbstractFileByPath(current)) throw error;
      }
    }
  }

  private currentNote(): TFile | null {
    return this.app.workspace.getActiveFile() ?? this.sidebar()?.inspectedFile() ?? null;
  }

  private sidebar(): CortexSidebarView | null {
    for (const leaf of this.app.workspace.getLeavesOfType(CORTEX_VIEW_TYPE)) {
      if (leaf.view instanceof CortexSidebarView) return leaf.view;
    }
    return null;
  }

  private notifyError(error: unknown): void {
    if (error instanceof CortexOfflineError || error instanceof CortexRpcError) {
      new Notice(error.message);
      return;
    }
    new Notice(error instanceof Error ? error.message : "Cortex OS request failed.");
  }

  private async loadSettings(): Promise<void> {
    const stored: unknown = await this.loadData();
    this.settings = sanitizeSettings(stored);
  }
}

export default CortexOsPlugin;

class CortexSettingTab extends PluginSettingTab {
  private readonly plugin: CortexOsPlugin;

  constructor(plugin: CortexOsPlugin) {
    super(plugin.app, plugin);
    this.plugin = plugin;
  }

  public override display(): void {
    const { containerEl } = this;
    containerEl.empty();
    new Setting(containerEl).setName("Cortex OS Knowledge Graph").setHeading();

    new Setting(containerEl)
      .setName("Server URL")
      .setDesc("Loopback HTTP API. Only 127.0.0.1, localhost, and ::1 are contacted.")
      .addText((text) => {
        text
          .setPlaceholder(DEFAULT_HTTP_BASE)
          .setValue(this.plugin.settings.httpBaseUrl)
          .onChange(async (value) => {
            this.plugin.settings.httpBaseUrl = value;
            await this.plugin.saveSettings();
          });
      });

    new Setting(containerEl)
      .setName("Unix socket path")
      .setDesc("JSON-RPC socket used when HTTP cannot connect. ~ is your home directory.")
      .addText((text) => {
        text
          .setPlaceholder(DEFAULT_SOCKET_PATH)
          .setValue(this.plugin.settings.socketPath)
          .onChange(async (value) => {
            this.plugin.settings.socketPath = value;
            await this.plugin.saveSettings();
          });
      });

    new Setting(containerEl)
      .setName("Timeout (ms)")
      .setDesc("How long one attempt waits before that transport counts as offline.")
      .addText((text) => {
        text
          .setPlaceholder(String(DEFAULT_TIMEOUT_MS))
          .setValue(String(this.plugin.settings.timeoutMs))
          .onChange(async (value) => {
            const parsed = Number(value);
            if (!Number.isFinite(parsed)) return;
            this.plugin.settings.timeoutMs = clampTimeout(parsed);
            await this.plugin.saveSettings();
          });
      });

    new Setting(containerEl)
      .setName("Transport")
      .setDesc("Auto tries HTTP, then the Unix socket if HTTP cannot connect.")
      .addDropdown((dropdown) => {
        dropdown
          .addOption("auto", "Auto (HTTP, then Unix socket)")
          .addOption("http", "HTTP only")
          .addOption("uds", "Unix socket only")
          .setValue(this.plugin.settings.transport)
          .onChange(async (value) => {
            if (value !== "auto" && value !== "http" && value !== "uds") return;
            this.plugin.settings.transport = value;
            await this.plugin.saveSettings();
          });
      });
  }
}

function sanitizeSettings(raw: unknown): CortexSettings {
  const record = raw && typeof raw === "object" ? (raw as Partial<CortexSettings>) : {};
  const transport: CortexTransport = record.transport === "http" || record.transport === "uds" || record.transport === "auto"
    ? record.transport
    : "auto";
  const timeout = Number(record.timeoutMs);
  return {
    httpBaseUrl: typeof record.httpBaseUrl === "string" && record.httpBaseUrl.trim()
      ? record.httpBaseUrl
      : DEFAULT_HTTP_BASE,
    socketPath: typeof record.socketPath === "string" && record.socketPath.trim()
      ? record.socketPath
      : DEFAULT_SOCKET_PATH,
    timeoutMs: Number.isFinite(timeout) ? clampTimeout(timeout) : DEFAULT_TIMEOUT_MS,
    transport,
  };
}
