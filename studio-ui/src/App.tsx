import { useCallback, useEffect, useState } from "react";
import { api, dataSource } from "./api";
import { CaptureView } from "./components/CaptureView";
import { GraphView } from "./components/GraphView";
import { PrivacyView } from "./components/PrivacyView";
import { VaultView } from "./components/VaultView";
import type { GraphSnapshot } from "./types";

type Tab = "graph" | "capture" | "vault" | "privacy";

const TABS: Array<{ id: Tab; label: string }> = [
  { id: "graph", label: "Knowledge Graph" },
  { id: "capture", label: "Capture" },
  { id: "vault", label: "Obsidian Vault" },
  { id: "privacy", label: "Privacy" },
];

export function App() {
  const [tab, setTab] = useState<Tab>("graph");
  const [graph, setGraph] = useState<GraphSnapshot | null>(null);
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [mode, setMode] = useState<"unknown" | "live" | "sample">("unknown");
  const [toast, setToast] = useState<string | null>(null);

  const showToast = useCallback((message: string) => {
    setToast(message);
    window.setTimeout(() => {
      setToast((curr) => (curr === message ? null : curr));
    }, 3500);
  }, []);

  const refresh = useCallback(async () => {
    const next = await api.graph();
    setGraph(next);
    setMode(dataSource());
    setSelectedId((prev) =>
      prev && next.concepts.some((c) => c.id === prev) ? prev : next.concepts[0]?.id ?? null,
    );
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  async function handleReset() {
    const next = await api.resetDemo();
    setGraph(next);
    setSelectedId(next.concepts[0]?.id ?? null);
    showToast("Reset to the 8-concept demo knowledge graph");
  }

  return (
    <div className="flex h-full min-h-0 flex-col bg-obsidian text-paper">
      <header className="flex shrink-0 flex-wrap items-center justify-between gap-3 border-b border-rule bg-graphite px-4 py-2.5">
        <div className="flex items-center gap-3">
          <div className="flex h-7 w-7 items-center justify-center border border-brass bg-obsidian font-mono text-[12px] font-semibold text-brass">
            C
          </div>
          <div>
            <div className="font-display text-[17px] leading-none text-paper">Cortex</div>
            <div className="mt-0.5 text-[11px] text-mist">Desktop Knowledge Graph & Obsidian Sync</div>
          </div>
        </div>

        <nav className="flex items-center gap-1" aria-label="Main views">
          {TABS.map((t) => (
            <button
              key={t.id}
              type="button"
              onClick={() => setTab(t.id)}
              className={`border px-3 py-1.5 text-[12px] font-medium ${
                tab === t.id
                  ? "border-brass bg-panel text-brass"
                  : "border-transparent text-mist hover:text-paper"
              }`}
            >
              {t.label}
            </button>
          ))}
        </nav>

        <div className="flex items-center gap-2">
          <span
            className="inline-flex items-center gap-1.5 border border-rule bg-panel px-2.5 py-1 font-mono text-[11px] text-paper"
            title={mode === "live" ? "Connected to local Rust cortex-server" : "Running on built-in browser demo data"}
          >
            <span className={`inline-block h-1.5 w-1.5 rounded-full ${mode === "live" ? "bg-sage" : "bg-brass"}`} />
            {mode === "live" ? "Local Server" : "Demo Mode"}
          </span>
          <button
            type="button"
            onClick={() => void handleReset()}
            className="border border-rule px-2.5 py-1 text-[11px] text-mist hover:border-ruleStrong hover:text-paper"
          >
            Reset Demo
          </button>
        </div>
      </header>

      {mode === "sample" && (
        <div className="shrink-0 border-b border-rule bg-panel px-4 py-1.5 text-[12px] text-mist">
          Demo Mode: no local Mac server is connected, so Capture, Rare-Term Filtering, Obsidian Markdown, and AI
          reading notes run directly in your browser.
        </div>
      )}

      <main className="min-h-0 flex-1 overflow-y-auto">
        {!graph ? (
          <div className="p-8 text-center text-[13px] text-mist">Loading knowledge graph…</div>
        ) : tab === "graph" ? (
          <GraphView
            graph={graph}
            selectedId={selectedId}
            onSelect={setSelectedId}
            onRefresh={refresh}
            onToast={showToast}
          />
        ) : tab === "capture" ? (
          <CaptureView
            onCaptured={async (id) => {
              await refresh();
              if (id) setSelectedId(id);
            }}
            onJumpToNode={(id) => {
              setSelectedId(id);
              setTab("graph");
            }}
          />
        ) : tab === "vault" ? (
          <VaultView onToast={showToast} />
        ) : (
          <PrivacyView onToast={showToast} />
        )}
      </main>

      {toast && (
        <div className="fixed bottom-4 right-4 z-50 border border-brass bg-panel px-4 py-2.5 text-[13px] text-paper shadow-drawer">
          {toast}
        </div>
      )}
    </div>
  );
}
