import { useEffect, useMemo, useState } from "react";
import { api, errorMessage } from "../api";
import { agoFromDays, formatDuration, formatFixed, formatWhen, recallOf } from "../lib/format";
import { MarkdownView, splitNote } from "../lib/markdown";
import {
  ATTENTION_LABEL,
  CAPTURE_LABEL,
  ENRICHMENT_LABEL,
  PROVENANCE_LABEL,
  READING_RUNGS,
  RELATION_COLOR,
  RELATION_LABEL,
  RUNG_BLURB,
  RUNG_LABEL,
  verificationTone,
} from "../lib/ontology";
import { useStudio } from "../studio";
import type { EdgeRecord, GraphNeighborhood, NodeRecord, NoteMarkdown, ReadingRung } from "../types";
import { NodeIdentity } from "./badges";
import { Badge, Button, Meter, SectionLabel, cx } from "./ui";

type TabId = "overview" | "reading" | "note" | "provenance";

const TABS: { id: TabId; label: string }[] = [
  { id: "overview", label: "Overview & Graph" },
  { id: "reading", label: "Reading Ladder" },
  { id: "note", label: "Obsidian Note" },
  { id: "provenance", label: "Provenance" },
];

function otherId(edge: EdgeRecord, center: string): string {
  return edge.source_node_id === center ? edge.target_node_id : edge.source_node_id;
}

function HalfLife({ node }: { node: NodeRecord }) {
  const { recall, deltaDays, stability, anchor } = recallOf(node);
  const tone = recall >= 0.7 ? "sage" : recall >= 0.45 ? "brass" : "clay";
  return (
    <div>
      <Meter
        label="Mastery half-life"
        value={recall}
        display={`${Math.round(recall * 100)}% recall`}
        tone={tone}
        hint={`R(t) = exp(−ln 2 · Δt / S) · S = ${formatFixed(stability, 1)} days · ${node.last_reviewed_at != null ? "last reviewed" : "last seen"} ${agoFromDays(deltaDays)}`}
      />
      <p className="mt-1 font-mono text-[10px] text-faint">Anchor {formatWhen(anchor)}</p>
      {recall < 0.45 && (
        <p className="mt-1 text-[12px] text-clay">Recall is under 0.45. This concept is fading.</p>
      )}
    </div>
  );
}

function PigSignals({ node }: { node: NodeRecord }) {
  return (
    <div className="space-y-2.5">
      <Meter label="PIG score" value={node.pig_score} display={formatFixed(node.pig_score, 3)} />
      <Meter label="Zipf rarity" value={node.zipf_rarity >= 0 && node.zipf_rarity <= 1 ? node.zipf_rarity : null} display={formatFixed(node.zipf_rarity, 3)} />
      <Meter label="Vault distance" value={node.vault_distance} display={formatFixed(node.vault_distance, 3)} />
      <Meter label="Mastery score" value={node.mastery_score} display={formatFixed(node.mastery_score, 3)} tone="sage" />
      <div className="grid grid-cols-3 gap-2 border border-rule px-2 py-2 font-mono text-[11px] text-mist">
        <div>
          <div className="text-paper">{node.sighting_count}</div>
          sightings
        </div>
        <div>
          <div className="text-paper">{node.distinct_apps_count}</div>
          apps
        </div>
        <div>
          <div className="text-paper">{formatDuration(node.total_dwell_sec)}</div>
          dwell
        </div>
      </div>
    </div>
  );
}

export function Inspector({ nodeId }: { nodeId: string }) {
  const { graph, selectNode, refresh, setPath, pushToast, setView } = useStudio();
  const [tab, setTab] = useState<TabId>("overview");
  const [neighborhood, setNeighborhood] = useState<GraphNeighborhood | null>(null);
  const [note, setNote] = useState<NoteMarkdown | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [noteError, setNoteError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [pending, setPending] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [reloadKey, setReloadKey] = useState(0);

  const preview = graph?.nodes.find((node) => node.node_id === nodeId) ?? neighborhood?.center ?? null;

  useEffect(() => {
    const controller = new AbortController();
    setLoading(true);
    setError(null);
    setNoteError(null);
    api
      .neighborhood(nodeId, controller.signal)
      .then((next) => {
        if (!controller.signal.aborted) setNeighborhood(next);
      })
      .catch((err: unknown) => {
        if (err instanceof DOMException && err.name === "AbortError") return;
        if (!controller.signal.aborted) {
          setNeighborhood(null);
          setError(errorMessage(err));
        }
      })
      .finally(() => {
        if (!controller.signal.aborted) setLoading(false);
      });
    api
      .markdown(nodeId, controller.signal)
      .then((next) => {
        if (!controller.signal.aborted) setNote(next);
      })
      .catch((err: unknown) => {
        if (err instanceof DOMException && err.name === "AbortError") return;
        if (!controller.signal.aborted) {
          setNote(null);
          setNoteError(errorMessage(err));
        }
      });
    return () => controller.abort();
  }, [nodeId, reloadKey]);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      if (document.querySelector("[data-search-open='true']")) return;
      const target = event.target;
      if (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) return;
      selectNode(null);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [selectNode]);

  const center = neighborhood?.center ?? preview;
  const names = useMemo(() => {
    const map = new Map<string, NodeRecord>();
    if (neighborhood) {
      map.set(neighborhood.center.node_id, neighborhood.center);
      for (const neighbor of neighborhood.neighbors) map.set(neighbor.node_id, neighbor);
    } else if (graph) {
      for (const node of graph.nodes) map.set(node.node_id, node);
    }
    return map;
  }, [neighborhood, graph]);

  async function run(name: string, task: () => Promise<void>) {
    setPending(name);
    setActionError(null);
    try {
      await task();
      await refresh({ silent: true });
      setReloadKey((value) => value + 1);
    } catch (err) {
      setActionError(errorMessage(err));
    } finally {
      setPending(null);
    }
  }

  const zones = note ? splitNote(note.markdown) : null;
  const bridges = (neighborhood?.edges ?? []).filter((edge) => edge.relation_type === "bridges_vault");

  function openWiki(name: string) {
    const hit = graph?.nodes.find((node) => node.display_name.toLowerCase() === name.toLowerCase());
    if (hit) selectNode(hit.node_id, { frame: true });
    else pushToast({ tone: "warn", title: "No graph node for that wikilink", detail: name });
  }

  return (
    <aside className="absolute inset-0 z-30 flex h-full w-full flex-col border-l border-rule bg-graphite shadow-drawer md:static md:inset-auto md:z-auto md:h-full md:w-[420px] md:max-w-[420px] md:shrink-0 md:shadow-none">
      <div className="flex items-start justify-between gap-3 border-b border-rule px-4 py-3">
        <div className="min-w-0">
          {center ? <NodeIdentity node={center} large /> : <div className="text-[13px] text-mist">Loading node…</div>}
          {center?.canonical_key && (
            <div className="mt-1 truncate font-mono text-[10px] text-faint">{center.canonical_key}</div>
          )}
        </div>
        <Button variant="quiet" onClick={() => selectNode(null)} aria-label="Close inspector">
          Close
        </Button>
      </div>
      <div className="flex shrink-0 flex-wrap gap-1 border-b border-rule px-2" role="tablist">
        {TABS.map((item) => (
          <button
            key={item.id}
            type="button"
            role="tab"
            aria-selected={tab === item.id}
            className={cx(
              "shrink-0 border-b-2 px-2 py-2 text-[12px]",
              tab === item.id ? "border-brass text-paper" : "border-transparent text-mist hover:text-paper",
            )}
            onClick={() => setTab(item.id)}
          >
            {item.label}
          </button>
        ))}
      </div>
      <div className="min-h-0 flex-1 overflow-auto px-4 py-4">
        {error && (
          <div className="mb-3 border border-clay/60 px-3 py-2 text-[13px] text-clay">
            {error}
            <div className="mt-2">
              <Button onClick={() => setReloadKey((value) => value + 1)}>Retry</Button>
            </div>
          </div>
        )}
        {loading && !center && <p className="text-[13px] text-mist">Loading the neighborhood…</p>}

        {tab === "overview" && center && (
          <div className="space-y-5">
            <section>
              <SectionLabel>10-second anchor</SectionLabel>
              <p className="mt-1 font-display text-[17px] leading-snug text-paper">
                {center.summary_short || "No anchor yet. Promote this concept to synthesize one."}
              </p>
              {center.sense_disambig && <p className="mt-1 text-[12px] text-mist">{center.sense_disambig}</p>}
            </section>

            <div className="flex flex-wrap gap-2">
              <Button
                variant="primary"
                disabled={pending !== null}
                onClick={() =>
                  void run("promote", async () => {
                    const result = await api.promote(nodeId);
                    pushToast({
                      tone: "ok",
                      title: "Promoted & enriched",
                      detail: `${result.vault_rel_path ?? "no vault path"} · ${ENRICHMENT_LABEL[result.enrichment_status]}`,
                    });
                  })
                }
              >
                {pending === "promote" ? "Promoting…" : "Promote & Enrich"}
              </Button>
              <Button
                disabled={pending !== null}
                onClick={() =>
                  void run("master", async () => {
                    await api.master(nodeId);
                    pushToast({ tone: "ok", title: "Marked mastered", detail: center.display_name });
                  })
                }
              >
                {pending === "master" ? "Saving…" : "Mark Mastered"}
              </Button>
              <Button
                variant="danger"
                disabled={pending !== null}
                onClick={() =>
                  void run("dismiss", async () => {
                    await api.dismiss(nodeId);
                    pushToast({ tone: "ok", title: "Dismissed", detail: center.display_name });
                  })
                }
              >
                {pending === "dismiss" ? "Dismissing…" : "Dismiss"}
              </Button>
              <Button
                disabled={pending !== null}
                onClick={() =>
                  void run("path", async () => {
                    const nodes = await api.learningPath(nodeId);
                    setPath(nodeId, nodes);
                    pushToast({
                      tone: "ok",
                      title: "Learning path highlighted",
                      detail: `${nodes.length} concept${nodes.length === 1 ? "" : "s"} on the graph`,
                    });
                  })
                }
              >
                {pending === "path" ? "Building…" : "Build Learning Path"}
              </Button>
            </div>
            {actionError && <p className="text-[12px] text-clay">{actionError}</p>}
            <div className="flex flex-wrap gap-1.5 text-[11px] text-mist">
              <Badge>Enrichment · {ENRICHMENT_LABEL[center.enrichment_status]}</Badge>
              {center.vault_rel_path && <span className="font-mono text-paper">{center.vault_rel_path}</span>}
            </div>

            <HalfLife node={center} />
            <section>
              <SectionLabel>PIG signals</SectionLabel>
              <div className="mt-2">
                <PigSignals node={center} />
              </div>
            </section>

            <section>
              <SectionLabel>Vault bridges</SectionLabel>
              {center.vault_bridge_md && (
                <p className="mt-2 border-l-2 border-brass pl-3 text-[13px] leading-relaxed text-paper">
                  {center.vault_bridge_md}
                </p>
              )}
              {bridges.length === 0 && !center.vault_bridge_md && (
                <p className="mt-1 text-[13px] text-faint">No bridges_vault edges yet.</p>
              )}
              <ul className="mt-2 space-y-1">
                {bridges.map((edge) => {
                  const id = otherId(edge, center.node_id);
                  const name = names.get(id)?.display_name ?? id;
                  return (
                    <li key={edge.edge_id}>
                      <button type="button" className="text-left text-[13px] text-paper hover:text-brass" onClick={() => selectNode(id, { frame: true })}>
                        {name}
                      </button>
                      {edge.rationale && <div className="text-[12px] text-mist">{edge.rationale}</div>}
                    </li>
                  );
                })}
              </ul>
            </section>

            {!!neighborhood?.aliases.length && (
              <section>
                <SectionLabel>Aliases</SectionLabel>
                <div className="mt-2 flex flex-wrap gap-1.5">
                  {neighborhood.aliases.map((alias) => (
                    <span key={alias.alias_id} className="border border-rule px-1.5 py-0.5 font-mono text-[11px] text-mist">
                      {alias.alias_display}
                    </span>
                  ))}
                </div>
              </section>
            )}

            <section>
              <SectionLabel>Typed neighborhood</SectionLabel>
              {loading && <p className="mt-1 text-[12px] text-faint">Loading edges…</p>}
              <ul className="mt-2 space-y-1.5">
                {(neighborhood?.edges ?? []).map((edge) => {
                  const outbound = edge.source_node_id === center.node_id;
                  const id = otherId(edge, center.node_id);
                  const name = names.get(id)?.display_name ?? id;
                  return (
                    <li key={edge.edge_id} className="border border-rule px-2 py-1.5">
                      <button type="button" className="flex w-full items-baseline gap-2 text-left" onClick={() => selectNode(id, { frame: true })}>
                        <span className="font-mono text-[11px]" style={{ color: RELATION_COLOR[edge.relation_type] }}>
                          {outbound ? "→" : "←"} {RELATION_LABEL[edge.relation_type]}
                        </span>
                        <span className="truncate text-[13px] text-paper">{name}</span>
                      </button>
                      <div className="mt-0.5 font-mono text-[10px] text-faint">
                        {PROVENANCE_LABEL[edge.provenance]} · w {formatFixed(edge.weight, 2)} · c {formatFixed(edge.confidence, 2)}
                      </div>
                    </li>
                  );
                })}
              </ul>
              <div className="mt-3">
                <Button variant="quiet" onClick={() => setView("path")}>
                  Open in learning path
                </Button>
              </div>
            </section>
          </div>
        )}

        {tab === "reading" && (
          <div className="space-y-4">
            {READING_RUNGS.map((rung, index) => (
              <RungBlock key={rung} rung={rung} index={index} items={neighborhood?.reading_items ?? []} />
            ))}
            {!loading && !neighborhood && <p className="text-[13px] text-mist">Neighborhood unavailable.</p>}
          </div>
        )}

        {tab === "note" && (
          <NoteTab
            note={note}
            zones={zones}
            noteError={noteError}
            loading={loading}
            pending={pending}
            onWiki={openWiki}
            onExport={() =>
              void run("canvas", async () => {
                const result = await api.exportCanvas({ target_node_id: nodeId });
                pushToast({ tone: "ok", title: "Canvas exported", detail: result.rel_path });
                setNote((current) => current);
                setActionError(null);
                window.sessionStorage.setItem("cortex:last-canvas", JSON.stringify(result));
              })
            }
          />
        )}

        {tab === "provenance" && (
          <ProvenanceTab observations={neighborhood?.recent_observations ?? []} loading={loading} />
        )}
      </div>
    </aside>
  );
}

function RungBlock({
  rung,
  index,
  items,
}: {
  rung: ReadingRung;
  index: number;
  items: GraphNeighborhood["reading_items"];
}) {
  const matches = items.filter((item) => item.rung === rung);
  return (
    <section className="border border-rule">
      <div className="flex items-baseline justify-between gap-3 border-b border-rule px-3 py-2">
        <div>
          <div className="font-mono text-[10px] text-faint">Rung {index + 1}</div>
          <div className="font-display text-[18px] text-paper">{RUNG_LABEL[rung]}</div>
        </div>
        <div className="text-right text-[11px] text-mist">{RUNG_BLURB[rung]}</div>
      </div>
      {matches.length === 0 && <p className="px-3 py-3 text-[13px] text-faint">No verified item on this rung yet.</p>}
      <ul>
        {matches.map((item) => {
          const tone = verificationTone(item.verification_status, item.http_status);
          const color = tone === "ok" ? "#8faf9c" : tone === "bad" ? "#d7a08c" : "#a7ada6";
          return (
            <li key={item.item_id} className="border-t border-rule px-3 py-2.5">
              <a href={item.url} target="_blank" rel="noreferrer" className="text-[14px] text-paper underline decoration-rule underline-offset-2 hover:decoration-brass">
                {item.title}
              </a>
              <div className="mt-1 text-[12px] text-mist">{item.venue}</div>
              <p className="mt-1 text-[13px] leading-snug text-paper/90">{item.why_relevant}</p>
              <div className="mt-2 flex flex-wrap items-center gap-1.5">
                <Badge color={color}>{item.verification_status || "unverified"}</Badge>
                {item.http_status != null && <span className="font-mono text-[10px] text-faint">HTTP {item.http_status}</span>}
                <span className="font-mono text-[10px] text-faint">{item.user_read_state}</span>
              </div>
            </li>
          );
        })}
      </ul>
    </section>
  );
}

function NoteTab({
  note,
  zones,
  noteError,
  loading,
  pending,
  onExport,
  onWiki,
}: {
  note: NoteMarkdown | null;
  zones: ReturnType<typeof splitNote> | null;
  noteError: string | null;
  loading: boolean;
  pending: string | null;
  onExport: () => void;
  onWiki: (name: string) => void;
}) {
  const [source, setSource] = useState(false);
  const [canvas, setCanvas] = useState<string | null>(null);
  useEffect(() => {
    const raw = window.sessionStorage.getItem("cortex:last-canvas");
    setCanvas(raw);
  }, [pending]);

  if (loading && !note) return <p className="text-[13px] text-mist">Loading the vault note…</p>;
  if (noteError) return <p className="text-[13px] text-clay">{noteError}</p>;
  if (!note || !zones) return <p className="text-[13px] text-mist">No note loaded.</p>;
  if (!note.rel_path && !note.markdown.trim()) {
    return <p className="text-[13px] leading-relaxed text-mist">This node has no vault file yet. Promote it to write a two-zone note.</p>;
  }
  let exported: { rel_path?: string; canvas_json?: string } | null = null;
  if (canvas) {
    try {
      exported = JSON.parse(canvas) as { rel_path?: string; canvas_json?: string };
    } catch {
      exported = null;
    }
  }
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="min-w-0 font-mono text-[11px] text-mist">{note.rel_path ?? "Unlinked"}</div>
        <div className="flex gap-2">
          <Button onClick={() => setSource((value) => !value)}>{source ? "Preview" : "Source"}</Button>
          <Button variant="primary" disabled={pending !== null} onClick={onExport}>
            {pending === "canvas" ? "Exporting…" : "Export .canvas"}
          </Button>
        </div>
      </div>
      {source ? (
        <pre className="overflow-auto border border-rule bg-obsidian p-3 font-mono text-[11px] leading-relaxed text-mist">{note.markdown}</pre>
      ) : (
        <>
          {zones.frontmatter != null && (
            <section>
              <SectionLabel>Properties</SectionLabel>
              <pre className="mt-2 overflow-auto border border-rule bg-obsidian p-3 font-mono text-[11px] leading-relaxed text-mist">{zones.frontmatter}</pre>
            </section>
          )}
          <section className="border border-rule">
            <div className="border-b border-rule px-3 py-1.5 text-[12px] text-brass">Zone 1 · Human</div>
            <div className="px-3 py-3">
              {zones.human ? <MarkdownView source={zones.human} onWiki={onWiki} /> : <p className="text-[13px] text-faint">Nothing above the managed fence.</p>}
            </div>
          </section>
          <section className="border border-rule">
            <div className="border-b border-rule px-3 py-1.5 text-[12px] text-mist">Zone 2 · cortex:managed</div>
            <div className="px-3 py-3">
              {zones.managed ? (
                <MarkdownView source={zones.managed} onWiki={onWiki} />
              ) : (
                <p className="text-[13px] text-faint">
                  {zones.hasFence ? "The managed zone is empty." : "This file has no cortex:managed fence."}
                </p>
              )}
            </div>
          </section>
        </>
      )}
      {exported?.rel_path && (
        <p className="text-[12px] text-mist">
          Last export <span className="font-mono text-paper">{exported.rel_path}</span>
        </p>
      )}
    </div>
  );
}

function ProvenanceTab({
  observations,
  loading,
}: {
  observations: GraphNeighborhood["recent_observations"];
  loading: boolean;
}) {
  const ordered = [...observations].sort((a, b) => b.observed_at - a.observed_at);
  if (loading && !ordered.length) return <p className="text-[13px] text-mist">Loading sightings…</p>;
  if (!ordered.length) return <p className="text-[13px] text-faint">No episodic sightings stored for this node.</p>;
  return (
    <ol className="space-y-3 border-l border-rule pl-4">
      {ordered.map((obs) => (
        <li key={obs.obs_id} className="relative">
          <span className="absolute -left-[21px] top-1.5 h-2 w-2 bg-brass" />
          <div className="flex flex-wrap items-baseline justify-between gap-2">
            <div className="text-[13px] text-paper">{obs.app_name}</div>
            <div className="font-mono text-[10px] text-faint">{formatWhen(obs.observed_at)}</div>
          </div>
          <div className="mt-0.5 text-[12px] text-mist">{obs.window_title_redacted || "Untitled window"}</div>
          <div className="mt-1 flex flex-wrap gap-1.5">
            <Badge>{ATTENTION_LABEL[obs.attention_role]}</Badge>
            <Badge>{CAPTURE_LABEL[obs.capture_tier]}</Badge>
            <span className="font-mono text-[10px] text-faint">{formatDuration(obs.dwell_sec)}</span>
            {obs.was_highlighted && <Badge color="#c6a36a">Highlighted</Badge>}
          </div>
          {obs.context_sentence && <p className="mt-1.5 text-[13px] leading-snug text-paper">{obs.context_sentence}</p>}
          <div className="mt-1 font-mono text-[10px] text-faint">
            {obs.app_bundle_id}
            {obs.source_locator ? ` · ${obs.source_locator}` : ""}
            {obs.switch_count ? ` · ${obs.switch_count} switches` : ""}
          </div>
        </li>
      ))}
    </ol>
  );
}

