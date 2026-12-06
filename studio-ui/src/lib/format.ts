import type { NodeRecord } from "../types";

export function clamp(n: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, n));
}

export function formatCount(n: number | null | undefined): string {
  if (n == null || !Number.isFinite(n)) return "—";
  return n.toLocaleString();
}

export function formatUsd(n: number | null | undefined): string {
  if (n == null || !Number.isFinite(n)) return "—";
  if (n !== 0 && Math.abs(n) < 0.01) return `$${n.toFixed(4)}`;
  return `$${n.toFixed(2)}`;
}

export function formatFixed(n: number | null | undefined, digits = 2): string {
  if (n == null || !Number.isFinite(n)) return "—";
  return n.toFixed(digits);
}

export function formatWhen(ms: number | null | undefined): string {
  if (ms == null) return "—";
  const date = new Date(ms);
  if (Number.isNaN(date.getTime())) return "—";
  return date.toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export function formatDuration(sec: number | null | undefined): string {
  if (sec == null || !Number.isFinite(sec)) return "—";
  const total = Math.max(0, Math.round(sec));
  if (total < 60) return `${total}s`;
  const minutes = Math.floor(total / 60);
  const seconds = total % 60;
  if (minutes < 60) return seconds ? `${minutes}m ${seconds}s` : `${minutes}m`;
  const hours = Math.floor(minutes / 60);
  const rem = minutes % 60;
  return rem ? `${hours}h ${rem}m` : `${hours}h`;
}

export function agoFromDays(days: number): string {
  if (!Number.isFinite(days) || days < 2 / 1440) return "just now";
  if (days < 1) {
    const minutes = Math.round(days * 1440);
    if (minutes < 60) return minutes === 1 ? "1 minute ago" : `${minutes} minutes ago`;
    const hours = Math.max(1, Math.round(days * 24));
    return hours === 1 ? "1 hour ago" : `${hours} hours ago`;
  }
  if (days < 1.5) return "1 day ago";
  return `${Math.round(days)} days ago`;
}

/** R(t) = exp(−ln 2 · Δt / S). S is mastery_stability in days. */
export function recallOf(node: NodeRecord, now = Date.now()): {
  recall: number;
  deltaDays: number;
  stability: number;
  anchor: number;
} {
  const anchor = node.last_reviewed_at ?? node.last_seen_at;
  const deltaDays = Math.max(0, (now - anchor) / 86_400_000);
  const stability = node.mastery_stability;
  const safe = Math.max(stability, 0.05);
  const recall = Math.exp((-Math.LN2 * deltaDays) / safe);
  return { recall, deltaDays, stability, anchor };
}

export function shortHash(value: string | null | undefined, head = 8): string {
  if (!value) return "—";
  if (value.length <= head) return value;
  return `${value.slice(0, head)}…`;
}

export function prettyJson(raw: string): string {
  try {
    return JSON.stringify(JSON.parse(raw), null, 2);
  } catch {
    return raw;
  }
}
