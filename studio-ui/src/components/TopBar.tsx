import { useEffect, useId, useRef, useState } from "react";
import { api, apiBaseLabel, errorMessage } from "../api";
import { formatCount, formatUsd } from "../lib/format";
import { MASTERY_COLOR } from "../lib/ontology";
import { useStudio } from "../studio";
import type { NodeRecord } from "../types";
import { TypeBadge } from "./badges";
import { Button, cx } from "./ui";

function Stat({ label, value }: { label: string; value: string }) {
  return (
    <div className="min-w-[4.5rem] border-r border-rule px-2 py-1 last:border-r-0">
      <div className="font-mono text-[13px] leading-none text-paper">{value}</div>
      <div className="mt-1 text-[10px] leading-none text-faint">{label}</div>
    </div>
  );
}

export function TopBar() {
  const { graph, online, sample, refreshedAt, setView, selectNode, busy, seedDemo, syncVault } = useStudio();
  const stats = graph?.stats;
  const inputRef = useRef<HTMLInputElement>(null);
  const rootRef = useRef<HTMLDivElement>(null);
  const listId = useId();
  const [query, setQuery] = useState("");
  const [open, setOpen] = useState(false);
  const [hits, setHits] = useState<NodeRecord[]>([]);
  const [searchError, setSearchError] = useState<string | null>(null);
  const [searching, setSearching] = useState(false);
  const [active, setActive] = useState(0);
  const [fallback, setFallback] = useState(false);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "k") {
        event.preventDefault();
        inputRef.current?.focus();
        inputRef.current?.select();
        setOpen(true);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  useEffect(() => {
    if (!open) return;
    const onPointer = (event: PointerEvent) => {
      if (!rootRef.current?.contains(event.target as Node)) setOpen(false);
    };
    window.addEventListener("pointerdown", onPointer);
    return () => window.removeEventListener("pointerdown", onPointer);
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const text = query.trim();
    if (!text) {
      setHits([]);
      setSearchError(null);
      setFallback(false);
      setSearching(false);
      return;
    }
    const controller = new AbortController();
    const timer = window.setTimeout(() => {
      setSearching(true);
      api
        .search(text, controller.signal)
        .then((rows) => {
          setHits(rows.slice(0, 12));
          setActive(0);
          setSearchError(null);
          setFallback(false);
        })
        .catch((err: unknown) => {
          if (err instanceof DOMException && err.name === "AbortError") return;
          const local = (graph?.nodes ?? [])
            .filter((node) => {
              const hay = `${node.display_name} ${node.canonical_key} ${node.domain_tag ?? ""}`.toLowerCase();
              return hay.includes(text.toLowerCase());
            })
            .slice(0, 12);
          setHits(local);
          setActive(0);
          setFallback(true);
          setSearchError(errorMessage(err));
        })
        .finally(() => setSearching(false));
    }, 160);
    return () => {
      window.clearTimeout(timer);
      controller.abort();
    };
  }, [query, open, graph]);

  function choose(node: NodeRecord | undefined) {
    if (!node) return;
    setOpen(false);
    setView("graph");
    selectNode(node.node_id, { frame: true });
  }

  const spend = stats
    ? `${formatUsd(stats.monthly_spend_usd)} / ${formatUsd(stats.monthly_budget_usd)}`
    : "—";

  return (
    <header className="shrink-0 border-b border-rule bg-graphite">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2 px-3 py-2">
        <div className="flex min-w-[220px] items-center gap-2.5 pr-2">
          <svg viewBox="0 0 22 22" className="h-[22px] w-[22px] shrink-0" aria-hidden>
            <rect x="0.75" y="0.75" width="20.5" height="20.5" fill="none" stroke="#c6a36a" />
            <circle cx="7" cy="14" r="1.7" fill="#f3efe6" />
            <circle cx="15" cy="8" r="1.7" fill="#c6a36a" />
            <circle cx="15.2" cy="15" r="1.2" fill="none" stroke="#a7ada6" />
            <path d="M8.6 13.1 13.3 9.1M8.7 14.3 13.6 14.8" stroke="#8d938c" strokeWidth="1" />
          </svg>
          <div className="min-w-0 leading-tight" aria-label="Cortex OS · Knowledge Graph Base">
            <div className="truncate font-display text-[17px] text-paper">
              Cortex OS <span className="text-mist">·</span>{" "}
              <span className="italic">Knowledge Graph Base</span>
            </div>
            <div className="mt-0.5 flex items-center gap-1.5 font-mono text-[10px] text-faint">
              <span
                className={cx("inline-block h-1.5 w-1.5", online ? "bg-sage" : sample ? "bg-brass" : "bg-clay")}
                title={online ? `Live · ${apiBaseLabel}` : sample ? "Sample graph" : `Offline · ${apiBaseLabel}`}
              />
              {online ? "Live" : sample ? "Sample" : "Offline"}
              {refreshedAt ? ` · ${new Date(refreshedAt).toLocaleTimeString()}` : ""}
            </div>
          </div>
        </div>

        <div className="flex max-w-full flex-wrap items-stretch border border-rule">
          <Stat label="Nodes" value={formatCount(stats?.total_nodes)} />
          <Stat label="Typed edges" value={formatCount(stats?.total_edges)} />
          <Stat label="Promoted" value={formatCount(stats?.promoted_nodes)} />
          <Stat label="Mastered" value={formatCount(stats?.mastered_nodes)} />
          <Stat label="API spend" value={spend} />
        </div>

        <div ref={rootRef} data-search-root="" data-search-open={open ? "true" : undefined} className="relative w-full basis-full md:min-w-[220px] md:flex-1 md:basis-auto">
          <input
            ref={inputRef}
            value={query}
            role="combobox"
            aria-expanded={open}
            aria-controls={listId}
            aria-autocomplete="list"
            aria-activedescendant={open && hits[active] ? `${listId}-${hits[active].node_id}` : undefined}
            placeholder="Search the graph"
            className="field pr-14"
            onChange={(event) => {
              setQuery(event.target.value);
              setOpen(true);
            }}
            onFocus={() => setOpen(true)}
            onKeyDown={(event) => {
              if (event.key === "ArrowDown") {
                event.preventDefault();
                setActive((index) => Math.min(hits.length - 1, index + 1));
              } else if (event.key === "ArrowUp") {
                event.preventDefault();
                setActive((index) => Math.max(0, index - 1));
              } else if (event.key === "Enter") {
                event.preventDefault();
                choose(hits[active]);
              } else if (event.key === "Escape") {
                setOpen(false);
                inputRef.current?.blur();
              }
            }}
          />
          <span className="pointer-events-none absolute right-2 top-1/2 -translate-y-1/2">
            <kbd className="kbd">⌘K</kbd>
          </span>
          {open && (query.trim() || searchError) && (
            <div className="absolute left-0 right-0 top-[calc(100%+4px)] z-40 border border-rule bg-panel shadow-drawer">
              <ul id={listId} role="listbox" className="max-h-80 overflow-auto py-1">
                {searching && <li className="px-3 py-2 text-[12px] text-faint">Searching…</li>}
                {!searching && hits.length === 0 && (
                  <li className="px-3 py-2 text-[12px] text-mist">
                    {searchError ? "No loaded nodes match." : "No nodes match."}
                  </li>
                )}
                {hits.map((node, index) => (
                  <li key={node.node_id} role="option" aria-selected={index === active} id={`${listId}-${node.node_id}`}>
                    <button
                      type="button"
                      className={cx(
                        "flex w-full items-center gap-2 px-3 py-1.5 text-left",
                        index === active ? "bg-raised" : "hover:bg-raised",
                      )}
                      onMouseEnter={() => setActive(index)}
                      onClick={() => choose(node)}
                    >
                      <span className="h-2 w-2 shrink-0" style={{ background: MASTERY_COLOR[node.mastery_state] }} />
                      <span className="min-w-0 flex-1 truncate text-[13px] text-paper">{node.display_name}</span>
                      <TypeBadge type={node.node_type} />
                    </button>
                  </li>
                ))}
              </ul>
              {(fallback || searchError) && (
                <div className="border-t border-rule px-3 py-1.5 text-[11px] text-clay">
                  {fallback ? "Search endpoint failed. Showing nodes already loaded." : searchError}
                </div>
              )}
            </div>
          )}
        </div>

        <div className="flex items-center gap-2">
          <Button onClick={() => void syncVault()} disabled={busy !== null}>
            {busy === "sync" ? "Syncing…" : "Sync Vault"}
          </Button>
          <Button variant="primary" onClick={() => void seedDemo()} disabled={busy !== null}>
            {busy === "seed" ? "Seeding…" : "Seed Demo Sessions"}
          </Button>
        </div>
      </div>
    </header>
  );
}
