import { useEffect, useMemo, useRef, useState } from "react";
import type { PointerEvent as ReactPointerEvent } from "react";
import { api, apiBaseLabel, errorMessage } from "../api";
import { formatWhen, recallOf } from "../lib/format";
import {
  arcPath,
  curvePath,
  degreeMap,
  directedSegment,
  fitCamera,
  layoutGraph,
  nodeRadius,
  pairKey,
  type Camera,
  type Point,
} from "../lib/layout";
import {
  MASTERY_COLOR,
  MASTERY_LABEL,
  MASTERY_STATES,
  NODE_TYPE_CODE,
  NODE_TYPE_COLOR,
  NODE_TYPE_LABEL,
  RELATION_COLOR,
  RELATION_LABEL,
  RELATION_TYPES,
} from "../lib/ontology";
import { useStudio } from "../studio";
import type { EdgeRecord, MasteryState, NodeRecord, RelationType } from "../types";
import { Inspector } from "./Inspector";
import { Button, EmptyState, cx } from "./ui";

function prefersReducedMotion(): boolean {
  return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

function shortName(name: string, max = 34): string {
  if (name.length <= max) return name;
  return `${name.slice(0, max - 1)}…`;
}

export function GraphView({ active }: { active: boolean }) {
  const {
    graph,
    loading,
    error,
    online,
    sample,
    refreshedAt,
    refresh,
    selectedId,
    selectNode,
    path,
    setPath,
    seedDemo,
    busy,
    setView,
    pushToast,
  } = useStudio();
  const [relations, setRelations] = useState<Set<RelationType>>(() => new Set(RELATION_TYPES));
  const [mastery, setMastery] = useState<Set<MasteryState>>(() => new Set(MASTERY_STATES));
  const [domain, setDomain] = useState("all");
  const [sessionId, setSessionId] = useState("");
  const [exporting, setExporting] = useState(false);

  const domains = useMemo(() => {
    const tags = new Set<string>();
    for (const node of graph?.nodes ?? []) tags.add(node.domain_tag ?? "untagged");
    return [...tags].sort((a, b) => a.localeCompare(b));
  }, [graph]);

  const pathIds = useMemo(() => path?.map((node) => node.node_id) ?? [], [path]);
  const pathSet = useMemo(() => new Set(pathIds), [pathIds]);

  const visibleNodes = useMemo(() => {
    if (!graph) return [];
    return graph.nodes.filter((node) => {
      if (pathSet.has(node.node_id)) return true;
      if (domain !== "all" && (node.domain_tag ?? "untagged") !== domain) return false;
      if (!mastery.has(node.mastery_state)) return false;
      return true;
    });
  }, [graph, domain, mastery, pathSet]);

  const visibleIds = useMemo(() => new Set(visibleNodes.map((node) => node.node_id)), [visibleNodes]);

  const forcedPairs = useMemo(() => {
    const pairs = new Set<string>();
    for (let i = 0; i < pathIds.length - 1; i += 1) {
      pairs.add(`${pathIds[i]}>${pathIds[i + 1]}`);
      pairs.add(`${pathIds[i + 1]}>${pathIds[i]}`);
    }
    return pairs;
  }, [pathIds]);

  const visibleEdges = useMemo(() => {
    if (!graph) return [];
    return graph.edges.filter((edge) => {
      if (!visibleIds.has(edge.source_node_id) || !visibleIds.has(edge.target_node_id)) return false;
      if (relations.has(edge.relation_type)) return true;
      return forcedPairs.has(`${edge.source_node_id}>${edge.target_node_id}`);
    });
  }, [graph, visibleIds, relations, forcedPairs]);

  function toggleRelation(relation: RelationType) {
    setRelations((prev) => {
      const next = new Set(prev);
      if (next.has(relation)) next.delete(relation);
      else next.add(relation);
      return next;
    });
  }

  function toggleMastery(state: MasteryState) {
    setMastery((prev) => {
      const next = new Set(prev);
      if (next.has(state)) next.delete(state);
      else next.add(state);
      return next;
    });
  }

  async function exportSession() {
    if (!sessionId) return;
    setExporting(true);
    try {
      const result = await api.exportCanvas({ session_id: sessionId });
      pushToast({ tone: "ok", title: "Session canvas exported", detail: result.rel_path });
    } catch (err) {
      pushToast({ tone: "err", title: "Canvas export failed", detail: errorMessage(err) });
    } finally {
      setExporting(false);
    }
  }

  const filtersNarrow =
    domain !== "all" || mastery.size !== MASTERY_STATES.length || relations.size !== RELATION_TYPES.length;

  return (
    <div className="flex h-full min-h-0 flex-col max-md:overflow-y-auto">
      <div className={cx("shrink-0 space-y-2 border-b border-rule bg-graphite px-3 py-2", selectedId && "max-md:hidden")}>
        <div className="flex flex-wrap items-center gap-1.5">
          <span className="mr-1 text-[11px] text-faint">Edges</span>
          <button type="button" className="text-[11px] text-mist hover:text-paper" onClick={() => setRelations(new Set(RELATION_TYPES))}>
            All
          </button>
          <button type="button" className="text-[11px] text-mist hover:text-paper" onClick={() => setRelations(new Set())}>
            None
          </button>
          {RELATION_TYPES.map((relation) => {
            const on = relations.has(relation);
            return (
              <button
                key={relation}
                type="button"
                aria-pressed={on}
                onClick={() => toggleRelation(relation)}
                className={cx(
                  "inline-flex items-center gap-1.5 border px-1.5 py-1 text-[11px]",
                  on ? "border-ruleStrong text-paper" : "border-transparent text-faint hover:text-mist",
                )}
              >
                <span className="inline-block h-1.5 w-1.5" style={{ background: on ? RELATION_COLOR[relation] : "#313842" }} />
                {RELATION_LABEL[relation]}
              </button>
            );
          })}
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <label className="flex items-center gap-2 text-[12px] text-mist">
            Domain
            <select className="field w-auto py-1" value={domain} onChange={(event) => setDomain(event.target.value)}>
              <option value="all">All domains</option>
              {domains.map((tag) => (
                <option key={tag} value={tag}>
                  {tag}
                </option>
              ))}
            </select>
          </label>
          <div className="flex flex-wrap items-center gap-1">
            {MASTERY_STATES.map((state) => {
              const on = mastery.has(state);
              return (
                <button
                  key={state}
                  type="button"
                  aria-pressed={on}
                  onClick={() => toggleMastery(state)}
                  className={cx("inline-flex items-center gap-1 border px-1.5 py-1 text-[11px]", on ? "border-rule text-paper" : "border-transparent text-faint")}
                >
                  <span className="inline-block h-2 w-2" style={{ background: MASTERY_COLOR[state] }} />
                  {MASTERY_LABEL[state]}
                </button>
              );
            })}
          </div>
          <span className="ml-auto font-mono text-[11px] text-faint">
            {visibleNodes.length} nodes · {visibleEdges.length} edges
          </span>
          {graph && graph.sessions.length > 0 && (
            <div className="flex items-center gap-1.5">
              <select className="field w-auto max-w-[220px] py-1" value={sessionId} onChange={(event) => setSessionId(event.target.value)}>
                <option value="">Session canvas</option>
                {graph.sessions.map((session) => (
                  <option key={session.session_id} value={session.session_id}>
                    {session.inferred_topic || session.session_id}
                  </option>
                ))}
              </select>
              <Button disabled={!sessionId || exporting} onClick={() => void exportSession()}>
                {exporting ? "Exporting…" : "Export .canvas"}
              </Button>
            </div>
          )}
        </div>
      </div>

      {path && path.length > 0 && (
        <div className={cx("flex shrink-0 items-center justify-between gap-3 border-b border-rule bg-panel px-3 py-2", selectedId && "max-md:hidden")}>
          <div className="min-w-0">
            <div className="text-[13px] text-paper">Learning path · {path.length} steps</div>
            <div className="truncate text-[12px] text-mist">{path.map((node) => node.display_name).join(" → ")}</div>
            {filtersNarrow && <div className="text-[11px] text-faint">Path concepts stay visible while filters are on.</div>}
          </div>
          <div className="flex shrink-0 gap-1">
            <Button variant="quiet" onClick={() => setView("path")}>
              Open path
            </Button>
            <Button variant="quiet" onClick={() => setPath(null, null)}>
              Clear path
            </Button>
          </div>
        </div>
      )}

      {!online && !sample && graph && (
        <div className="flex shrink-0 items-center justify-between gap-3 border-b border-rule bg-panel px-3 py-1.5 text-[12px] text-clay">
          <span>Live link interrupted. Showing the last graph from {formatWhen(refreshedAt)}.</span>
          <Button onClick={() => void refresh()}>Retry</Button>
        </div>
      )}

      <div className="relative flex min-h-0 flex-1 max-md:min-h-[320px] max-md:flex-none">
        <div className="flex min-w-0 flex-1 flex-col">
          {!graph && loading && (
            <div className="flex flex-1 items-center">
              <EmptyState title="Reading the graph" body="Asking cortex-server for the live snapshot." />
            </div>
          )}
          {!graph && !loading && error && (
            <div className="flex flex-1 items-center">
              <EmptyState title="Knowledge graph base is not responding" body={`${error} The studio calls ${apiBaseLabel}.`}>
                <Button onClick={() => void refresh()}>Retry</Button>
                <Button variant="primary" disabled={busy !== null} onClick={() => void seedDemo()}>
                  Seed Demo Sessions
                </Button>
              </EmptyState>
            </div>
          )}
          {graph && graph.nodes.length === 0 && (
            <div className="flex flex-1 items-center">
              <EmptyState
                title="The graph is empty"
                body="Seed demo sessions to load a worked example, or send a window snapshot from Capture."
              >
                <Button variant="primary" disabled={busy !== null} onClick={() => void seedDemo()}>
                  Seed Demo Sessions
                </Button>
                <Button onClick={() => setView("capture")}>Open capture</Button>
              </EmptyState>
            </div>
          )}
          {graph && graph.nodes.length > 0 && visibleNodes.length === 0 && (
            <div className="flex flex-1 items-center">
              <EmptyState title="Every node is filtered out" body="Turn a mastery state or domain back on to see the graph." />
            </div>
          )}
          {graph && visibleNodes.length > 0 && (
            <GraphCanvas
              active={active}
              nodes={visibleNodes}
              edges={visibleEdges}
              degree={degreeMap(graph.edges)}
              selectedId={selectedId}
              pathIds={pathIds}
              onSelect={(id) => selectNode(id)}
            />
          )}
          <div className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-t border-rule px-3 py-1.5 text-[11px] leading-relaxed text-faint">
            <span>Disc color is mastery. The ring is recall. Drag the canvas to pan, scroll to zoom, drag a node to pin it.</span>
            <span className="font-mono">{sample ? "seeded sample graph" : apiBaseLabel}</span>
          </div>
        </div>
        {selectedId && <Inspector nodeId={selectedId} />}
      </div>
    </div>
  );
}

function GraphCanvas({
  active,
  nodes,
  edges,
  degree,
  selectedId,
  pathIds,
  onSelect,
}: {
  active: boolean;
  nodes: NodeRecord[];
  edges: EdgeRecord[];
  degree: Map<string, number>;
  selectedId: string | null;
  pathIds: string[];
  onSelect: (id: string) => void;
}) {
  const { frameId, clearFrame, online, sample } = useStudio();
  const hostRef = useRef<HTMLDivElement>(null);
  const svgRef = useRef<SVGSVGElement>(null);
  const prevLayout = useRef<Record<string, Point>>({});
  const pointsRef = useRef<Record<string, Point>>({});
  const cameraRef = useRef<Camera>({ tx: 40, ty: 40, scale: 1 });
  const userMoved = useRef(false);
  const seen = useRef<Set<string> | null>(null);
  const [viewport, setViewport] = useState({ w: 0, h: 0 });
  const [points, setPoints] = useState<Record<string, Point>>({});
  const [camera, setCamera] = useState<Camera>(cameraRef.current);
  const [hovered, setHovered] = useState<string | null>(null);
  const [edgeTip, setEdgeTip] = useState<{ x: number; y: number; edge: EdgeRecord } | null>(null);
  const [panning, setPanning] = useState(false);
  const [arrived, setArrived] = useState(0);
  const drag = useRef<{ id: string; moved: boolean; x: number; y: number } | null>(null);
  const pan = useRef<{ x: number; y: number; tx: number; ty: number } | null>(null);

  const signature = useMemo(() => nodes.map((node) => node.node_id).sort().join("|"), [nodes]);
  const edgesRef = useRef(edges);
  edgesRef.current = edges;
  const nodesRef = useRef(nodes);
  nodesRef.current = nodes;
  const target = useMemo(() => layoutGraph(nodesRef.current, edgesRef.current, prevLayout.current), [signature]);

  const names = useMemo(() => {
    const map = new Map<string, string>();
    for (const node of nodes) map.set(node.node_id, node.display_name);
    return map;
  }, [nodes]);

  function applyCamera(next: Camera) {
    cameraRef.current = next;
    setCamera(next);
  }

  useEffect(() => {
    const ids = new Set(nodes.map((node) => node.node_id));
    if (seen.current) {
      let count = 0;
      for (const id of ids) if (!seen.current.has(id)) count += 1;
      if (count) setArrived(count);
    }
    seen.current = ids;
  }, [nodes]);

  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    const measure = () => {
      const rect = host.getBoundingClientRect();
      if (rect.width < 20 || rect.height < 20) return;
      setViewport({ w: rect.width, h: rect.height });
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(host);
    return () => observer.disconnect();
  }, [active]);

  useEffect(() => {
    const from = pointsRef.current;
    const keys = Object.keys(target);
    const reduced = prefersReducedMotion();
    const canAnimate = !reduced && keys.some((key) => from[key]);
    if (!canAnimate) {
      pointsRef.current = target;
      prevLayout.current = target;
      setPoints(target);
      return;
    }
    const started = performance.now();
    let frame = 0;
    let cancelled = false;
    const tick = (now: number) => {
      if (cancelled) return;
      const t = Math.min(1, (now - started) / 640);
      const eased = 1 - (1 - t) ** 3;
      const next: Record<string, Point> = {};
      for (const key of keys) {
        const a = from[key] ?? target[key];
        const b = target[key];
        next[key] = { x: a.x + (b.x - a.x) * eased, y: a.y + (b.y - a.y) * eased };
      }
      pointsRef.current = next;
      if (t === 1) prevLayout.current = target;
      setPoints(next);
      if (t < 1) frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => {
      cancelled = true;
      cancelAnimationFrame(frame);
    };
  }, [target]);

  useEffect(() => {
    if (userMoved.current) return;
    if (!viewport.w) return;
    applyCamera(fitCamera(Object.values(target), viewport.w, viewport.h));
  }, [target, viewport]);

  useEffect(() => {
    if (!frameId) return;
    const point = target[frameId];
    const host = hostRef.current;
    if (!point || !host) return;
    const rect = host.getBoundingClientRect();
    if (rect.width < 20) return;
    const scale = Math.max(cameraRef.current.scale, 1);
    userMoved.current = true;
    applyCamera({
      scale,
      tx: rect.width / 2 - point.x * scale,
      ty: rect.height / 2 - point.y * scale,
    });
    clearFrame();
  }, [frameId, target, clearFrame]);

  useEffect(() => {
    const svg = svgRef.current;
    if (!svg) return;
    const onWheel = (event: WheelEvent) => {
      event.preventDefault();
      const rect = svg.getBoundingClientRect();
      const mx = event.clientX - rect.left;
      const my = event.clientY - rect.top;
      const current = cameraRef.current;
      const scale = Math.min(3.2, Math.max(0.28, current.scale * Math.exp(-event.deltaY * 0.00115)));
      const wx = (mx - current.tx) / current.scale;
      const wy = (my - current.ty) / current.scale;
      userMoved.current = true;
      applyCamera({ scale, tx: mx - wx * scale, ty: my - wy * scale });
    };
    svg.addEventListener("wheel", onWheel, { passive: false });
    return () => svg.removeEventListener("wheel", onWheel);
  }, []);

  function worldPoint(event: { clientX: number; clientY: number }): Point {
    const rect = svgRef.current?.getBoundingClientRect();
    const cam = cameraRef.current;
    const left = rect?.left ?? 0;
    const top = rect?.top ?? 0;
    return {
      x: (event.clientX - left - cam.tx) / cam.scale,
      y: (event.clientY - top - cam.ty) / cam.scale,
    };
  }

  function pinNode(id: string, point: Point) {
    const next = { ...pointsRef.current, [id]: point };
    pointsRef.current = next;
    prevLayout.current = { ...prevLayout.current, [id]: point };
    setPoints(next);
  }

  function onPointerDown(event: ReactPointerEvent<SVGSVGElement>) {
    const node = (event.target as Element).closest("[data-node]");
    if (node) {
      const id = node.getAttribute("data-node");
      if (!id) return;
      drag.current = { id, moved: false, x: event.clientX, y: event.clientY };
      svgRef.current?.setPointerCapture(event.pointerId);
      return;
    }
    pan.current = { x: event.clientX, y: event.clientY, tx: cameraRef.current.tx, ty: cameraRef.current.ty };
    setPanning(true);
    svgRef.current?.setPointerCapture(event.pointerId);
  }

  function onPointerMove(event: ReactPointerEvent<SVGSVGElement>) {
    if (drag.current) {
      const dx = event.clientX - drag.current.x;
      const dy = event.clientY - drag.current.y;
      if (Math.hypot(dx, dy) > 4) drag.current.moved = true;
      pinNode(drag.current.id, worldPoint(event));
      return;
    }
    if (!pan.current) return;
    userMoved.current = true;
    applyCamera({
      ...cameraRef.current,
      tx: pan.current.tx + (event.clientX - pan.current.x),
      ty: pan.current.ty + (event.clientY - pan.current.y),
    });
  }

  function onPointerUp() {
    if (drag.current && !drag.current.moved) onSelect(drag.current.id);
    drag.current = null;
    pan.current = null;
    setPanning(false);
  }

  function fit() {
    userMoved.current = false;
    const host = hostRef.current;
    if (!host) return;
    const rect = host.getBoundingClientRect();
    applyCamera(fitCamera(Object.values(pointsRef.current), rect.width, rect.height));
    setArrived(0);
  }

  const radii = useMemo(() => {
    const map = new Map<string, number>();
    for (const node of nodes) map.set(node.node_id, nodeRadius(node.sighting_count, degree.get(node.node_id) ?? 0));
    return map;
  }, [nodes, degree]);

  const drawnEdges = useMemo(() => {
    const groups = new Map<string, EdgeRecord[]>();
    for (const edge of edges) {
      if (edge.source_node_id === edge.target_node_id) continue;
      const key = pairKey(edge.source_node_id, edge.target_node_id);
      const list = groups.get(key) ?? [];
      list.push(edge);
      groups.set(key, list);
    }
    const drawn: { edge: EdgeRecord; d: string; label: Point }[] = [];
    for (const list of groups.values()) {
      list.forEach((edge, index) => {
        const a = points[edge.source_node_id];
        const b = points[edge.target_node_id];
        if (!a || !b) return;
        const segment = directedSegment(a.x, a.y, b.x, b.y, (radii.get(edge.source_node_id) ?? 8) + 6, (radii.get(edge.target_node_id) ?? 8) + 10);
        if (!segment) return;
        const bend = (index - (list.length - 1) / 2) * 36;
        const d = curvePath(segment.x1, segment.y1, segment.x2, segment.y2, bend);
        const dx = segment.x2 - segment.x1;
        const dy = segment.y2 - segment.y1;
        const dist = Math.hypot(dx, dy) || 1;
        drawn.push({
          edge,
          d,
          label: {
            x: (segment.x1 + segment.x2) / 2 + (-dy / dist) * bend * 0.45,
            y: (segment.y1 + segment.y2) / 2 + (dx / dist) * bend * 0.45,
          },
        });
      });
    }
    return drawn;
  }, [edges, points, radii]);

  const pathSet = useMemo(() => new Set(pathIds), [pathIds]);
  const labelIds = useMemo(() => {
    const ranked = [...nodes].sort((a, b) => (radii.get(b.node_id) ?? 0) - (radii.get(a.node_id) ?? 0));
    const boxes: { x: number; y: number; w: number; h: number }[] = [];
    const ids = new Set<string>();
    for (const node of ranked) {
      const point = points[node.node_id];
      if (!point) continue;
      const radius = radii.get(node.node_id) ?? 8;
      const must = node.node_id === selectedId || node.node_id === hovered || pathSet.has(node.node_id);
      const zoomOk = (nodes.length <= 48 && camera.scale > 0.62) || camera.scale > 1.05;
      if (!must && !zoomOk) continue;
      const text = shortName(node.display_name);
      const box = {
        x: point.x + radius + 6,
        y: point.y - 12,
        w: text.length * (must ? 7.2 : 6.4) + 14,
        h: 28,
      };
      const overlaps = boxes.some(
        (other) => box.x < other.x + other.w && box.x + box.w > other.x && box.y < other.y + other.h && box.y + box.h > other.y,
      );
      if (must || !overlaps) {
        ids.add(node.node_id);
        boxes.push(box);
      }
    }
    return ids;
  }, [nodes, points, radii, selectedId, hovered, pathSet, camera.scale]);
  const pathD = pathIds
    .map((id, index) => {
      const point = points[id];
      if (!point) return "";
      return `${index === 0 ? "M" : "L"} ${point.x} ${point.y}`;
    })
    .filter(Boolean)
    .join(" ");
  const dim = pathIds.length > 0;

  function edgeOnPath(edge: EdgeRecord): boolean {
    const a = pathIds.indexOf(edge.source_node_id);
    const b = pathIds.indexOf(edge.target_node_id);
    return a >= 0 && b >= 0 && Math.abs(a - b) === 1;
  }

  return (
    <div ref={hostRef} className="well relative min-h-0 flex-1 overflow-hidden">
      {arrived > 0 && (
        <button type="button" className="absolute left-3 top-3 z-10 border border-brass bg-graphite px-2 py-1 text-[12px] text-paper" onClick={fit}>
          {arrived} new {arrived === 1 ? "node" : "nodes"} — show
        </button>
      )}
      <button type="button" className="absolute right-3 top-3 z-10 border border-rule bg-graphite px-2 py-1 text-[11px] text-mist hover:text-paper" onClick={fit}>
        Reset view
      </button>
      <div className="pointer-events-none absolute bottom-3 left-3 z-10 font-mono text-[10px] tracking-[0.14em] text-faint">
        KGB · {online ? "LIVE" : sample ? "SAMPLE" : "OFFLINE"}
      </div>
      <svg
        ref={svgRef}
        className={cx("h-full w-full touch-none", panning ? "cursor-grabbing" : "cursor-grab")}
        role="group"
        aria-label="Knowledge graph"
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onPointerLeave={onPointerUp}
      >
        <defs>
          {RELATION_TYPES.map((relation) => (
            <marker
              key={relation}
              id={`arrow-${relation}`}
              viewBox="0 0 8 8"
              refX="8"
              refY="4"
              markerWidth="8"
              markerHeight="8"
              markerUnits="userSpaceOnUse"
              orient="auto"
            >
              <path d="M 0 0 L 8 4 L 0 8 z" fill={RELATION_COLOR[relation]} />
            </marker>
          ))}
        </defs>
        <g transform={`translate(${camera.tx} ${camera.ty}) scale(${camera.scale})`}>
          {pathD && <path d={pathD} fill="none" stroke="#c6a36a" strokeWidth={1.4} strokeDasharray="5 4" opacity={0.9} />}
          {drawnEdges.map(({ edge, d, label }) => {
            const onPath = edgeOnPath(edge);
            const hot = edgeTip?.edge.edge_id === edge.edge_id;
            return (
              <g key={edge.edge_id} opacity={!dim || onPath ? 0.95 : 0.16}>
                <path
                  d={d}
                  stroke="transparent"
                  strokeWidth={12}
                  fill="none"
                  onMouseEnter={(event) => {
                    const rect = hostRef.current?.getBoundingClientRect();
                    setEdgeTip({
                      edge,
                      x: event.clientX - (rect?.left ?? 0),
                      y: event.clientY - (rect?.top ?? 0),
                    });
                  }}
                  onMouseLeave={() => setEdgeTip((current) => (current?.edge.edge_id === edge.edge_id ? null : current))}
                />
                <path
                  d={d}
                  fill="none"
                  stroke={RELATION_COLOR[edge.relation_type]}
                  strokeWidth={onPath || hot ? 1.8 : 1}
                  markerEnd={`url(#arrow-${edge.relation_type})`}
                  pointerEvents="none"
                />
                {(onPath || hot) && (
                  <text
                    x={label.x}
                    y={label.y}
                    textAnchor="middle"
                    fill={RELATION_COLOR[edge.relation_type]}
                    fontSize="9"
                    fontFamily="IBM Plex Mono, ui-monospace, monospace"
                    pointerEvents="none"
                  >
                    {RELATION_LABEL[edge.relation_type]}
                  </text>
                )}
              </g>
            );
          })}
          {nodes.map((node) => {
            const point = points[node.node_id];
            if (!point) return null;
            const radius = radii.get(node.node_id) ?? 8;
            const selected = node.node_id === selectedId;
            const onPath = pathSet.has(node.node_id);
            const showLabel = labelIds.has(node.node_id);
            const recall = recallOf(node).recall;
            const pathIndex = pathIds.indexOf(node.node_id);
            const s = radius + 7;
            return (
              <g
                key={node.node_id}
                data-node={node.node_id}
                className="cursor-pointer"
                opacity={!dim || onPath || selected ? 1 : 0.42}
                tabIndex={0}
                role="button"
                aria-label={`${node.display_name}, ${MASTERY_LABEL[node.mastery_state]}, ${NODE_TYPE_LABEL[node.node_type]}`}
                onFocus={() => setHovered(node.node_id)}
                onBlur={() => setHovered((current) => (current === node.node_id ? null : current))}
                onMouseEnter={() => setHovered(node.node_id)}
                onMouseLeave={() => setHovered((current) => (current === node.node_id ? null : current))}
                onKeyDown={(event) => {
                  if (event.key === "Enter" || event.key === " ") {
                    event.preventDefault();
                    onSelect(node.node_id);
                  }
                }}
              >
                <title>{node.display_name}</title>
                <rect
                  x={point.x - radius - 10}
                  y={point.y - radius - 16}
                  width={radius + (showLabel ? shortName(node.display_name).length * 7.2 + 28 : 20)}
                  height={radius * 2 + 32}
                  fill="transparent"
                />
                <circle cx={point.x} cy={point.y} r={radius + 8} fill="transparent" />
                <circle cx={point.x} cy={point.y} r={radius + 4.5} fill="none" stroke="#2a3038" strokeWidth="1.25" />
                {recall > 0.02 && (
                  <path
                    d={arcPath(point.x, point.y, radius + 4.5, recall)}
                    fill="none"
                    stroke="#e7e1d4"
                    strokeWidth="1.6"
                  />
                )}
                <circle cx={point.x} cy={point.y} r={radius} fill={MASTERY_COLOR[node.mastery_state]} stroke="#0c0e11" strokeWidth="1" />
                {selected && (
                  <path
                    d={`M ${point.x - s} ${point.y - s + 5} L ${point.x - s} ${point.y - s} L ${point.x - s + 5} ${point.y - s} M ${point.x + s} ${point.y - s + 5} L ${point.x + s} ${point.y - s} L ${point.x + s - 5} ${point.y - s} M ${point.x - s} ${point.y + s - 5} L ${point.x - s} ${point.y + s} L ${point.x - s + 5} ${point.y + s} M ${point.x + s} ${point.y + s - 5} L ${point.x + s} ${point.y + s} L ${point.x + s - 5} ${point.y + s}`}
                    fill="none"
                    stroke="#c6a36a"
                    strokeWidth="1.1"
                  />
                )}
                {pathIndex >= 0 && (
                  <g>
                    <rect x={point.x - radius - 2} y={point.y - radius - 14} width="14" height="14" fill="#c6a36a" />
                    <text
                      x={point.x - radius + 5}
                      y={point.y - radius - 4}
                      textAnchor="middle"
                      fill="#16130e"
                      fontSize="9"
                      fontFamily="IBM Plex Mono, ui-monospace, monospace"
                    >
                      {pathIndex + 1}
                    </text>
                  </g>
                )}
                {showLabel && (
                  <text
                    x={point.x + radius + 8}
                    y={point.y + 3}
                    fill="#f3efe6"
                    fontSize={selected ? 14 : 12}
                    fontStyle={selected ? "italic" : "normal"}
                    fontFamily={selected ? "Newsreader, Georgia, serif" : "Figtree, sans-serif"}
                    pointerEvents="none"
                  >
                    {shortName(node.display_name)}
                  </text>
                )}
                {showLabel && (
                  <text
                    x={point.x + radius + 8}
                    y={point.y + 16}
                    fill={NODE_TYPE_COLOR[node.node_type]}
                    fontSize="9"
                    fontFamily="IBM Plex Mono, ui-monospace, monospace"
                    pointerEvents="none"
                  >
                    {NODE_TYPE_CODE[node.node_type]}
                  </text>
                )}
              </g>
            );
          })}
        </g>
      </svg>
      {edgeTip && (
        <div
          className="pointer-events-none absolute z-20 max-w-[240px] border border-rule bg-graphite px-2 py-1.5 text-[12px] shadow-drawer"
          style={{ left: Math.min(edgeTip.x + 12, (hostRef.current?.clientWidth ?? 280) - 250), top: edgeTip.y + 12 }}
        >
          <div style={{ color: RELATION_COLOR[edgeTip.edge.relation_type] }}>{RELATION_LABEL[edgeTip.edge.relation_type]}</div>
          <div className="text-paper">
            {names.get(edgeTip.edge.source_node_id) ?? "Source"} → {names.get(edgeTip.edge.target_node_id) ?? "Target"}
          </div>
          {edgeTip.edge.rationale && <div className="mt-0.5 text-mist">{edgeTip.edge.rationale}</div>}
        </div>
      )}
    </div>
  );
}
