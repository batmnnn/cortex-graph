import { useMemo, useState } from "react";
import { api, errorMessage } from "../api";
import { MASTERY_COLOR, MASTERY_LABEL } from "../lib/ontology";
import { useStudio } from "../studio";
import type { NodeRecord } from "../types";
import { MasteryBadge, TypeBadge } from "./badges";
import { Button } from "./ui";

function stepRole(node: NodeRecord, index: number, last: number): string {
  if (index === last) return "Target";
  if (index === 0 && (node.mastery_state === "mastered" || node.mastery_state === "applied")) return "Mastered anchor";
  if (node.mastery_state === "mastered" || node.mastery_state === "applied") return "Already known";
  return "Missing prerequisite";
}

export function PathView() {
  const { graph, path, pathTargetId, setPath, selectNode, setView, pushToast } = useStudio();
  const [query, setQuery] = useState("");
  const [loadingId, setLoadingId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [exporting, setExporting] = useState(false);
  const [exported, setExported] = useState<{ rel_path: string; canvas_json: string } | null>(null);

  const nodes = useMemo(() => {
    const list = [...(graph?.nodes ?? [])].sort((a, b) => a.display_name.localeCompare(b.display_name));
    const text = query.trim().toLowerCase();
    if (!text) return list;
    return list.filter((node) => {
      const hay = `${node.display_name} ${node.canonical_key} ${node.domain_tag ?? ""}`.toLowerCase();
      return hay.includes(text);
    });
  }, [graph, query]);

  const shown = nodes.slice(0, 80);

  async function build(node: NodeRecord) {
    setLoadingId(node.node_id);
    setError(null);
    setExported(null);
    try {
      const chain = await api.learningPath(node.node_id);
      setPath(node.node_id, chain);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setLoadingId(null);
    }
  }

  async function exportCanvas() {
    if (!pathTargetId) return;
    setExporting(true);
    try {
      const result = await api.exportCanvas({ target_node_id: pathTargetId });
      setExported(result);
      pushToast({ tone: "ok", title: "Canvas exported", detail: result.rel_path });
    } catch (err) {
      pushToast({ tone: "err", title: "Canvas export failed", detail: errorMessage(err) });
    } finally {
      setExporting(false);
    }
  }

  const last = path ? path.length - 1 : -1;

  return (
    <div className="grid h-full min-h-0 lg:grid-cols-[320px_minmax(0,1fr)]">
      <div className="flex min-h-0 flex-col border-b border-rule lg:border-b-0 lg:border-r">
        <div className="px-4 py-4">
          <h1 className="font-display text-[26px] leading-none text-paper">Learning path</h1>
          <p className="mt-2 text-[13px] leading-relaxed text-mist">Pick a concept. The chain runs from a mastered anchor through missing prerequisites to the target.</p>
          <input className="field mt-3" placeholder="Filter concepts" value={query} onChange={(event) => setQuery(event.target.value)} />
        </div>
        <ul className="min-h-0 flex-1 overflow-auto px-2 pb-4">
          {!graph && <li className="px-2 py-2 text-[13px] text-mist">The graph has not loaded yet.</li>}
          {graph && shown.length === 0 && <li className="px-2 py-2 text-[13px] text-mist">No concepts match.</li>}
          {shown.map((node) => {
            const selected = node.node_id === pathTargetId;
            return (
              <li key={node.node_id}>
                <button
                  type="button"
                  className={`flex w-full items-center gap-2 px-2 py-1.5 text-left ${selected ? "bg-raised" : "hover:bg-panel"}`}
                  onClick={() => void build(node)}
                >
                  <span className="h-2 w-2 shrink-0" style={{ background: MASTERY_COLOR[node.mastery_state] }} />
                  <span className="min-w-0 flex-1 truncate text-[13px] text-paper">{node.display_name}</span>
                  <span className="font-mono text-[10px] text-faint">{MASTERY_LABEL[node.mastery_state]}</span>
                </button>
              </li>
            );
          })}
          {nodes.length > shown.length && (
            <li className="px-2 py-2 font-mono text-[10px] text-faint">Showing {shown.length} of {nodes.length}</li>
          )}
        </ul>
      </div>
      <div className="min-h-0 overflow-auto px-5 py-4">
        {!path && <p className="text-[14px] text-mist">Choose a concept to build its prerequisite chain.</p>}
        {error && <p className="mb-3 border border-clay/60 px-3 py-2 text-[13px] text-clay">{error}</p>}
        {loadingId && <p className="mb-3 text-[13px] text-mist">Building the path…</p>}
        {path && path.length === 0 && (
          <p className="text-[14px] text-mist">No prerequisite chain came back. The concept may already sit on the mastered frontier, or the graph has no prerequisite_of or extends links.</p>
        )}
        {path && path.length > 0 && (
          <div className="max-w-2xl">
            <div className="mb-4 flex flex-wrap items-center justify-between gap-2">
              <h2 className="font-display text-[24px] text-paper">{path[path.length - 1]?.display_name}</h2>
              <div className="flex gap-2">
                <Button
                  onClick={() => {
                    setView("graph");
                    if (pathTargetId) selectNode(pathTargetId, { frame: true });
                  }}
                >
                  Show on graph
                </Button>
                <Button variant="primary" disabled={!pathTargetId || exporting} onClick={() => void exportCanvas()}>
                  {exporting ? "Exporting…" : "Export .canvas"}
                </Button>
              </div>
            </div>
            <ol className="space-y-0">
              {path.map((node, index) => (
                <li key={`${node.node_id}-${index}`} className="grid grid-cols-[28px_minmax(0,1fr)] gap-3">
                  <div className="flex flex-col items-center">
                    <div className="flex h-7 w-7 items-center justify-center bg-brass font-mono text-[12px] text-ink">{index + 1}</div>
                    {index < last && <div className="w-px flex-1 bg-rule" />}
                  </div>
                  <div className={index < last ? "pb-4" : ""}>
                    <div className="text-[11px] text-brass">{stepRole(node, index, last)}</div>
                    <button type="button" className="text-left font-display text-[20px] leading-tight text-paper hover:text-brass" onClick={() => void build(node)}>
                      {node.display_name}
                    </button>
                    <div className="mt-1 flex flex-wrap gap-1.5">
                      <TypeBadge type={node.node_type} />
                      <MasteryBadge state={node.mastery_state} />
                      {node.domain_tag && <span className="font-mono text-[11px] text-mist">{node.domain_tag}</span>}
                    </div>
                    {node.summary_short && <p className="mt-1 text-[13px] leading-snug text-mist">{node.summary_short}</p>}
                  </div>
                </li>
              ))}
            </ol>
            {exported && (
              <div className="mt-4 border border-rule px-3 py-2">
                <div className="text-[13px] text-paper">Wrote {exported.rel_path}</div>
                <pre className="mt-2 max-h-64 overflow-auto font-mono text-[11px] leading-relaxed text-mist">{exported.canvas_json}</pre>
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
