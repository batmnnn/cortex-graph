import { useCallback, useEffect, useState } from "react";
import { api, errorMessage } from "../api";
import { formatFixed } from "../lib/format";
import { useStudio } from "../studio";
import type { BridgeOpportunity, KnowledgeDebtItem } from "../types";
import { NodeIdentity } from "./badges";
import { Button } from "./ui";

export function DebtView() {
  const { refresh, selectNode, setView, pushToast } = useStudio();
  const [debt, setDebt] = useState<KnowledgeDebtItem[] | null>(null);
  const [holes, setHoles] = useState<BridgeOpportunity[] | null>(null);
  const [debtError, setDebtError] = useState<string | null>(null);
  const [holeError, setHoleError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [pendingId, setPendingId] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    const controller = new AbortController();
    const [debtResult, holeResult] = await Promise.allSettled([api.debt(controller.signal), api.holes(controller.signal)]);
    if (debtResult.status === "fulfilled") {
      setDebt([...debtResult.value].sort((a, b) => b.debt_score - a.debt_score));
      setDebtError(null);
    } else {
      setDebt(null);
      setDebtError(errorMessage(debtResult.reason));
    }
    if (holeResult.status === "fulfilled") {
      setHoles([...holeResult.value].sort((a, b) => b.betweenness_score - a.betweenness_score));
      setHoleError(null);
    } else {
      setHoles(null);
      setHoleError(errorMessage(holeResult.reason));
    }
    setLoading(false);
    return () => controller.abort();
  }, []);

  useEffect(() => {
    const controller = new AbortController();
    setLoading(true);
    Promise.allSettled([api.debt(controller.signal), api.holes(controller.signal)])
      .then(([debtResult, holeResult]) => {
        if (controller.signal.aborted) return;
        if (debtResult.status === "fulfilled") {
          setDebt([...debtResult.value].sort((a, b) => b.debt_score - a.debt_score));
          setDebtError(null);
        } else {
          setDebt(null);
          setDebtError(errorMessage(debtResult.reason));
        }
        if (holeResult.status === "fulfilled") {
          setHoles([...holeResult.value].sort((a, b) => b.betweenness_score - a.betweenness_score));
          setHoleError(null);
        } else {
          setHoles(null);
          setHoleError(errorMessage(holeResult.reason));
        }
      })
      .finally(() => {
        if (!controller.signal.aborted) setLoading(false);
      });
    return () => controller.abort();
  }, [load]);

  async function promote(nodeId: string, name: string) {
    setPendingId(nodeId);
    try {
      const result = await api.promote(nodeId);
      pushToast({
        tone: "ok",
        title: "Promoted & enriched",
        detail: `${name} · ${result.vault_rel_path ?? "no vault path"}`,
      });
      await refresh({ silent: true });
      await load();
    } catch (err) {
      pushToast({ tone: "err", title: "Promote failed", detail: errorMessage(err) });
    } finally {
      setPendingId(null);
    }
  }

  function show(nodeId: string) {
    setView("graph");
    selectNode(nodeId, { frame: true });
  }

  return (
    <div className="h-full overflow-auto">
      <div className="flex flex-wrap items-end justify-between gap-3 px-5 py-4">
        <div>
          <h1 className="font-display text-[28px] leading-none text-paper">Knowledge debt & structural holes</h1>
          <p className="mt-2 max-w-2xl text-[14px] leading-relaxed text-mist">
            Concepts you keep meeting without mastering, and frontier nodes that would connect separate clusters.
          </p>
        </div>
        <Button onClick={() => void load()} disabled={loading}>
          {loading ? "Refreshing…" : "Refresh"}
        </Button>
      </div>
      <div className="grid gap-4 px-5 pb-8 lg:grid-cols-2">
        <section>
          <h2 className="mb-2 text-[13px] font-medium text-paper">Knowledge debt</h2>
          {debtError && <p className="border border-clay/60 px-3 py-2 text-[13px] text-clay">{debtError}</p>}
          {!debtError && debt && debt.length === 0 && (
            <p className="border border-rule px-3 py-4 text-[13px] text-mist">No debt right now. Terms you meet often and still have not learned will land here.</p>
          )}
          <ul className="space-y-2">
            {(debt ?? []).map((item) => (
              <li key={item.node.node_id} className="border border-rule bg-panel p-3">
                <div className="flex items-start justify-between gap-3">
                  <NodeIdentity node={item.node} />
                  <div className="shrink-0 text-right">
                    <div className="font-mono text-[13px] text-brass">{formatFixed(item.debt_score, 3)}</div>
                    <div className="text-[10px] text-faint">debt</div>
                  </div>
                </div>
                <p className="mt-2 text-[13px] leading-relaxed text-mist">{item.reason}</p>
                <div className="mt-2 font-mono text-[10px] text-faint">
                  {item.node.sighting_count} sightings · {item.node.distinct_apps_count} apps
                </div>
                <div className="mt-3 flex gap-2">
                  <Button variant="primary" disabled={pendingId !== null} onClick={() => void promote(item.node.node_id, item.node.display_name)}>
                    {pendingId === item.node.node_id ? "Promoting…" : "Promote & Enrich"}
                  </Button>
                  <Button onClick={() => show(item.node.node_id)}>Show on graph</Button>
                </div>
              </li>
            ))}
          </ul>
        </section>
        <section>
          <h2 className="mb-2 text-[13px] font-medium text-paper">Structural holes</h2>
          {holeError && <p className="border border-clay/60 px-3 py-2 text-[13px] text-clay">{holeError}</p>}
          {!holeError && holes && holes.length === 0 && (
            <p className="border border-rule px-3 py-4 text-[13px] text-mist">No bridge opportunities. High-betweenness frontier nodes will show up here.</p>
          )}
          <ul className="space-y-2">
            {(holes ?? []).map((item) => (
              <li key={item.node.node_id} className="border border-rule bg-panel p-3">
                <div className="flex items-start justify-between gap-3">
                  <NodeIdentity node={item.node} />
                  <div className="shrink-0 text-right">
                    <div className="font-mono text-[13px] text-paper">{formatFixed(item.betweenness_score, 3)}</div>
                    <div className="text-[10px] text-faint">betweenness</div>
                  </div>
                </div>
                <p className="mt-2 text-[13px] leading-relaxed text-mist">{item.bridge_rationale}</p>
                {item.connected_clusters.length > 0 && (
                  <div className="mt-2 flex flex-wrap gap-1">
                    {item.connected_clusters.map((cluster) => (
                      <span key={cluster} className="border border-rule px-1.5 py-0.5 font-mono text-[10px] text-mist">
                        {cluster}
                      </span>
                    ))}
                  </div>
                )}
                <div className="mt-3 flex gap-2">
                  <Button variant="primary" disabled={pendingId !== null} onClick={() => void promote(item.node.node_id, item.node.display_name)}>
                    {pendingId === item.node.node_id ? "Promoting…" : "Promote & Enrich"}
                  </Button>
                  <Button onClick={() => show(item.node.node_id)}>Show on graph</Button>
                </div>
              </li>
            ))}
          </ul>
        </section>
      </div>
    </div>
  );
}
