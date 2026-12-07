import { useEffect, useMemo, useRef, useState } from "react";
import { api } from "../api";
import type { Concept, ConceptDetail, ConceptLink, GraphSnapshot } from "../types";

interface Props {
  graph: GraphSnapshot;
  selectedId: number | null;
  onSelect: (id: number | null) => void;
  onRefresh: () => Promise<void>;
  onToast: (msg: string) => void;
}

interface Point {
  x: number;
  y: number;
}

function computeLayout(concepts: Concept[], links: ConceptLink[], width: number, height: number): Record<number, Point> {
  const cx = width / 2;
  const cy = height / 2;
  const radius = Math.max(120, Math.min(width, height) * 0.34);

  const pos: Record<number, Point> = {};
  const vel: Record<number, Point> = {};

  concepts.forEach((c, idx) => {
    const angle = (2 * Math.PI * idx) / Math.max(concepts.length, 1) - Math.PI / 2;
    pos[c.id] = {
      x: cx + Math.cos(angle) * radius,
      y: cy + Math.sin(angle) * radius,
    };
    vel[c.id] = { x: 0, y: 0 };
  });

  // Simple force-directed layout so connected concepts cluster cleanly
  for (let step = 0; step < 90; step += 1) {
    for (let i = 0; i < concepts.length; i += 1) {
      for (let j = i + 1; j < concepts.length; j += 1) {
        const a = concepts[i].id;
        const b = concepts[j].id;
        const dx = pos[b].x - pos[a].x;
        const dy = pos[b].y - pos[a].y;
        const dist = Math.hypot(dx, dy) || 1;
        const repel = 18000 / (dist * dist);
        const fx = (dx / dist) * repel;
        const fy = (dy / dist) * repel;
        vel[a].x -= fx;
        vel[a].y -= fy;
        vel[b].x += fx;
        vel[b].y += fy;
      }
    }

    for (const link of links) {
      const a = pos[link.source_id];
      const b = pos[link.target_id];
      if (!a || !b) continue;
      const dx = b.x - a.x;
      const dy = b.y - a.y;
      const dist = Math.hypot(dx, dy) || 1;
      const ideal = 165;
      const force = (dist - ideal) * 0.04;
      const fx = (dx / dist) * force;
      const fy = (dy / dist) * force;
      vel[link.source_id].x += fx;
      vel[link.source_id].y += fy;
      vel[link.target_id].x -= fx;
      vel[link.target_id].y -= fy;
    }

    for (const c of concepts) {
      vel[c.id].x += (cx - pos[c.id].x) * 0.015;
      vel[c.id].y += (cy - pos[c.id].y) * 0.015;
      vel[c.id].x *= 0.8;
      vel[c.id].y *= 0.8;
      pos[c.id].x = Math.max(85, Math.min(width - 85, pos[c.id].x + vel[c.id].x));
      pos[c.id].y = Math.max(55, Math.min(height - 55, pos[c.id].y + vel[c.id].y));
    }
  }

  return pos;
}

export function GraphView({ graph, selectedId, onSelect, onRefresh, onToast }: Props) {
  const [query, setQuery] = useState("");
  const [detail, setDetail] = useState<ConceptDetail | null>(null);
  const [loadingDetail, setLoadingDetail] = useState(false);
  const [enriching, setEnriching] = useState(false);
  const [showMarkdown, setShowMarkdown] = useState(false);
  const [dragged, setDragged] = useState<Record<number, Point>>({});
  const draggingId = useRef<number | null>(null);
  const svgRef = useRef<SVGSVGElement | null>(null);

  const width = 820;
  const height = 560;

  const filteredConcepts = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return graph.concepts;
    return graph.concepts.filter(
      (c) => c.name.toLowerCase().includes(q) || c.summary.toLowerCase().includes(q),
    );
  }, [graph.concepts, query]);

  const visibleIds = useMemo(() => new Set(filteredConcepts.map((c) => c.id)), [filteredConcepts]);
  const visibleLinks = useMemo(
    () => graph.links.filter((l) => visibleIds.has(l.source_id) && visibleIds.has(l.target_id)),
    [graph.links, visibleIds],
  );

  const basePositions = useMemo(
    () => computeLayout(filteredConcepts, visibleLinks, width, height),
    [filteredConcepts, visibleLinks],
  );

  const positions = useMemo(() => {
    const merged: Record<number, Point> = { ...basePositions };
    for (const [idStr, pt] of Object.entries(dragged)) {
      const id = Number(idStr);
      if (merged[id]) merged[id] = pt;
    }
    return merged;
  }, [basePositions, dragged]);

  useEffect(() => {
    if (!selectedId) {
      setDetail(null);
      return;
    }
    let cancelled = false;
    setLoadingDetail(true);
    setShowMarkdown(false);
    api
      .conceptDetail(selectedId)
      .then((res) => {
        if (!cancelled) setDetail(res);
      })
      .catch(() => {
        if (!cancelled) setDetail(null);
      })
      .finally(() => {
        if (!cancelled) setLoadingDetail(false);
      });
    return () => {
      cancelled = true;
    };
  }, [selectedId, graph]);

  async function handleEnrich() {
    if (!selectedId) return;
    setEnriching(true);
    try {
      const res = await api.enrich(selectedId);
      setDetail(res.detail);
      await onRefresh();
      onToast(
        res.source.startsWith("openai:")
          ? `Enriched with ${res.source} and synced to Obsidian`
          : "Attached local study note & reading links (set OPENAI_API_KEY for live AI)",
      );
    } finally {
      setEnriching(false);
    }
  }

  async function handleDelete() {
    if (!selectedId || !detail) return;
    const name = detail.concept.name;
    await api.deleteConcept(selectedId);
    onSelect(null);
    await onRefresh();
    onToast(`Removed "${name}" from the graph and vault`);
  }

  function svgPoint(clientX: number, clientY: number): Point | null {
    const svg = svgRef.current;
    if (!svg) return null;
    const rect = svg.getBoundingClientRect();
    if (!rect.width || !rect.height) return null;
    return {
      x: ((clientX - rect.left) / rect.width) * width,
      y: ((clientY - rect.top) / rect.height) * height,
    };
  }

  const activeNeighbors = useMemo(() => {
    const set = new Set<number>();
    if (!selectedId) return set;
    set.add(selectedId);
    for (const l of visibleLinks) {
      if (l.source_id === selectedId) set.add(l.target_id);
      if (l.target_id === selectedId) set.add(l.source_id);
    }
    return set;
  }, [selectedId, visibleLinks]);

  return (
    <div className="flex h-full min-h-0 flex-col lg:flex-row">
      <div className="flex min-h-[380px] min-w-0 flex-1 flex-col border-b border-rule lg:border-b-0 lg:border-r">
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-rule bg-graphite px-4 py-2.5">
          <input
            type="search"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Filter concepts by name or summary…"
            className="field max-w-xs py-1 text-[13px]"
          />
          <div className="flex items-center gap-4 font-mono text-[11px] text-mist">
            <span>{graph.stats.total_concepts} concepts</span>
            <span>{graph.stats.total_links} links</span>
            <span>{graph.stats.enriched_concepts} enriched</span>
          </div>
        </div>

        <div className="well relative min-h-0 flex-1 overflow-x-auto overflow-y-hidden">
          {filteredConcepts.length === 0 ? (
            <div className="flex h-full items-center justify-center p-6 text-center text-[13px] text-mist">
              No concepts match "{query}". Try clearing the search or capture text in the Capture tab.
            </div>
          ) : (
            <svg
              ref={svgRef}
              viewBox={`0 0 ${width} ${height}`}
              className="h-full min-w-[600px] w-full select-none"
              onPointerMove={(e) => {
                if (draggingId.current === null) return;
                const pt = svgPoint(e.clientX, e.clientY);
                if (!pt) return;
                const id = draggingId.current;
                setDragged((prev) => ({ ...prev, [id]: pt }));
              }}
              onPointerUp={() => {
                draggingId.current = null;
              }}
              onPointerLeave={() => {
                draggingId.current = null;
              }}
            >
              {visibleLinks.map((link) => {
                const a = positions[link.source_id];
                const b = positions[link.target_id];
                if (!a || !b) return null;
                const highlighted =
                  selectedId !== null && (link.source_id === selectedId || link.target_id === selectedId);
                return (
                  <g key={`${link.source_id}-${link.target_id}`}>
                    <line
                      x1={a.x}
                      y1={a.y}
                      x2={b.x}
                      y2={b.y}
                      stroke={highlighted ? "#c6a36a" : "#3a424d"}
                      strokeWidth={highlighted ? 2.2 : 1.2}
                      strokeOpacity={selectedId && !highlighted ? 0.25 : 0.85}
                    />
                    {highlighted && (
                      <text
                        x={(a.x + b.x) / 2}
                        y={(a.y + b.y) / 2 - 5}
                        textAnchor="middle"
                        className="fill-brass font-mono text-[9px]"
                      >
                        {link.relation}
                      </text>
                    )}
                  </g>
                );
              })}

              {filteredConcepts.map((concept) => {
                const pt = positions[concept.id];
                if (!pt) return null;
                const isSelected = selectedId === concept.id;
                const dimmed = selectedId !== null && !activeNeighbors.has(concept.id);
                const radius = 11 + Math.min(8, concept.sighting_count * 2);

                return (
                  <g
                    key={concept.id}
                    transform={`translate(${pt.x}, ${pt.y})`}
                    className="cursor-pointer"
                    opacity={dimmed ? 0.3 : 1}
                    onPointerDown={(e) => {
                      e.stopPropagation();
                      draggingId.current = concept.id;
                      onSelect(concept.id);
                    }}
                  >
                    <circle
                      r={radius + (isSelected ? 4 : 0)}
                      fill="none"
                      stroke={isSelected ? "#c6a36a" : "transparent"}
                      strokeWidth={1.5}
                    />
                    <circle
                      r={radius}
                      fill={concept.ai_enriched ? "#c6a36a" : "#8faf9c"}
                      fillOpacity={isSelected ? 1 : 0.88}
                      stroke="#0c0e11"
                      strokeWidth={2}
                    />
                    <text
                      y={radius + 17}
                      textAnchor="middle"
                      className={
                        isSelected
                          ? "fill-paper font-sans text-[13px] font-semibold"
                          : "fill-paper/90 font-sans text-[12px] font-medium"
                      }
                    >
                      {concept.name}
                    </text>
                  </g>
                );
              })}
            </svg>
          )}

          <div className="pointer-events-none absolute bottom-3 left-3 flex items-center gap-4 border border-rule bg-graphite/90 px-3 py-1.5 font-mono text-[11px] text-mist">
            <span className="flex items-center gap-1.5">
              <span className="inline-block h-2.5 w-2.5 rounded-full bg-brass" /> AI-enriched
            </span>
            <span className="flex items-center gap-1.5">
              <span className="inline-block h-2.5 w-2.5 rounded-full bg-sage" /> Newly captured
            </span>
            <span className="hidden sm:inline text-faint">Click a node to inspect · Drag to arrange</span>
          </div>
        </div>
      </div>

      <aside className="flex w-full shrink-0 flex-col bg-graphite lg:w-[400px]">
        {!selectedId ? (
          <div className="flex flex-1 flex-col justify-center p-6 text-center">
            <h2 className="font-display text-xl text-paper">Select a concept</h2>
            <p className="mt-2 text-[13px] leading-relaxed text-mist">
              Click any node on the graph to read its explanation, see where it appeared on your desktop, attach AI
              reading links, or inspect its Obsidian Markdown file.
            </p>
          </div>
        ) : loadingDetail && !detail ? (
          <div className="p-6 text-[13px] text-mist">Loading concept…</div>
        ) : detail ? (
          <div className="flex h-full min-h-0 flex-col">
            <div className="border-b border-rule px-5 py-4">
              <div className="flex items-start justify-between gap-3">
                <div>
                  <h2 className="font-display text-2xl leading-tight text-paper">{detail.concept.name}</h2>
                  <div className="mt-1.5 flex flex-wrap items-center gap-2 font-mono text-[11px] text-mist">
                    <span className="border border-rule bg-panel px-1.5 py-0.5 text-brass">
                      Rarity {Math.round(detail.concept.rarity_score * 100)}%
                    </span>
                    <span className="border border-rule bg-panel px-1.5 py-0.5">
                      {detail.concept.sighting_count} {detail.concept.sighting_count === 1 ? "sighting" : "sightings"}
                    </span>
                    <span className="border border-rule bg-panel px-1.5 py-0.5 text-sage">
                      {detail.concept.ai_enriched ? "AI enriched" : "Needs enrichment"}
                    </span>
                  </div>
                </div>
                <button
                  type="button"
                  onClick={() => onSelect(null)}
                  className="text-[12px] text-mist hover:text-paper"
                >
                  Close
                </button>
              </div>

              <div className="mt-3 flex flex-wrap gap-2">
                <button
                  type="button"
                  disabled={enriching}
                  onClick={() => void handleEnrich()}
                  className="border border-brass bg-brass px-3 py-1.5 text-[12px] font-semibold text-ink hover:bg-[#d4b57e] disabled:opacity-50"
                >
                  {enriching ? "Enriching…" : detail.concept.ai_enriched ? "Refresh AI Reading" : "Enrich with AI"}
                </button>
                <button
                  type="button"
                  onClick={() => setShowMarkdown((v) => !v)}
                  className="border border-rule bg-panel px-3 py-1.5 text-[12px] text-paper hover:border-ruleStrong"
                >
                  {showMarkdown ? "Show Inspector" : "Obsidian .md"}
                </button>
                <button
                  type="button"
                  onClick={() => void handleDelete()}
                  className="ml-auto border border-rule px-2.5 py-1.5 text-[12px] text-clay hover:border-clay"
                >
                  Delete
                </button>
              </div>
            </div>

            <div className="min-h-0 flex-1 space-y-5 overflow-y-auto px-5 py-4">
              {showMarkdown ? (
                <div>
                  <div className="mb-2 font-mono text-[11px] text-mist">Concepts/{detail.concept.name}.md</div>
                  <pre className="overflow-x-auto whitespace-pre-wrap border border-rule bg-obsidian p-3 font-mono text-[11px] leading-relaxed text-paper/90">
                    {detail.markdown}
                  </pre>
                </div>
              ) : (
                <>
                  <section>
                    <h3 className="font-mono text-[11px] uppercase tracking-wider text-faint">Summary</h3>
                    <p className="mt-1.5 text-[13px] leading-relaxed text-paper/90">
                      {detail.concept.summary ||
                        "No AI summary yet. Click Enrich with AI above to generate an explanation and attach reading links."}
                    </p>
                  </section>

                  <section>
                    <h3 className="font-mono text-[11px] uppercase tracking-wider text-faint">
                      Connected Concepts ({detail.neighbors.length})
                    </h3>
                    {detail.neighbors.length === 0 ? (
                      <p className="mt-1.5 text-[12px] text-mist">No linked concepts yet.</p>
                    ) : (
                      <div className="mt-2 flex flex-wrap gap-1.5">
                        {detail.neighbors.map((n) => (
                          <button
                            key={n.id}
                            type="button"
                            onClick={() => onSelect(n.id)}
                            className="border border-rule bg-panel px-2.5 py-1 text-[12px] text-brass hover:border-brass"
                          >
                            [[{n.name}]]
                          </button>
                        ))}
                      </div>
                    )}
                  </section>

                  <section>
                    <h3 className="font-mono text-[11px] uppercase tracking-wider text-faint">
                      AI Reading Materials ({detail.reading_links.length})
                    </h3>
                    {detail.reading_links.length === 0 ? (
                      <p className="mt-1.5 text-[12px] text-mist">
                        Click Enrich with AI to attach reading materials.
                      </p>
                    ) : (
                      <ul className="mt-2 space-y-2">
                        {detail.reading_links.map((item) => (
                          <li key={item.id} className="border border-rule bg-panel p-2.5">
                            <a
                              href={item.url}
                              target="_blank"
                              rel="noreferrer"
                              className="text-[13px] font-medium text-paper underline decoration-rule underline-offset-2 hover:decoration-brass"
                            >
                              {item.title}
                            </a>
                            <p className="mt-1 text-[12px] text-mist">{item.note}</p>
                          </li>
                        ))}
                      </ul>
                    )}
                  </section>

                  <section>
                    <h3 className="font-mono text-[11px] uppercase tracking-wider text-faint">
                      Where You Saw It ({detail.sightings.length})
                    </h3>
                    <ul className="mt-2 space-y-2">
                      {detail.sightings.map((s) => (
                        <li key={s.id} className="border border-rule bg-obsidian p-2.5 text-[12px]">
                          <div className="flex items-center justify-between gap-2">
                            <span className="font-semibold text-paper">{s.app_name}</span>
                            <span className="truncate font-mono text-[10px] text-faint">{s.window_title}</span>
                          </div>
                          <p className="mt-1 leading-relaxed text-mist">"{s.snippet}"</p>
                        </li>
                      ))}
                    </ul>
                  </section>
                </>
              )}
            </div>
          </div>
        ) : null}
      </aside>
    </div>
  );
}
