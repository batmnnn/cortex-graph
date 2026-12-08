import { useEffect, useMemo, useState } from "react";
import { api } from "../api";
import type { CaptureAppsState, GraphSnapshot, SessionEvent, SessionSnapshot } from "../types";

interface Props {
  graph: GraphSnapshot;
  session: SessionSnapshot | null;
  busy: boolean;
  onStart: () => Promise<void>;
  onStop: () => Promise<void>;
  onOpenNote: (id: number) => void;
  onJumpToGraph: (id?: number) => void;
  onOpenSettings: () => void;
}

type FeedFilter = "all" | "captured" | "blocked";

function formatDuration(totalSeconds: number): string {
  const s = Math.max(0, Math.floor(totalSeconds));
  const hrs = Math.floor(s / 3600);
  const mins = Math.floor((s % 3600) / 60);
  const secs = s % 60;
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(hrs)}:${pad(mins)}:${pad(secs)}`;
}

function formatClock(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  return d.toLocaleTimeString([], { hour12: false, hour: "2-digit", minute: "2-digit", second: "2-digit" });
}

function AppGlyph({ app, kind }: { app: string; kind: string }) {
  const low = app.toLowerCase();
  if (kind === "blocked" || low.includes("password") || low.includes("keychain")) {
    return (
      <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" strokeWidth="1.5" aria-hidden>
        <rect x="3.5" y="7" width="9" height="6.5" rx="1.2" />
        <path d="M5.5 7V5a2.5 2.5 0 0 1 5 0v2" />
      </svg>
    );
  }
  if (low.includes("brave") || low.includes("chrome") || low.includes("safari") || low.includes("arc") || low.includes("firefox") || low.includes("zen")) {
    return (
      <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" strokeWidth="1.4" aria-hidden>
        <circle cx="8" cy="8" r="5.5" />
        <path d="M2.6 8h10.8M8 2.5c1.6 1.5 1.6 9.5 0 11M8 2.5c-1.6 1.5-1.6 9.5 0 11" />
      </svg>
    );
  }
  if (low.includes("cursor") || low.includes("code") || low.includes("xcode") || low.includes("terminal") || low.includes("iterm")) {
    return (
      <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" strokeWidth="1.5" aria-hidden>
        <path d="M5.5 5 2.5 8l3 3M10.5 5l3 3-3 3M9 3.5 7 12.5" strokeLinecap="round" strokeLinejoin="round" />
      </svg>
    );
  }
  if (low === "cortex") {
    return (
      <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" strokeWidth="1.5" aria-hidden>
        <rect x="2.5" y="2.5" width="4.5" height="4.5" rx="1" />
        <rect x="9" y="2.5" width="4.5" height="4.5" rx="1" />
        <rect x="2.5" y="9" width="4.5" height="4.5" rx="1" />
        <rect x="9" y="9" width="4.5" height="4.5" rx="1" />
      </svg>
    );
  }
  return (
    <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" strokeWidth="1.4" aria-hidden>
      <rect x="2.5" y="3" width="11" height="10" rx="1.5" />
      <path d="M2.5 6h11" />
    </svg>
  );
}

export function HomeView({
  graph,
  session,
  busy,
  onStart,
  onStop,
  onOpenNote,
  onJumpToGraph,
  onOpenSettings,
}: Props) {
  const [appsState, setAppsState] = useState<CaptureAppsState | null>(null);
  const [tickOffset, setTickOffset] = useState(0);
  const [filter, setFilter] = useState<FeedFilter>("all");

  useEffect(() => {
    api
      .captureApps()
      .then(setAppsState)
      .catch(() => setAppsState(null));
  }, []);

  useEffect(() => {
    setTickOffset(0);
  }, [session?.elapsed_seconds, session?.active]);

  useEffect(() => {
    if (!session?.active) return;
    const id = window.setInterval(() => setTickOffset((n) => n + 1), 1000);
    return () => window.clearInterval(id);
  }, [session?.active]);

  // ⌘⇧R / Ctrl+Shift+R toggles capture session directly
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.shiftKey && e.key.toLowerCase() === "r") {
        e.preventDefault();
        if (busy) return;
        if (session?.active) {
          void onStop();
        } else {
          void onStart();
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [busy, session?.active, onStart, onStop]);

  const active = session?.active ?? false;
  const elapsed = (session?.elapsed_seconds ?? 0) + (active ? tickOffset : 0);
  const enabledCount = appsState
    ? appsState.capture_mode === "allowlist"
      ? appsState.allowed_apps.length
      : appsState.installed_apps.length
    : null;

  const filteredEvents: SessionEvent[] = useMemo(() => {
    const all = session?.events ?? [];
    if (filter === "captured") return all.filter((e) => e.kind === "captured");
    if (filter === "blocked") return all.filter((e) => e.kind === "blocked");
    return all;
  }, [session?.events, filter]);

  const recentConcepts = useMemo(
    () =>
      [...graph.concepts]
        .sort((a, b) => b.last_seen_at.localeCompare(a.last_seen_at))
        .slice(0, 6),
    [graph.concepts],
  );

  const liveSubtitle = active
    ? session?.last_app
      ? `Watching ${session.last_app}${session.last_window ? ` — ${session.last_window}` : ""}`
      : `Watching ${enabledCount ?? 0} selected macOS apps via Accessibility`
    : `Ready to capture rare concepts from ${
        appsState?.capture_mode === "allowlist"
          ? `${enabledCount ?? 0} enabled apps`
          : "allowed macOS apps"
      }.`;

  return (
    <div className="home-canvas">
      {/* A. Capture Session Header */}
      <header>
        <div className="session-status">
          <span className={`status-pill ${active ? "running" : ""}`}>
            <span className={`cx-dot ${active ? "live breathing" : ""}`} />
            {active ? "Capturing live" : "Standby"}
          </span>
          {active && session?.watcher_pid && (
            <span className="cx-mono" style={{ color: "var(--text-faint)" }}>
              app · PID {session.watcher_pid}
            </span>
          )}
          {!active && session?.stopped_at && (
            <span className="cx-mono" style={{ color: "var(--text-faint)" }}>
              stopped {formatClock(session.stopped_at)}
            </span>
          )}
        </div>

        <div className="session-heading">
          <div style={{ minWidth: 0 }}>
            <h1 className="session-title">Cortex</h1>
            <p className="session-subtitle" title={liveSubtitle}>
              {liveSubtitle}
            </p>
          </div>

          {active ? (
            <button
              type="button"
              disabled={busy}
              onClick={() => void onStop()}
              className="capture-button is-stop"
            >
              <svg viewBox="0 0 12 12" width="10" height="10" fill="currentColor" aria-hidden>
                <rect x="2" y="2" width="8" height="8" rx="1.5" />
              </svg>
              {busy ? "Stopping…" : "Stop capture"}
              <span className="capture-shortcut">⌘⇧R</span>
            </button>
          ) : (
            <button
              type="button"
              disabled={busy}
              onClick={() => void onStart()}
              className="capture-button is-start"
            >
              <svg viewBox="0 0 12 12" width="10" height="10" fill="currentColor" aria-hidden>
                <path d="M2.5 1.8 10 6 2.5 10.2V1.8z" />
              </svg>
              {busy ? "Starting…" : "Start capture"}
              <span className="capture-shortcut">⌘⇧R</span>
            </button>
          )}
        </div>

        <div className="scope-line">
          <div className="scope-left">
            <span>
              Scope:{" "}
              <strong style={{ color: "var(--text-normal)", fontWeight: 500 }}>
                {appsState?.capture_mode === "allowlist"
                  ? `${enabledCount ?? 0} selected apps`
                  : "All apps"}
              </strong>
            </span>
            <span>·</span>
            <button type="button" onClick={onOpenSettings} className="text-control">
              Configure apps
            </button>
          </div>
          <button type="button" onClick={() => onJumpToGraph()} className="text-control">
            Open graph →
          </button>
        </div>

        {session?.watcher_error && (
          <div
            className="mt-3 rounded px-3 py-2 text-[11px]"
            style={{
              background: "var(--stop-fill)",
              border: "1px solid color-mix(in oklch, var(--color-red) 40%, transparent)",
              color: "var(--stop-text)",
            }}
          >
            {session.watcher_error}
          </div>
        )}
      </header>

      {/* B. Unified 4-Column Inline Telemetry Strip */}
      <section className="telemetry" aria-label="Session telemetry">
        <div className="metric">
          <div className="section-label">Session</div>
          <div className="metric-value">
            {session?.started_at ? formatDuration(elapsed) : "00:00:00"}
          </div>
        </div>
        <div className="metric">
          <div className="section-label">Concepts</div>
          <div className="metric-value">
            <span>{session?.concepts_count ?? 0}</span>
            <small>/ {graph.stats.total_concepts} vault</small>
          </div>
        </div>
        <div className="metric">
          <div className="section-label">Links</div>
          <div className="metric-value">
            <span>{session?.links_count ?? 0}</span>
            <small>/ {graph.stats.total_links} graph</small>
          </div>
        </div>
        <div className="metric">
          <div className="section-label">Blocked</div>
          <div className="metric-value">
            <span>{session?.blocked_count ?? 0}</span>
            <small>private</small>
          </div>
        </div>
      </section>

      {/* C. Captured This Session (Wikilink Tokens) */}
      {session && session.session_concepts.length > 0 && (
        <section className="home-section">
          <div className="home-section-header">
            <h2 className="section-label">
              Captured this session
              <span className="section-count">{session.session_concepts.length}</span>
            </h2>
          </div>
          <div className="concept-list">
            {session.session_concepts.map((c) => (
              <button
                key={c.id}
                type="button"
                className="concept-token"
                title={`Open note "${c.name}" (Shift+Click to locate in graph)`}
                onClick={(e) => {
                  if (e.shiftKey) {
                    onJumpToGraph(c.id);
                  } else {
                    onOpenNote(c.id);
                  }
                }}
              >
                <span>[[{c.name}]]</span>
                <span className="rarity">{Math.round(c.rarity_score * 100)}%</span>
              </button>
            ))}
          </div>
        </section>
      )}

      {/* D. Session Activity Feed */}
      <section className="home-section">
        <div className="home-section-header">
          <h2 className="section-label">
            Session activity
            <span className="section-count">{filteredEvents.length}</span>
          </h2>
          <div className="home-filters" role="tablist" aria-label="Filter activity">
            {(["all", "captured", "blocked"] as const).map((tab) => (
              <button
                key={tab}
                type="button"
                role="tab"
                aria-selected={filter === tab}
                onClick={() => setFilter(tab)}
                className={`filter-button ${filter === tab ? "selected" : ""}`}
              >
                {tab[0].toUpperCase() + tab.slice(1)}
              </button>
            ))}
          </div>
        </div>

        {filteredEvents.length === 0 ? (
          <div className="empty-feed">
            {active
              ? filter === "all"
                ? "Listening for window changes across your enabled macOS apps…"
                : `No ${filter} events in this session yet.`
              : "No active session. Press Start capture or ⌘⇧R to record rare concepts from your open windows."}
          </div>
        ) : (
          <div className="activity-list">
            {filteredEvents.map((ev) => {
              const dotClass =
                ev.kind === "captured"
                  ? "captured"
                  : ev.kind === "blocked"
                    ? "blocked"
                    : ev.kind === "started"
                      ? "live"
                      : "";
              return (
                <div key={ev.id} className="activity-row">
                  <span className={`cx-dot ${dotClass}`} />
                  <div className="activity-body">
                    <div className="activity-top">
                      <span className="app-badge">
                        <AppGlyph app={ev.app_name} kind={ev.kind} />
                        {ev.app_name}
                      </span>
                      <span className="activity-title">{ev.window_title || "(untitled window)"}</span>
                      {ev.source_url && (
                        <a
                          href={ev.source_url}
                          target="_blank"
                          rel="noreferrer"
                          className="external-link"
                          title={ev.source_url}
                        >
                          <svg viewBox="0 0 16 16" width="11" height="11" fill="none" stroke="currentColor" strokeWidth="1.5" aria-hidden>
                            <path d="M6 3.5h6.5V10M12.5 3.5 5 11" strokeLinecap="round" strokeLinejoin="round" />
                          </svg>
                        </a>
                      )}
                      <span className="activity-clock">{formatClock(ev.timestamp)}</span>
                    </div>
                    <div className="activity-detail">
                      <span>{ev.detail}</span>
                      {ev.concepts.map((c) => (
                        <button
                          key={c.id}
                          type="button"
                          onClick={() => onOpenNote(c.id)}
                          className="inline-concept"
                        >
                          [[{c.name}]]
                        </button>
                      ))}
                    </div>
                  </div>
                </div>
              );
            })}
          </div>
        )}

        <div className="activity-footer">
          <span>
            <svg viewBox="0 0 16 16" width="11" height="11" fill="none" stroke="currentColor" strokeWidth="1.5" aria-hidden>
              <path d="M8 2 3 4.2v3.6c0 3.2 2.1 5.3 5 6.2 2.9-.9 5-3 5-6.2V4.2L8 2z" strokeLinejoin="round" />
            </svg>
            Privacy rules active
          </span>
          <span>
            {active ? "Listening for window changes" : "Watcher idle"}
            <span className={`cx-dot ${active ? "live breathing" : ""}`} />
          </span>
        </div>
      </section>

      {/* E. Recent Vault Notes Index */}
      {recentConcepts.length > 0 && (
        <section className="home-section">
          <div className="home-section-header">
            <h2 className="section-label">Recent vault notes</h2>
            <span className="cx-mono" style={{ fontSize: 10, color: "var(--text-faint)" }}>
              sightings · rarity
            </span>
          </div>
          <div className="note-grid">
            {recentConcepts.map((c) => (
              <button key={c.id} type="button" className="note-row" onClick={() => onOpenNote(c.id)}>
                <span className="note-name">
                  <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.4" aria-hidden>
                    <path d="M4 2.5h5.5L13 6v7.5a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-10a1 1 0 0 1 1-1z" />
                    <path d="M9.5 2.5V6H13" />
                  </svg>
                  <span>{c.name}</span>
                </span>
                <span className="note-meta">
                  {c.sighting_count}× · {Math.round(c.rarity_score * 100)}%
                </span>
              </button>
            ))}
          </div>
        </section>
      )}
    </div>
  );
}
