import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { api, dataSource, errorMessage } from "./api";
import type { FullGraphSnapshot, NodeRecord } from "./types";

export type ViewId = "graph" | "capture" | "debt" | "path" | "audit";

export const VIEWS: { id: ViewId; label: string; title: string }[] = [
  { id: "graph", label: "Graph", title: "Knowledge graph" },
  { id: "capture", label: "Capture", title: "Window capture" },
  { id: "debt", label: "Debt", title: "Knowledge debt" },
  { id: "path", label: "Path", title: "Learning path" },
  { id: "audit", label: "Audit", title: "Privacy audit" },
];

export interface Toast {
  id: number;
  tone: "ok" | "warn" | "err";
  title: string;
  detail?: string;
}

interface StudioContextValue {
  view: ViewId;
  setView: (view: ViewId) => void;
  graph: FullGraphSnapshot | null;
  loading: boolean;
  error: string | null;
  online: boolean;
  sample: boolean;
  refreshedAt: number | null;
  refresh: (opts?: { silent?: boolean }) => Promise<FullGraphSnapshot | null>;
  selectedId: string | null;
  selectNode: (id: string | null, opts?: { frame?: boolean }) => void;
  frameId: string | null;
  clearFrame: () => void;
  path: NodeRecord[] | null;
  pathTargetId: string | null;
  setPath: (targetId: string | null, nodes: NodeRecord[] | null) => void;
  toasts: Toast[];
  pushToast: (toast: Omit<Toast, "id">) => void;
  dismissToast: (id: number) => void;
  busy: "seed" | "sync" | null;
  seedDemo: () => Promise<void>;
  syncVault: () => Promise<void>;
}

const StudioContext = createContext<StudioContextValue | null>(null);

function readView(): ViewId {
  const raw = window.location.hash.replace(/^#\/?/, "");
  if (raw === "capture" || raw === "debt" || raw === "path" || raw === "audit" || raw === "graph") return raw;
  return "graph";
}

export function StudioProvider({ children }: { children: ReactNode }) {
  const [view, setViewState] = useState<ViewId>(readView);
  const [graph, setGraph] = useState<FullGraphSnapshot | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [online, setOnline] = useState(false);
  const [sample, setSample] = useState(false);
  const [refreshedAt, setRefreshedAt] = useState<number | null>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [frameId, setFrameId] = useState<string | null>(null);
  const [path, setPathNodes] = useState<NodeRecord[] | null>(null);
  const [pathTargetId, setPathTargetId] = useState<string | null>(null);
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [busy, setBusy] = useState<"seed" | "sync" | null>(null);
  const hasGraph = useRef(false);
  const toastSeq = useRef(0);

  const pushToast = useCallback((toast: Omit<Toast, "id">) => {
    const id = (toastSeq.current += 1);
    setToasts((prev) => [...prev.slice(-3), { ...toast, id }]);
    const ms = toast.tone === "err" ? 7000 : 4600;
    window.setTimeout(() => {
      setToasts((prev) => prev.filter((item) => item.id !== id));
    }, ms);
  }, []);

  const dismissToast = useCallback((id: number) => {
    setToasts((prev) => prev.filter((item) => item.id !== id));
  }, []);

  const refresh = useCallback(async (opts?: { silent?: boolean }) => {
    if (!opts?.silent) setLoading(true);
    try {
      const next = await api.graph();
      setGraph(next);
      setError(null);
      setSample(dataSource() === "sample");
      setOnline(dataSource() === "live");
      setRefreshedAt(Date.now());
      hasGraph.current = true;
      return next;
    } catch (err) {
      setOnline(false);
      if (!opts?.silent || !hasGraph.current) setError(errorMessage(err));
      return null;
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void refresh();
    const id = window.setInterval(() => {
      if (document.visibilityState === "visible") void refresh({ silent: true });
    }, 5000);
    return () => window.clearInterval(id);
  }, [refresh]);

  useEffect(() => {
    const sync = () => setViewState(readView());
    window.addEventListener("hashchange", sync);
    return () => window.removeEventListener("hashchange", sync);
  }, []);

  const setView = useCallback((next: ViewId) => {
    const hash = `#/${next}`;
    if (window.location.hash !== hash) window.location.hash = hash;
    setViewState(next);
  }, []);

  const selectNode = useCallback((id: string | null, opts?: { frame?: boolean }) => {
    setSelectedId(id);
    setFrameId(opts?.frame && id ? id : null);
  }, []);

  const clearFrame = useCallback(() => setFrameId(null), []);

  const setPath = useCallback((targetId: string | null, nodes: NodeRecord[] | null) => {
    setPathTargetId(targetId);
    setPathNodes(nodes);
  }, []);

  const seedDemo = useCallback(async () => {
    setBusy("seed");
    try {
      const result = await api.seed();
      pushToast({
        tone: "ok",
        title: "Demo sessions seeded",
        detail: `${result.seeded_nodes} nodes · ${result.seeded_edges} edges · ${result.vault_files} vault files`,
      });
      await refresh({ silent: true });
    } catch (err) {
      pushToast({ tone: "err", title: "Seed failed", detail: errorMessage(err) });
    } finally {
      setBusy(null);
    }
  }, [pushToast, refresh]);

  const syncVault = useCallback(async () => {
    setBusy("sync");
    try {
      const result = await api.syncVault();
      const detail = `${result.scanned_files} files scanned · ${result.updated_nodes} nodes updated · ${result.edges_synced} edges`;
      if (result.errors.length) {
        pushToast({ tone: "warn", title: "Vault sync finished with errors", detail: result.errors[0] ?? detail });
      } else {
        pushToast({ tone: "ok", title: "Vault synced", detail });
      }
      await refresh({ silent: true });
    } catch (err) {
      pushToast({ tone: "err", title: "Vault sync failed", detail: errorMessage(err) });
    } finally {
      setBusy(null);
    }
  }, [pushToast, refresh]);

  const value = useMemo<StudioContextValue>(
    () => ({
      view,
      setView,
      graph,
      loading,
      error,
      online,
      sample,
      refreshedAt,
      refresh,
      selectedId,
      selectNode,
      frameId,
      clearFrame,
      path,
      pathTargetId,
      setPath,
      toasts,
      pushToast,
      dismissToast,
      busy,
      seedDemo,
      syncVault,
    }),
    [
      view,
      setView,
      graph,
      loading,
      error,
      online,
      sample,
      refreshedAt,
      refresh,
      selectedId,
      selectNode,
      frameId,
      clearFrame,
      path,
      pathTargetId,
      setPath,
      toasts,
      pushToast,
      dismissToast,
      busy,
      seedDemo,
      syncVault,
    ],
  );

  return <StudioContext.Provider value={value}>{children}</StudioContext.Provider>;
}

export function useStudio(): StudioContextValue {
  const value = useContext(StudioContext);
  if (!value) throw new Error("useStudio must be used inside StudioProvider");
  return value;
}
