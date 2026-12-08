import { useEffect, useState, type ReactNode } from "react";
import { api } from "../api";
import type { AiSettings, ConceptDetail } from "../types";

interface Props {
  conceptId: number;
  onOpenName: (name: string) => void;
  onToast: (message: string) => void;
  onEnriched: () => Promise<void>;
}

function inline(text: string, onWiki: (name: string) => void): ReactNode[] {
  const nodes: ReactNode[] = [];
  const pattern = /\[\[([^[\]]+)\]\]|\[([^\]]+)\]\((https?:\/\/[^)\s]+)\)|`([^`]+)`|\*\*([^*]+)\*\*|_([^_]+)_/g;
  let last = 0;
  let match: RegExpExecArray | null;
  let key = 0;
  while ((match = pattern.exec(text))) {
    if (match.index > last) nodes.push(text.slice(last, match.index));
    if (match[1]) {
      const name = match[1];
      nodes.push(
        <button key={key} type="button" className="wiki-link" onClick={() => onWiki(name)}>
          {name}
        </button>,
      );
    } else if (match[2] && match[3]) {
      nodes.push(
        <a key={key} href={match[3]} target="_blank" rel="noreferrer">
          {match[2]}
        </a>,
      );
    } else if (match[4]) {
      nodes.push(<code key={key}>{match[4]}</code>);
    } else if (match[5]) {
      nodes.push(<strong key={key}>{match[5]}</strong>);
    } else if (match[6]) {
      nodes.push(<em key={key}>{match[6]}</em>);
    }
    key += 1;
    last = match.index + match[0].length;
  }
  if (last < text.length) nodes.push(text.slice(last));
  return nodes;
}

export function NoteView({ conceptId, onOpenName, onToast, onEnriched }: Props) {
  const [detail, setDetail] = useState<ConceptDetail | null>(null);
  const [aiSettings, setAiSettings] = useState<AiSettings | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let cancel = false;
    setDetail(null);
    api.conceptDetail(conceptId).then((next) => {
      if (!cancel) setDetail(next);
    });
    api.aiSettings().then((next) => {
      if (!cancel) setAiSettings(next);
    }).catch(() => {});
    return () => {
      cancel = true;
    };
  }, [conceptId]);

  const activeProvLabel =
    aiSettings?.providers.find((p) => p.id === aiSettings.provider)?.label ?? aiSettings?.provider ?? "AI";

  async function enrich() {
    setBusy(true);
    try {
      const res = await api.enrich(conceptId);
      setDetail(res.detail);
      await onEnriched();
      onToast(
        res.source === "local-fallback" || res.source === "demo-fallback"
          ? "Attached local study card (turn on AI in Settings for live synthesis)"
          : `Enriched with ${res.source}`,
      );
    } catch (err) {
      onToast(err instanceof Error ? err.message : "AI enrichment failed");
    } finally {
      setBusy(false);
    }
  }

  if (!detail) {
    return <div className="markdown-preview text-[var(--text-muted)]">Loading note…</div>;
  }

  const body = detail.markdown.replace(/^---[\s\S]*?---\s*/, "").replace(/^# .+\n+/, "");
  const lines = body.split("\n");
  const blocks: ReactNode[] = [];
  let list: string[] = [];
  const flushList = () => {
    if (!list.length) return;
    const items = list;
    list = [];
    blocks.push(
      <ul key={`list-${blocks.length}`}>
        {items.map((item) => (
          <li key={item}>{inline(item, onOpenName)}</li>
        ))}
      </ul>,
    );
  };
  lines.forEach((raw) => {
    const line = raw.trim();
    if (!line) {
      flushList();
      return;
    }
    if (line.startsWith("## ")) {
      flushList();
      blocks.push(<h2 key={`h-${blocks.length}`}>{line.slice(3)}</h2>);
      return;
    }
    if (line.startsWith("### ")) {
      flushList();
      blocks.push(<h3 key={`h-${blocks.length}`}>{line.slice(4)}</h3>);
      return;
    }
    if (line.startsWith("- ")) {
      list.push(line.slice(2));
      return;
    }
    flushList();
    blocks.push(<p key={`p-${blocks.length}`}>{inline(line, onOpenName)}</p>);
  });
  flushList();

  const summarizeLabel = busy
    ? aiSettings?.active_ready
      ? `Summarizing…`
      : "Writing…"
    : aiSettings?.active_ready
      ? detail.concept.ai_enriched
        ? `Refresh`
        : `Summarize`
      : detail.concept.ai_enriched
        ? "Refresh"
        : "Summarize";

  return (
    <article className="markdown-preview">
      <div className="note-title-row">
        <h1 className="inline-title">{detail.concept.name}</h1>
        <button
          type="button"
          className="mod-cta note-summarize"
          disabled={busy}
          title={
            aiSettings?.active_ready
              ? `Summarize with ${activeProvLabel}`
              : "Add a local reading note"
          }
          onClick={() => void enrich()}
        >
          {summarizeLabel}
        </button>
      </div>
      <div className="metadata-container">
        <div className="metadata-row">
          <div className="metadata-key">rarity</div>
          <div>{Math.round(detail.concept.rarity_score * 100)}%</div>
        </div>
        <div className="metadata-row">
          <div className="metadata-key">sightings</div>
          <div>{detail.concept.sighting_count}</div>
        </div>
        <div className="metadata-row">
          <div className="metadata-key">reading</div>
          <div>{detail.concept.ai_enriched ? "attached" : "not yet"}</div>
        </div>
      </div>
      {blocks}
    </article>
  );
}
