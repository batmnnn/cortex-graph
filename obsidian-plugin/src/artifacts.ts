/**
 * Vault projections the plugin writes when the local engine returns data
 * but has not yet materialized the Obsidian file: JSON Canvas 1.0 learning
 * paths and the daily frontier briefing.
 */

import type { FrontierBriefing, LearningPathResult, NodeRecord } from "./types";

export interface CanvasTextNode {
  id: string;
  type: "text";
  x: number;
  y: number;
  width: number;
  height: number;
  text: string;
  color?: string;
}

export interface CanvasFileNode {
  id: string;
  type: "file";
  file: string;
  x: number;
  y: number;
  width: number;
  height: number;
  color?: string;
}

export interface CanvasGroupNode {
  id: string;
  type: "group";
  x: number;
  y: number;
  width: number;
  height: number;
  label: string;
}

export interface CanvasEdge {
  id: string;
  fromNode: string;
  fromSide: "left" | "right" | "top" | "bottom";
  toNode: string;
  toSide: "left" | "right" | "top" | "bottom";
  label: string;
}

export interface CanvasDocument {
  nodes: Array<CanvasTextNode | CanvasFileNode | CanvasGroupNode>;
  edges: CanvasEdge[];
}

export function safeDate(value: string, now = new Date()): string {
  return /^\d{4}-\d{2}-\d{2}$/.test(value) ? value : localIsoDate(now);
}

export function localIsoDate(now = new Date()): string {
  const year = now.getFullYear();
  const month = String(now.getMonth() + 1).padStart(2, "0");
  const day = String(now.getDate()).padStart(2, "0");
  return `${year}-${month}-${day}`;
}

export function safeFileStem(name: string): string {
  const cleaned = name.replace(/[\\/:*?"<>|]/g, " ").replace(/\s+/g, " ").trim();
  return (cleaned || "concept").slice(0, 80);
}

export function isSafeRelPath(value: string): boolean {
  if (!value || value.startsWith("/") || value.includes("\\") || value.includes("\0")) return false;
  const parts = value.split("/");
  return parts.every((part) => part.length > 0 && part !== "." && part !== "..");
}

export function canvasRelPath(date: string, target: string): string {
  return `Cortex/Canvases/${date} ${safeFileStem(target)} Learning Path.canvas`;
}

export function briefingRelPath(date: string): string {
  return `Cortex/Daily Briefings/${date} Frontier.md`;
}

function canvasColor(node: NodeRecord): string {
  if (node.node_type === "project") return "6";
  if (node.mastery_state === "mastered" || node.mastery_state === "applied") return "4";
  if (node.lifecycle_state === "frontier" || node.lifecycle_state === "radar") return "3";
  return "5";
}

/** Horizontal prerequisite chain. Mastered anchors are green, frontier nodes yellow, promoted nodes blue, projects purple. */
export function buildLearningPathCanvas(target: string, nodes: NodeRecord[]): CanvasDocument {
  const cardWidth = 260;
  const cardHeight = 110;
  const gap = 48;
  const originX = 24;
  const originY = 56;
  const width = Math.max(320, originX * 2 + nodes.length * cardWidth + Math.max(0, nodes.length - 1) * gap);
  const height = 230;
  const canvasNodes: CanvasDocument["nodes"] = [
    {
      id: "path-group",
      type: "group",
      x: 0,
      y: 0,
      width,
      height,
      label: `Learning path: ${target}`,
    },
  ];
  const edges: CanvasEdge[] = [];

  nodes.forEach((node, index) => {
    const id = `path-${index}`;
    const x = originX + index * (cardWidth + gap);
    const color = canvasColor(node);
    if (node.vault_rel_path && isSafeRelPath(node.vault_rel_path)) {
      const fileNode: CanvasFileNode = {
        id,
        type: "file",
        file: node.vault_rel_path,
        x,
        y: originY,
        width: cardWidth,
        height: cardHeight,
        color,
      };
      canvasNodes.push(fileNode);
    } else {
      const textNode: CanvasTextNode = {
        id,
        type: "text",
        x,
        y: originY,
        width: cardWidth,
        height: cardHeight,
        color,
        text: `**${node.display_name}**\n${node.mastery_state} · ${node.lifecycle_state}`,
      };
      canvasNodes.push(textNode);
    }
    if (index > 0) {
      edges.push({
        id: `path-edge-${index}`,
        fromNode: `path-${index - 1}`,
        fromSide: "right",
        toNode: id,
        toSide: "left",
        label: "prerequisite_of",
      });
    }
  });

  return { nodes: canvasNodes, edges };
}

function wikiLink(node: NodeRecord): string {
  const label = node.display_name.replace(/[\[\]|]/g, " ").trim() || "Untitled";
  if (node.vault_rel_path && isSafeRelPath(node.vault_rel_path)) {
    const target = node.vault_rel_path.replace(/\.md$/i, "");
    return `[[${target}|${label}]]`;
  }
  return `[[${label}]]`;
}

function score(value: number): string {
  return Number.isFinite(value) ? value.toFixed(2) : "0.00";
}

/** Plain-text daily note. Used only when the engine did not return markdown and the file does not already exist. */
export function renderFrontierBriefing(briefing: FrontierBriefing): string {
  const date = briefing.date || localIsoDate();
  const lines: string[] = [
    "---",
    "tags:",
    "  - cortex/briefing",
    "cssclasses:",
    "  - cortex-briefing",
    "cortex_kind: frontier_briefing",
    `cortex_date: "${date}"`,
    "---",
    "",
    `# Frontier Briefing — ${date}`,
    "",
    "## Today's frontier",
    "",
  ];

  if (briefing.frontier.length === 0) {
    lines.push("No frontier concepts are queued.");
  } else {
    for (const node of briefing.frontier) {
      lines.push(`- **${wikiLink(node)}** · PIG ${score(node.pig_score)} · ${node.lifecycle_state} · ${node.mastery_state}`);
      if (node.summary_short) lines.push(`  - ${node.summary_short.replace(/\s+/g, " ").trim()}`);
    }
  }

  lines.push("", "## Knowledge debt", "");
  if (briefing.knowledge_debt.length === 0) {
    lines.push("No recurring unmastered concepts right now.");
  } else {
    for (const item of briefing.knowledge_debt) {
      lines.push(`- **${wikiLink(item.node)}** · debt ${score(item.debt_score)}`);
      if (item.reason) lines.push(`  - ${item.reason.replace(/\s+/g, " ").trim()}`);
    }
  }

  lines.push("");
  return lines.join("\n");
}

export function canvasDocumentFor(result: LearningPathResult): string {
  return `${JSON.stringify(buildLearningPathCanvas(result.target, result.nodes), null, 2)}\n`;
}
