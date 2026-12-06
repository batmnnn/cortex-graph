import { useCallback, useEffect, useMemo, useState } from "react";
import { api, errorMessage } from "../api";
import { formatCount, formatUsd, formatWhen, prettyJson } from "../lib/format";
import { useStudio } from "../studio";
import type { AuditEntryRecord, ForgetStats } from "../types";
import { Button } from "./ui";

export function AuditView() {
  const { graph, refresh, selectNode, setView, pushToast } = useStudio();
  const [rows, setRows] = useState<AuditEntryRecord[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [openId, setOpenId] = useState<string | null>(null);
  const [filter, setFilter] = useState("");
  const [minutes, setMinutes] = useState("15");
  const [domain, setDomain] = useState("");
  const [pending, setPending] = useState<"time" | "domain" | null>(null);
  const [forgetError, setForgetError] = useState<string | null>(null);
  const [lastForget, setLastForget] = useState<ForgetStats | null>(null);

  const load = useCallback(async (signal?: AbortSignal) => {
    setLoading(true);
    try {
      const next = await api.audit(signal);
      setRows([...next].sort((a, b) => b.sent_at - a.sent_at));
      setError(null);
    } catch (err) {
      if (err instanceof DOMException && err.name === "AbortError") return;
      setError(errorMessage(err));
    } finally {
      if (!signal?.aborted) setLoading(false);
    }
  }, []);

  useEffect(() => {
    const controller = new AbortController();
    void load(controller.signal);
    return () => controller.abort();
  }, [load]);

  const visible = useMemo(() => {
    const text = filter.trim().toLowerCase();
    if (!rows) return [];
    if (!text) return rows;
    return rows.filter((row) => {
      const hay = `${row.provider} ${row.model_name ?? ""} ${row.node_id ?? ""} ${row.payload_json}`.toLowerCase();
      return hay.includes(text);
    });
  }, [rows, filter]);

  async function forgetMinutes() {
    const value = Math.round(Number(minutes));
    if (!Number.isFinite(value) || value <= 0) {
      setForgetError("Enter a positive number of minutes.");
      return;
    }
    setPending("time");
    setForgetError(null);
    try {
      const stats = await api.forget({ minutes: value });
      setLastForget(stats);
      pushToast({
        tone: "ok",
        title: `Forgot last ${value} min`,
        detail: `${stats.observations_deleted} observations · ${stats.orphan_radar_deleted} orphan radar nodes`,
      });
      await refresh({ silent: true });
      await load();
    } catch (err) {
      setForgetError(errorMessage(err));
    } finally {
      setPending(null);
    }
  }

  async function forgetDomain() {
    const value = domain.trim();
    if (!value) {
      setForgetError("Enter an app bundle id or domain.");
      return;
    }
    setPending("domain");
    setForgetError(null);
    try {
      const stats = await api.forget({ domain_or_app: value });
      setLastForget(stats);
      pushToast({
        tone: "ok",
        title: "Forgot sightings",
        detail: `${value} · ${stats.observations_deleted} observations · ${stats.orphan_radar_deleted} orphan radar nodes`,
      });
      await refresh({ silent: true });
      await load();
    } catch (err) {
      setForgetError(errorMessage(err));
    } finally {
      setPending(null);
    }
  }

  const spend = graph?.stats;

  return (
    <div className="h-full overflow-auto">
      <div className="px-5 py-4">
        <h1 className="font-display text-[28px] leading-none text-paper">Privacy & outbound audit</h1>
        <p className="mt-2 max-w-2xl text-[14px] leading-relaxed text-mist">
          Every cloud payload that left this machine, plus retroactive amnesia for recent sightings.
        </p>
        {spend && (
          <p className="mt-2 font-mono text-[12px] text-paper">
            API spend {formatUsd(spend.monthly_spend_usd)} / {formatUsd(spend.monthly_budget_usd)} · {formatCount(rows?.length)} audit {rows?.length === 1 ? "row" : "rows"}
          </p>
        )}
      </div>

      <section className="mx-5 border border-rule bg-panel p-3">
        <h2 className="text-[13px] font-medium text-paper">Retroactive amnesia</h2>
        <div className="mt-3 flex flex-wrap items-end gap-3">
          <label className="text-[12px] text-mist">
            Minutes
            <input className="field mt-1 w-24" inputMode="numeric" value={minutes} onChange={(event) => setMinutes(event.target.value)} />
          </label>
          <Button disabled={pending !== null} onClick={() => void forgetMinutes()}>
            {pending === "time" ? "Forgetting…" : `Forget last ${minutes || "15"} min`}
          </Button>
          <label className="min-w-[220px] flex-1 text-[12px] text-mist">
            App or domain
            <input
              className="field mt-1"
              placeholder="com.1password.1password or arxiv.org"
              value={domain}
              onChange={(event) => setDomain(event.target.value)}
            />
          </label>
          <Button variant="danger" disabled={pending !== null} onClick={() => void forgetDomain()}>
            {pending === "domain" ? "Forgetting…" : "Forget app or domain"}
          </Button>
        </div>
        {forgetError && <p className="mt-2 text-[12px] text-clay">{forgetError}</p>}
        {lastForget && (
          <p className="mt-2 text-[12px] text-mist">
            Deleted {lastForget.observations_deleted} observations · removed {lastForget.orphan_radar_deleted} orphan radar nodes.
          </p>
        )}
      </section>

      <div className="flex items-center justify-between gap-3 px-5 py-3">
        <input className="field max-w-sm" placeholder="Filter provider, model, node, payload" value={filter} onChange={(event) => setFilter(event.target.value)} />
        <Button onClick={() => void load()} disabled={loading}>
          {loading ? "Refreshing…" : "Refresh"}
        </Button>
      </div>

      {error && <p className="mx-5 border border-clay/60 px-3 py-2 text-[13px] text-clay">{error}</p>}
      {!error && rows && rows.length === 0 && (
        <p className="mx-5 border border-rule px-3 py-4 text-[13px] text-mist">No outbound calls recorded. Enrichment payloads will appear here.</p>
      )}

      <div className="mx-5 mb-8 overflow-auto border border-rule">
        <table className="w-full min-w-[760px] border-collapse text-left text-[12px]">
          <thead className="bg-obsidian text-faint">
            <tr>
              {["When", "Provider", "Model", "Node", "Tokens", "Cost", ""].map((label) => (
                <th key={label || "expand"} className="border-b border-rule px-2 py-2 font-medium">
                  {label}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {visible.map((row) => {
              const open = openId === row.audit_id;
              return (
                <tr key={row.audit_id} className="border-t border-rule align-top">
                  <td className="px-2 py-2 font-mono text-[11px] text-mist">{formatWhen(row.sent_at)}</td>
                  <td className="px-2 py-2 text-paper">{row.provider}</td>
                  <td className="px-2 py-2 text-mist">{row.model_name ?? "—"}</td>
                  <td className="px-2 py-2">
                    {row.node_id ? (
                      <button
                        type="button"
                        className="text-left font-mono text-[11px] text-brass hover:underline"
                        onClick={() => {
                          setView("graph");
                          selectNode(row.node_id as string, { frame: true });
                        }}
                      >
                        {row.node_id}
                      </button>
                    ) : (
                      <span className="text-faint">—</span>
                    )}
                  </td>
                  <td className="px-2 py-2 font-mono text-[11px] text-mist">
                    {row.input_tokens} in · {row.output_tokens} out
                  </td>
                  <td className="px-2 py-2 font-mono text-[11px] text-paper">{formatUsd(row.estimated_cost_usd)}</td>
                  <td className="px-2 py-2">
                    <button type="button" className="text-mist hover:text-paper" onClick={() => setOpenId(open ? null : row.audit_id)} aria-expanded={open}>
                      {open ? "Hide" : "Payload"}
                    </button>
                    {open && (
                      <pre className="mt-2 max-h-72 max-w-xl overflow-auto bg-obsidian p-2 font-mono text-[11px] leading-relaxed text-mist">
                        {prettyJson(row.payload_json)}
                      </pre>
                    )}
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
    </div>
  );
}
