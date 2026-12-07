import { useEffect } from "react";
import { AuditView } from "./components/AuditView";
import { CaptureView } from "./components/CaptureView";
import { DebtView } from "./components/DebtView";
import { GraphView } from "./components/GraphView";
import { PathView } from "./components/PathView";
import { Rail } from "./components/Rail";
import { TopBar } from "./components/TopBar";
import { cx } from "./components/ui";
import { StudioProvider, useStudio, VIEWS } from "./studio";

function Toasts() {
  const { toasts, dismissToast } = useStudio();
  if (!toasts.length) return null;
  return (
    <div
      className="pointer-events-none fixed bottom-3 left-3 right-3 z-50 flex flex-col gap-2 md:bottom-auto md:left-auto md:right-3 md:top-[4.5rem] md:w-[340px]"
      aria-live="polite"
    >
      {toasts.map((toast) => (
        <button
          key={toast.id}
          type="button"
          onClick={() => dismissToast(toast.id)}
          className={cx(
            "pointer-events-auto border bg-panel px-3 py-2 text-left shadow-drawer",
            toast.tone === "err" ? "border-clay/70" : toast.tone === "warn" ? "border-brass" : "border-rule",
          )}
        >
          <div className="text-[13px] font-medium text-paper">{toast.title}</div>
          {toast.detail && <div className="mt-0.5 text-[12px] leading-snug text-mist">{toast.detail}</div>}
        </button>
      ))}
    </div>
  );
}

function Shell() {
  const { view, sample } = useStudio();
  useEffect(() => {
    const current = VIEWS.find((entry) => entry.id === view);
    document.title = `${current?.title ?? "Studio"} · Cortex OS`;
  }, [view]);

  return (
    <div className="flex h-full min-h-0 flex-col bg-obsidian text-paper">
      <TopBar />
      {sample && (
        <div className="shrink-0 border-b border-rule bg-graphite px-3 py-1.5 text-[12px] text-mist">
          Sample graph. This published Studio has no Mac attached, so the nodes below are the seeded Knowledge Graph Base. On your machine the same screens talk to the local graph server.
        </div>
      )}
      <div className="flex min-h-0 flex-1 flex-col md:flex-row">
        <Rail />
        <main className="min-h-0 min-w-0 flex-1">
          <div className={view === "graph" ? "h-full" : "hidden"}>
            <GraphView active={view === "graph"} />
          </div>
          {view === "capture" && <CaptureView />}
          {view === "debt" && <DebtView />}
          {view === "path" && <PathView />}
          {view === "audit" && <AuditView />}
        </main>
      </div>
      <Toasts />
    </div>
  );
}

export function App() {
  return (
    <StudioProvider>
      <Shell />
    </StudioProvider>
  );
}
