import { App, MarkdownView, TFile, WorkspaceLeaf } from "obsidian";
import { CORTEX_VIEW_TYPE } from "./types";

/** Open a vault file in the markdown pane that is already showing the inspected note, leaving the sidebar in place. */
export async function openVaultFile(app: App, file: TFile, currentPath: string | null): Promise<void> {
  const leaf = preferredLeaf(app, currentPath);
  await leaf.openFile(file);
}

export async function openNoteLink(app: App, linkText: string, sourcePath: string): Promise<void> {
  await app.workspace.openLinkText(linkText, sourcePath, true);
}

function preferredLeaf(app: App, currentPath: string | null): WorkspaceLeaf {
  if (currentPath) {
    for (const leaf of app.workspace.getLeavesOfType("markdown")) {
      const view = leaf.view;
      if (view instanceof MarkdownView && view.file?.path === currentPath) return leaf;
    }
  }
  const active = app.workspace.getLeaf(false);
  if (active.view.getViewType() !== CORTEX_VIEW_TYPE) return active;
  return app.workspace.getLeaf(true);
}
