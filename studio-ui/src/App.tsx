import { useCallback, useEffect, useMemo, useState } from "react";
import { api, dataSource } from "./api";
import { CaptureView } from "./components/CaptureView";
import { GraphView } from "./components/GraphView";
import { HomeView } from "./components/HomeView";
import { NoteView } from "./components/NoteView";
import { PrivacyView } from "./components/PrivacyView";
import type { ConceptDetail, GraphSnapshot, SessionSnapshot } from "./types";

type Leaf = "home" | "graph" | "note" | "capture" | "privacy";

function Icon({ d }: { d: string }) {
  return (
    <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" strokeWidth="1.7" aria-hidden>
      <path d={d} strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}

const ICONS = {
  home: "M3 10.5L12 3l9 7.5V20a1.5 1.5 0 0 1-1.5 1.5H15v-6h-6v6H4.5A1.5 1.5 0 0 1 3 20v-9.5z",
  files: "M3 7.5A2.5 2.5 0 0 1 5.5 5H10l2 2h6.5A2.5 2.5 0 0 1 21 9.5v8A2.5 2.5 0 0 1 18.5 20h-13A2.5 2.5 0 0 1 3 17.5v-10z",
  search: "M11 18a7 7 0 1 1 0-14 7 7 0 0 1 0 14z M20 20l-3.5-3.5",
  graph: "M7 17a2 2 0 1 0 0.01 0 M17 7a2 2 0 1 0 0.01 0 M17 17a1.6 1.6 0 1 0 0.01 0 M9 16.2 15.2 8.4 M9.1 17.2 15.4 17",
  edit: "M4 20h4l10.5-10.5a2.1 2.1 0 0 0-3-3L5 17v3z",
  gear: "M12 15.2a3.2 3.2 0 1 0 0-6.4 3.2 3.2 0 0 0 0 6.4z M12 3.5v2.2 M12 18.3V21 M4.8 6.4l1.6 1.6 M17.6 16l1.6 1.6 M3.5 12h2.2 M18.3 12H21 M4.8 17.6l1.6-1.6 M17.6 8l1.6-1.6",
  note: "M7 3.5h7l5 5V20a1.5 1.5 0 0 1-1.5 1.5h-10.5A1.5 1.5 0 0 1 5.5 20V5A1.5 1.5 0 0 1 7 3.5z M14 3.5V9h5.5",
};

export function App() {
  const [leaf, setLeaf] = useState<Leaf>("home");
  const [graph, setGraph] = useState<GraphSnapshot | null>(null);
  const [session, setSession] = useState<SessionSnapshot | null>(null);
  const [sessionBusy, setSessionBusy] = useState(false);
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [detail, setDetail] = useState<ConceptDetail | null>(null);
  const [query, setQuery] = useState("");
  const [folderOpen, setFolderOpen] = useState(true);
  const [leftOpen, setLeftOpen] = useState(false);
  const [rightOpen, setRightOpen] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [mode, setMode] = useState<"unknown" | "live" | "sample">("unknown");

  const notify = useCallback((message: string) => {
    setNotice(message);
    window.setTimeout(() => setNotice((current) => (current === message ? null : current)), 3200);
  }, []);

  const refresh = useCallback(async () => {
    const next = await api.graph();
    setGraph(next);
    setMode(dataSource());
    setSelectedId((prev) => (prev && next.concepts.some((concept) => concept.id === prev) ? prev : next.concepts[0]?.id ?? null));
  }, []);

  const refreshSession = useCallback(async () => {
    try {
      const next = await api.session();
      setSession((prev) => {
        if (prev && next.captures_count !== prev.captures_count) {
          void refresh();
        }
        return next;
      });
    } catch {
      // ignore transient poll errors
    }
  }, [refresh]);

  useEffect(() => {
    void refresh();
    void refreshSession();
  }, [refresh, refreshSession]);

  useEffect(() => {
    if (mode !== "live") return;
    const intervalMs = session?.active ? 2000 : 5000;
    const timer = window.setInterval(() => {
      void refreshSession();
      if (!session?.active) void refresh();
    }, intervalMs);
    return () => window.clearInterval(timer);
  }, [mode, session?.active, refresh, refreshSession]);

  async function handleStartCapture() {
    setSessionBusy(true);
    try {
      const next = await api.startSession();
      setSession(next);
      notify(next.watcher_error ? "Capture could not start — check Accessibility permission" : "Live capture started");
    } finally {
      setSessionBusy(false);
    }
  }

  async function handleStopCapture() {
    setSessionBusy(true);
    try {
      const next = await api.stopSession();
      setSession(next);
      await refresh();
      notify("Capture session stopped");
    } finally {
      setSessionBusy(false);
    }
  }

  useEffect(() => {
    const wide = window.matchMedia("(min-width: 900px)");
    const apply = () => {
      if (!wide.matches) {
        setLeftOpen(false);
        setRightOpen(false);
      }
    };
    apply();
    wide.addEventListener("change", apply);
    return () => wide.removeEventListener("change", apply);
  }, []);

  useEffect(() => {
    if (!selectedId) {
      setDetail(null);
      return;
    }
    let cancel = false;
    api.conceptDetail(selectedId).then((next) => {
      if (!cancel) setDetail(next);
    });
    return () => {
      cancel = true;
    };
  }, [selectedId, graph]);

  const files = useMemo(() => {
    const q = query.trim().toLowerCase();
    const list = graph?.concepts ?? [];
    const filtered = q ? list.filter((concept) => concept.name.toLowerCase().includes(q)) : list;
    return [...filtered].sort((a, b) => a.name.localeCompare(b.name));
  }, [graph, query]);

  function narrow() {
    return window.innerWidth < 900;
  }

  function openNote(id: number) {
    setSelectedId(id);
    setLeaf("note");
    if (narrow()) {
      setLeftOpen(false);
      setRightOpen(false);
    }
  }

  function showLeaf(next: Leaf) {
    setLeaf(next);
    if (narrow()) {
      setLeftOpen(false);
      setRightOpen(false);
    }
  }

  function openByName(name: string) {
    const found = graph?.concepts.find((concept) => concept.name.toLowerCase() === name.toLowerCase());
    if (found) openNote(found.id);
  }

  async function resetDemo() {
    const next = await api.resetDemo();
    setGraph(next);
    setSelectedId(next.concepts[0]?.id ?? null);
    setLeaf("note");
    notify("Demo vault reloaded");
  }

  const selected = graph?.concepts.find((concept) => concept.id === selectedId) ?? null;

  return (
    <div className="flex h-full min-h-0 flex-col">
    <div className="workspace min-h-0 flex-1">
      <aside className="workspace-ribbon" aria-label="Ribbon">
        <button type="button" className={`ribbon-btn ${leaf === "home" ? "is-active" : ""}`} title="Home" onClick={() => showLeaf("home")}>
          <Icon d={ICONS.home} />
        </button>
        <button type="button" className={`ribbon-btn ${leftOpen ? "is-active" : ""}`} title="Files" onClick={() => setLeftOpen((open) => !open)}>
          <Icon d={ICONS.files} />
        </button>
        <button type="button" className="ribbon-btn" title="Search files" onClick={() => { setLeftOpen(true); document.getElementById("file-search")?.focus(); }}>
          <Icon d={ICONS.search} />
        </button>
        <button type="button" className={`ribbon-btn ${leaf === "graph" ? "is-active" : ""}`} title="Graph view" onClick={() => showLeaf("graph")}>
          <Icon d={ICONS.graph} />
        </button>
        <button type="button" className={`ribbon-btn ${leaf === "capture" ? "is-active" : ""}`} title="Capture" onClick={() => showLeaf("capture")}>
          <Icon d={ICONS.edit} />
        </button>
        <div className="ribbon-spacer" />
        <button type="button" className={`ribbon-btn ${leaf === "privacy" ? "is-active" : ""}`} title="Settings" onClick={() => showLeaf("privacy")}>
          <Icon d={ICONS.gear} />
        </button>
      </aside>

      <div className="workspace-split">
        <aside className={`sidebar sidebar-left ${leftOpen ? "is-open" : ""}`}>
          <div className="view-header">
            <span>Files</span>
            <button type="button" aria-label="Hide files" onClick={() => setLeftOpen(false)}>
              ‹
            </button>
          </div>
          <input id="file-search" className="field nav-search" placeholder="Search files…" value={query} onChange={(event) => setQuery(event.target.value)} />
          <div className="nav-files">
            <button type="button" className="nav-folder" onClick={() => setFolderOpen((open) => !open)}>
              <span style={{ width: 12 }}>{folderOpen ? "▾" : "▸"}</span>
              <Icon d={ICONS.files} />
              Concepts
            </button>
            {folderOpen &&
              files.map((concept) => (
                <button
                  key={concept.id}
                  type="button"
                  className={`nav-file ${concept.id === selectedId && leaf === "note" ? "is-active" : ""}`}
                  onClick={() => openNote(concept.id)}
                >
                  <Icon d={ICONS.note} />
                  <span className="truncate">{concept.name}</span>
                </button>
              ))}
          </div>
        </aside>

        <section className="workspace-leaf">
          <div className="workspace-tabs" role="tablist">
            <button type="button" className={`workspace-tab ${leaf === "home" ? "is-active" : ""}`} onClick={() => showLeaf("home")}>
              <Icon d={ICONS.home} /> Home
              {session?.active && <span className="cx-dot live breathing" title="Capturing live" />}
            </button>
            <button type="button" className={`workspace-tab ${leaf === "graph" ? "is-active" : ""}`} onClick={() => showLeaf("graph")}>
              <Icon d={ICONS.graph} /> Graph view
            </button>
            {selected && (
              <button type="button" className={`workspace-tab ${leaf === "note" ? "is-active" : ""}`} onClick={() => setLeaf("note")}>
                <Icon d={ICONS.note} /> {selected.name}
              </button>
            )}
            {leaf === "capture" && (
              <button type="button" className="workspace-tab is-active">
                <Icon d={ICONS.edit} /> Capture
              </button>
            )}
            {leaf === "privacy" && (
              <button type="button" className="workspace-tab is-active">
                <Icon d={ICONS.gear} /> Settings
              </button>
            )}
            <div className="ml-auto flex items-center gap-2 pr-2">
              <span className="hidden items-center gap-1.5 text-[10px] sm:inline-flex" style={{ color: "var(--text-faint)" }}>
                Local-first
              </span>
              <button type="button" className="ribbon-btn self-center" title="Linked mentions" onClick={() => setRightOpen((open) => !open)}>
                <Icon d={ICONS.graph} />
              </button>
            </div>
          </div>
          <div className="leaf-content">
            {!graph ? (
              <div className="markdown-preview" style={{ color: "var(--text-muted)" }}>Opening vault…</div>
            ) : leaf === "home" ? (
              <HomeView
                graph={graph}
                session={session}
                busy={sessionBusy}
                onStart={handleStartCapture}
                onStop={handleStopCapture}
                onOpenNote={openNote}
                onJumpToGraph={(id) => {
                  if (id != null) setSelectedId(id);
                  showLeaf("graph");
                }}
                onOpenSettings={() => showLeaf("privacy")}
              />
            ) : leaf === "graph" ? (
              <GraphView
                graph={graph}
                selectedId={selectedId}
                onSelect={setSelectedId}
                onOpenNote={openNote}
                onEnrichConcept={async (id) => {
                  notify("Summarizing concept…");
                  try {
                    const res = await api.enrich(id);
                    await refresh();
                    notify(
                      res.source === "local-fallback" || res.source === "demo-fallback"
                        ? "Attached local summary (turn on AI in Settings for live synthesis)"
                        : `Enriched with ${res.source}`,
                    );
                  } catch (err) {
                    notify(err instanceof Error ? err.message : "AI enrichment failed");
                  }
                }}
                onUpsertLink={async (sourceId, targetId, relation) => {
                  const next = await api.upsertLink(sourceId, targetId, relation);
                  setGraph(next);
                  const a = next.concepts.find((c) => c.id === sourceId)?.name ?? "note";
                  const b = next.concepts.find((c) => c.id === targetId)?.name ?? "note";
                  notify(`Linked ${a} ↔ ${b}${relation ? ` (${relation})` : ""}`);
                }}
                onDeleteLink={async (sourceId, targetId) => {
                  const next = await api.deleteLink(sourceId, targetId);
                  setGraph(next);
                  notify("Removed connection and updated Obsidian notes");
                }}
                onDeleteConcept={async (id) => {
                  await api.deleteConcept(id);
                  await refresh();
                  notify("Deleted note from vault");
                }}
              />
            ) : leaf === "capture" ? (
              <CaptureView
                onCaptured={async (id) => {
                  await refresh();
                  if (id) setSelectedId(id);
                }}
                onJumpToNode={(id) => {
                  setSelectedId(id);
                  setLeaf("graph");
                }}
              />
            ) : leaf === "privacy" ? (
              <PrivacyView onToast={notify} onReset={resetDemo} />
            ) : selectedId ? (
              <NoteView
                conceptId={selectedId}
                onOpenName={openByName}
                onToast={notify}
                onEnriched={refresh}
              />
            ) : (
              <div className="markdown-preview" style={{ color: "var(--text-muted)" }}>This vault has no notes yet.</div>
            )}
          </div>
        </section>

        <aside className={`sidebar sidebar-right ${rightOpen ? "is-open" : ""}`}>
          <div className="view-header">
            <span>{leaf === "graph" ? "Graph" : "Backlinks"}</span>
            <button type="button" aria-label="Hide sidebar" onClick={() => setRightOpen(false)}>
              ›
            </button>
          </div>
          {detail && leaf !== "capture" && leaf !== "privacy" ? (
            <>
              <section className="side-section">
                <h3>Outgoing links</h3>
                {detail.neighbors.length === 0 ? (
                  <p className="text-[13px]" style={{ color: "var(--text-faint)" }}>No linked notes.</p>
                ) : (
                  detail.neighbors.map((neighbor) => (
                    <button key={neighbor.id} type="button" className="side-link" onClick={() => openNote(neighbor.id)}>
                      {neighbor.name}
                    </button>
                  ))
                )}
              </section>
              <section className="side-section">
                <h3>Reading</h3>
                {detail.reading_links.length === 0 ? (
                  <p className="text-[13px]" style={{ color: "var(--text-faint)" }}>No reading material yet.</p>
                ) : (
                  detail.reading_links.map((item) => (
                    <a key={item.id} className="side-link" href={item.url} target="_blank" rel="noreferrer">
                      {item.title}
                    </a>
                  ))
                )}
              </section>
              <section className="side-section">
                <h3>Where it appeared</h3>
                {detail.sightings.slice(0, 4).map((sighting) => (
                  <p key={sighting.id} className="mb-2 text-[13px]" style={{ color: "var(--text-muted)" }}>
                    <span style={{ color: "var(--text-normal)" }}>{sighting.app_name}</span>
                    <br />
                    {sighting.window_title}
                  </p>
                ))}
              </section>
            </>
          ) : (
            <section className="side-section">
              <p className="text-[13px]" style={{ color: "var(--text-muted)" }}>
                Open a note to see its linked mentions, or open the graph to explore the vault.
              </p>
            </section>
          )}
        </aside>
      </div>
    </div>

      <footer className="status-bar">
        <span className="inline-flex items-center gap-2">
          <span>{mode === "live" ? "Local vault" : "Demo vault"}</span>
          <span>·</span>
          <button
            type="button"
            onClick={() => showLeaf("home")}
            className="inline-flex items-center gap-1.5 hover:underline"
          >
            <span className={`cx-dot ${session?.active ? "live breathing" : ""}`} />
            {session?.active ? "Capturing" : "Standby"}
          </button>
        </span>
        <span className="cx-mono inline-flex items-center gap-2">
          <span>{graph?.stats.total_concepts ?? 0} notes</span>
          <span>·</span>
          <span>{graph?.stats.total_links ?? 0} links</span>
          <span>·</span>
          <span>Obsidian synced ✓</span>
        </span>
      </footer>
      {notice && <div className="notice">{notice}</div>}
    </div>
  );
}
