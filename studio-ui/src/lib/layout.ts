import type { EdgeRecord, NodeRecord } from "../types";
import { clamp } from "./format";

export interface Point {
  x: number;
  y: number;
}

export interface Camera {
  tx: number;
  ty: number;
  scale: number;
}

export function nodeRadius(sightings: number, degree: number): number {
  return clamp(8 + Math.log2(sightings + 1) * 2.15 + Math.sqrt(degree) * 1.7, 8, 20);
}

export function degreeMap(edges: EdgeRecord[]): Map<string, number> {
  const counts = new Map<string, number>();
  for (const edge of edges) {
    counts.set(edge.source_node_id, (counts.get(edge.source_node_id) ?? 0) + 1);
    counts.set(edge.target_node_id, (counts.get(edge.target_node_id) ?? 0) + 1);
  }
  return counts;
}

/**
 * Radial-by-domain initialization, then a short force relaxation around the origin.
 * Previous positions are the start point so a dragged node is not thrown away.
 */
export function layoutGraph(
  nodes: NodeRecord[],
  edges: EdgeRecord[],
  prev: Record<string, Point> = {},
): Record<string, Point> {
  if (nodes.length === 0) return {};
  if (nodes.length === 1) return { [nodes[0].node_id]: { x: 0, y: 0 } };

  const domains = new Map<string, number>();
  for (const node of nodes) {
    const tag = node.domain_tag ?? "untagged";
    if (!domains.has(tag)) domains.set(tag, domains.size);
  }
  const domainCount = Math.max(1, domains.size);
  const pos: Record<string, { x: number; y: number; vx: number; vy: number }> = {};

  nodes.forEach((node, index) => {
    const existing = prev[node.node_id];
    if (existing) {
      pos[node.node_id] = { x: existing.x, y: existing.y, vx: 0, vy: 0 };
      return;
    }
    const tag = node.domain_tag ?? "untagged";
    const slot = domains.get(tag) ?? 0;
    const clusterAngle = (slot / domainCount) * Math.PI * 2 - Math.PI / 2;
    const clusterR = domainCount === 1 ? 0 : 210;
    const local = ((index % 9) / 9) * Math.PI * 2;
    const localR = 42 + (index % 5) * 18;
    pos[node.node_id] = {
      x: Math.cos(clusterAngle) * clusterR + Math.cos(local) * localR,
      y: Math.sin(clusterAngle) * clusterR + Math.sin(local) * localR,
      vx: 0,
      vy: 0,
    };
  });

  const ids = nodes.map((node) => node.node_id);
  const count = ids.length;
  const hasHistory = Object.keys(prev).length > 0;
  let iterations = hasHistory ? 80 : 200;
  if (count > 220) iterations = Math.min(iterations, 50);

  for (let step = 0; step < iterations; step += 1) {
    const alpha = 0.32 * (1 - step / iterations) + 0.045;
    for (let i = 0; i < count; i += 1) {
      for (let j = i + 1; j < count; j += 1) {
        const a = pos[ids[i]];
        const b = pos[ids[j]];
        let dx = a.x - b.x;
        let dy = a.y - b.y;
        let dist2 = dx * dx + dy * dy;
        if (dist2 < 4) {
          dx = (i - j + 1) * 0.8;
          dy = (j + 3) * 0.35;
          dist2 = dx * dx + dy * dy;
        }
        if (count > 160 && dist2 > 420 * 420) continue;
        const dist = Math.sqrt(dist2);
        const cushion = dist < 240 ? ((240 - dist) / 240) * 14 * alpha : 0;
        const force = (11000 / dist2) * alpha + cushion;
        const ux = dx / dist;
        const uy = dy / dist;
        a.vx += ux * force;
        a.vy += uy * force;
        b.vx -= ux * force;
        b.vy -= uy * force;
      }
    }
    for (const edge of edges) {
      const a = pos[edge.source_node_id];
      const b = pos[edge.target_node_id];
      if (!a || !b) continue;
      let dx = b.x - a.x;
      let dy = b.y - a.y;
      const dist = Math.hypot(dx, dy) || 1;
      const ideal = edge.relation_type === "co_occurred_with" ? 230 : 200;
      const force = (dist - ideal) * 0.02 * (0.45 + alpha);
      dx /= dist;
      dy /= dist;
      a.vx += dx * force;
      a.vy += dy * force;
      b.vx -= dx * force;
      b.vy -= dy * force;
    }
    for (const id of ids) {
      const point = pos[id];
      point.vx += -point.x * 0.011 * alpha;
      point.vy += -point.y * 0.011 * alpha;
      point.vx *= 0.6;
      point.vy *= 0.6;
      point.x += clamp(point.vx, -28, 28);
      point.y += clamp(point.vy, -28, 28);
    }
  }

  const out: Record<string, Point> = {};
  for (const id of ids) out[id] = { x: pos[id].x, y: pos[id].y };
  return out;
}

export function fitCamera(points: Point[], width: number, height: number, pad = 72): Camera {
  if (!points.length || width < 40 || height < 40) {
    return { tx: width / 2, ty: height / 2, scale: 1 };
  }
  let minX = Infinity;
  let minY = Infinity;
  let maxX = -Infinity;
  let maxY = -Infinity;
  for (const point of points) {
    minX = Math.min(minX, point.x - 36);
    minY = Math.min(minY, point.y - 28);
    maxX = Math.max(maxX, point.x + 168);
    maxY = Math.max(maxY, point.y + 32);
  }
  const boundsW = Math.max(120, maxX - minX);
  const boundsH = Math.max(120, maxY - minY);
  const scale = clamp(Math.min((width - pad * 2) / boundsW, (height - pad * 2) / boundsH), 0.32, 1.7);
  return {
    scale,
    tx: (width - (minX + maxX) * scale) / 2,
    ty: (height - (minY + maxY) * scale) / 2,
  };
}

export function directedSegment(
  x1: number,
  y1: number,
  x2: number,
  y2: number,
  trimStart: number,
  trimEnd: number,
): { x1: number; y1: number; x2: number; y2: number } | null {
  const dx = x2 - x1;
  const dy = y2 - y1;
  const dist = Math.hypot(dx, dy);
  if (dist < trimStart + trimEnd + 8) return null;
  const ux = dx / dist;
  const uy = dy / dist;
  return {
    x1: x1 + ux * trimStart,
    y1: y1 + uy * trimStart,
    x2: x2 - ux * trimEnd,
    y2: y2 - uy * trimEnd,
  };
}

export function curvePath(x1: number, y1: number, x2: number, y2: number, bend: number): string {
  const mx = (x1 + x2) / 2;
  const my = (y1 + y2) / 2;
  const dx = x2 - x1;
  const dy = y2 - y1;
  const dist = Math.hypot(dx, dy) || 1;
  const cx = mx + (-dy / dist) * bend;
  const cy = my + (dx / dist) * bend;
  return `M ${x1} ${y1} Q ${cx} ${cy} ${x2} ${y2}`;
}

export function arcPath(cx: number, cy: number, radius: number, fraction: number): string {
  const sweep = clamp(fraction, 0.001, 0.999);
  const start = -Math.PI / 2;
  const end = start + sweep * Math.PI * 2;
  const x0 = cx + radius * Math.cos(start);
  const y0 = cy + radius * Math.sin(start);
  const x1 = cx + radius * Math.cos(end);
  const y1 = cy + radius * Math.sin(end);
  const large = sweep > 0.5 ? 1 : 0;
  return `M ${x0} ${y0} A ${radius} ${radius} 0 ${large} 1 ${x1} ${y1}`;
}

export function pairKey(a: string, b: string): string {
  return a < b ? `${a}|${b}` : `${b}|${a}`;
}
