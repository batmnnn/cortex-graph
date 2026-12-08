import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { Concept, ConceptLink, GraphSnapshot } from "../types";

interface Props {
  graph: GraphSnapshot;
  selectedId: number | null;
  onSelect: (id: number) => void;
  onOpenNote: (id: number) => void;
  onEnrichConcept: (id: number) => Promise<void>;
  onUpsertLink: (sourceId: number, targetId: number, relation?: string) => Promise<void>;
  onDeleteLink: (sourceId: number, targetId: number) => Promise<void>;
  onDeleteConcept: (id: number) => Promise<void>;
}

interface SimNode {
  x: number;
  y: number;
  vx: number;
  vy: number;
}

interface Camera {
  tx: number;
  ty: number;
  scale: number;
}

type ContextMenuPayload =
  | { kind: "node"; conceptId: number }
  | { kind: "link"; sourceId: number; targetId: number; relation: string };

type ContextMenuState = ContextMenuPayload & { x: number; y: number };

const QUICK_RELATIONS = ["related", "uses", "optimizes", "inspired-by", "depends-on"];

export function GraphView({
  graph,
  selectedId,
  onSelect,
  onOpenNote,
  onEnrichConcept,
  onUpsertLink,
  onDeleteLink,
  onDeleteConcept,
}: Props) {
  const [query, setQuery] = useState("");
  const [hoveredId, setHoveredId] = useState<number | null>(null);
  const [hoveredLinkKey, setHoveredLinkKey] = useState<string | null>(null);
  const [menu, setMenu] = useState<ContextMenuState | null>(null);
  const [relationDraft, setRelationDraft] = useState("");
  const [connectingFromId, setConnectingFromId] = useState<number | null>(null);
  const [pointerWorld, setPointerWorld] = useState<{ x: number; y: number } | null>(null);
  const [camera, setCamera] = useState<Camera>({ tx: 0, ty: 0, scale: 1 });
  const [, setFrameTick] = useState(0);

  const svgRef = useRef<SVGSVGElement | null>(null);
  const frameRef = useRef<HTMLDivElement | null>(null);
  const [size, setSize] = useState({ width: 760, height: 560 });

  // Live force-simulation state kept in refs for smooth 60fps updates
  const nodesRef = useRef<Map<number, SimNode>>(new Map());
  const alphaRef = useRef(0.9);
  const dragNodeRef = useRef<{ id: number; moved: boolean } | null>(null);
  const panRef = useRef<{
    startX: number;
    startY: number;
    origTx: number;
    origTy: number;
    lastX: number;
    lastY: number;
    vx: number;
    vy: number;
  } | null>(null);
  const cameraRef = useRef<Camera>(camera);
  const camTargetRef = useRef<Camera>(camera);
  const hasAutoFittedRef = useRef(false);

  // Measure container cleanly
  useEffect(() => {
    const frame = frameRef.current;
    if (!frame) return;
    const measure = () => {
      const next = {
        width: Math.max(320, frame.clientWidth),
        height: Math.max(360, frame.clientHeight),
      };
      setSize((prev) => (prev.width === next.width && prev.height === next.height ? prev : next));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(frame);
    return () => observer.disconnect();
  }, []);

  const concepts = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return graph.concepts;
    return graph.concepts.filter((c) => c.name.toLowerCase().includes(q));
  }, [graph.concepts, query]);

  const conceptById = useMemo(() => {
    const map = new Map<number, Concept>();
    for (const c of graph.concepts) map.set(c.id, c);
    return map;
  }, [graph.concepts]);

  const ids = useMemo(() => new Set(concepts.map((c) => c.id)), [concepts]);

  const links = useMemo(
    () => graph.links.filter((l) => ids.has(l.source_id) && ids.has(l.target_id)),
    [graph.links, ids],
  );

  const linksRef = useRef<ConceptLink[]>(links);
  linksRef.current = links;
  const conceptsRef = useRef<Concept[]>(concepts);
  conceptsRef.current = concepts;

  // Sync newly added / removed nodes into the live physics map without resetting existing positions
  useEffect(() => {
    const map = nodesRef.current;
    const currentIds = new Set(graph.concepts.map((c) => c.id));
    let changed = false;

    for (const existingId of Array.from(map.keys())) {
      if (!currentIds.has(existingId)) {
        map.delete(existingId);
        changed = true;
      }
    }

    const cx = size.width / 2;
    const cy = size.height / 2;
    const radius = Math.max(110, Math.min(size.width, size.height) * 0.3);

    graph.concepts.forEach((concept, idx) => {
      if (map.has(concept.id)) return;
      changed = true;
      // Place new nodes near a connected neighbor if one already exists
      let anchor: SimNode | null = null;
      for (const l of graph.links) {
        if (l.source_id === concept.id && map.has(l.target_id)) {
          anchor = map.get(l.target_id)!;
          break;
        }
        if (l.target_id === concept.id && map.has(l.source_id)) {
          anchor = map.get(l.source_id)!;
          break;
        }
      }
      const angle = (Math.PI * 2 * idx) / Math.max(graph.concepts.length, 1) - Math.PI / 2;
      if (anchor) {
        map.set(concept.id, {
          x: anchor.x + Math.cos(angle) * 95,
          y: anchor.y + Math.sin(angle) * 95,
          vx: 0,
          vy: 0,
        });
      } else {
        map.set(concept.id, {
          x: cx + Math.cos(angle) * radius,
          y: cy + Math.sin(angle) * radius,
          vx: 0,
          vy: 0,
        });
      }
    });

    if (changed) {
      alphaRef.current = Math.max(alphaRef.current, 0.85);
    }
  }, [graph.concepts, graph.links, size.width, size.height]);

  // Gently reheat physics when link topology changes
  const linkSignature = useMemo(
    () => graph.links.map((l) => `${l.source_id}-${l.target_id}`).join(","),
    [graph.links],
  );
  useEffect(() => {
    alphaRef.current = Math.max(alphaRef.current, 0.45);
  }, [linkSignature]);

  // Continuous smooth force-directed simulation + silky camera interpolation loop
  useEffect(() => {
    let rafId = 0;
    let lastTime = performance.now();
    let settledFrames = 0;

    const tick = (now: number) => {
      const dt = Math.min(0.05, Math.max(0.004, (now - lastTime) / 1000));
      lastTime = now;

      const activeDrag = dragNodeRef.current?.id ?? null;
      const alpha = alphaRef.current;
      let needsRender = false;

      if (alpha > 0.0025 || activeDrag != null) {
        const list = conceptsRef.current;
        const activeLinks = linksRef.current;
        const map = nodesRef.current;
        const cx = size.width / 2;
        const cy = size.height / 2;
        const n = list.length;
        const idealLen = n > 20 ? 132 : 155;
        const repulsion = n > 20 ? 7800 : 9600;
        const stepScale = Math.max(0.18, Math.min(1, alpha * 1.4));

        // 1. Repulsion + gentle label-spacing collision between every pair of visible nodes
        for (let i = 0; i < n; i += 1) {
          const a = map.get(list[i].id);
          if (!a) continue;
          for (let j = i + 1; j < n; j += 1) {
            const b = map.get(list[j].id);
            if (!b) continue;
            const dx = b.x - a.x;
            const dy = b.y - a.y;
            const distSq = dx * dx + dy * dy + 20;
            const dist = Math.sqrt(distSq);
            let f = (repulsion / distSq) * stepScale;
            // Extra soft push when two nodes sit too close so labels stay legible
            if (dist < 92) {
              f += (92 - dist) * 0.032 * stepScale;
            }
            const fx = (dx / dist) * f;
            const fy = (dy / dist) * f;
            if (list[i].id !== activeDrag) {
              a.vx -= fx;
              a.vy -= fy;
            }
            if (list[j].id !== activeDrag) {
              b.vx += fx;
              b.vy += fy;
            }
          }
        }

        // 2. Hooke's law springs along links
        for (const link of activeLinks) {
          const a = map.get(link.source_id);
          const b = map.get(link.target_id);
          if (!a || !b) continue;
          const dx = b.x - a.x;
          const dy = b.y - a.y;
          const dist = Math.hypot(dx, dy) || 1;
          const pull = (dist - idealLen) * 0.038 * stepScale;
          const fx = (dx / dist) * pull;
          const fy = (dy / dist) * pull;
          if (link.source_id !== activeDrag) {
            a.vx += fx;
            a.vy += fy;
          }
          if (link.target_id !== activeDrag) {
            b.vx -= fx;
            b.vy -= fy;
          }
        }

        // 3. Soft centering + smooth viscous damping
        let maxSpeed = 0;
        for (const c of list) {
          const node = map.get(c.id);
          if (!node) continue;
          if (c.id === activeDrag) {
            node.vx = 0;
            node.vy = 0;
            continue;
          }
          node.vx += (cx - node.x) * 0.0075 * stepScale;
          node.vy += (cy - node.y) * 0.0075 * stepScale;
          node.vx *= 0.83;
          node.vy *= 0.83;
          // Clamp max velocity for buttery stability
          const spd = Math.hypot(node.vx, node.vy);
          if (spd > 26) {
            node.vx = (node.vx / spd) * 26;
            node.vy = (node.vy / spd) * 26;
          }
          node.x += node.vx;
          node.y += node.vy;
          if (spd > maxSpeed) maxSpeed = spd;
        }

        if (activeDrag != null) {
          alphaRef.current = Math.max(alphaRef.current, 0.35);
        } else {
          alphaRef.current = maxSpeed < 0.08 ? alpha * 0.9 : alpha * 0.972;
          settledFrames += 1;
          if (!hasAutoFittedRef.current && settledFrames === 38 && list.length > 0) {
            hasAutoFittedRef.current = true;
            // Compute smooth target camera to fit all nodes + right-aligned labels
            let minX = Infinity;
            let maxX = -Infinity;
            let minY = Infinity;
            let maxY = -Infinity;
            for (const c of list) {
              const p = map.get(c.id);
              if (!p) continue;
              if (p.x < minX) minX = p.x;
              if (p.x > maxX) maxX = p.x;
              if (p.y < minY) minY = p.y;
              if (p.y > maxY) maxY = p.y;
            }
            if (Number.isFinite(minX)) {
              const padLeft = 70;
              const padRight = 175;
              const padY = 85;
              const spanX = Math.max(180, maxX - minX + padLeft + padRight);
              const spanY = Math.max(160, maxY - minY + padY * 2);
              const scale = Math.max(0.42, Math.min(1.35, Math.min(size.width / spanX, size.height / spanY)));
              const midX = (minX - padLeft + maxX + padRight) / 2;
              const midY = (minY + maxY) / 2;
              camTargetRef.current = {
                tx: size.width / 2 - midX * scale,
                ty: size.height / 2 - midY * scale,
                scale,
              };
            }
          }
        }

        needsRender = true;
      }

      // 4. Smooth exponential camera easing toward camTargetRef
      const cur = cameraRef.current;
      const tgt = camTargetRef.current;
      const dTx = tgt.tx - cur.tx;
      const dTy = tgt.ty - cur.ty;
      const dScale = tgt.scale - cur.scale;
      if (Math.abs(dTx) > 0.15 || Math.abs(dTy) > 0.15 || Math.abs(dScale) > 0.0005) {
        const ease = 1 - Math.exp(-15 * dt);
        const nextCam: Camera = {
          tx: cur.tx + dTx * ease,
          ty: cur.ty + dTy * ease,
          scale: cur.scale + dScale * ease,
        };
        cameraRef.current = nextCam;
        setCamera(nextCam);
      } else if (dTx !== 0 || dTy !== 0 || dScale !== 0) {
        cameraRef.current = tgt;
        setCamera(tgt);
      } else if (needsRender) {
        setFrameTick((t) => (t + 1) % 1_000_000);
      }

      rafId = window.requestAnimationFrame(tick);
    };

    rafId = window.requestAnimationFrame(tick);
    return () => window.cancelAnimationFrame(rafId);
  }, [size.width, size.height]);

  // Dismiss context menu or connect mode on Escape / global click
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setMenu(null);
        setConnectingFromId(null);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const screenToWorld = useCallback((clientX: number, clientY: number): { x: number; y: number } | null => {
    const svg = svgRef.current;
    if (!svg) return null;
    const rect = svg.getBoundingClientRect();
    const sx = clientX - rect.left;
    const sy = clientY - rect.top;
    const cam = cameraRef.current;
    return {
      x: (sx - cam.tx) / cam.scale,
      y: (sy - cam.ty) / cam.scale,
    };
  }, []);

  const fitView = useCallback(() => {
    const map = nodesRef.current;
    const list = conceptsRef.current;
    if (list.length === 0) {
      camTargetRef.current = { tx: 0, ty: 0, scale: 1 };
      return;
    }
    let minX = Infinity;
    let maxX = -Infinity;
    let minY = Infinity;
    let maxY = -Infinity;
    for (const c of list) {
      const p = map.get(c.id);
      if (!p) continue;
      if (p.x < minX) minX = p.x;
      if (p.x > maxX) maxX = p.x;
      if (p.y < minY) minY = p.y;
      if (p.y > maxY) maxY = p.y;
    }
    if (!Number.isFinite(minX)) return;
    const padLeft = 70;
    const padRight = 175;
    const padY = 85;
    const spanX = Math.max(180, maxX - minX + padLeft + padRight);
    const spanY = Math.max(160, maxY - minY + padY * 2);
    const scale = Math.max(0.42, Math.min(1.4, Math.min(size.width / spanX, size.height / spanY)));
    const midX = (minX - padLeft + maxX + padRight) / 2;
    const midY = (minY + maxY) / 2;
    camTargetRef.current = {
      tx: size.width / 2 - midX * scale,
      ty: size.height / 2 - midY * scale,
      scale,
    };
  }, [size.width, size.height]);

  const zoomBy = useCallback(
    (factor: number, centerX?: number, centerY?: number) => {
      const prev = camTargetRef.current;
      const nextScale = Math.max(0.35, Math.min(3.0, prev.scale * factor));
      const cx = centerX ?? size.width / 2;
      const cy = centerY ?? size.height / 2;
      const wx = (cx - prev.tx) / prev.scale;
      const wy = (cy - prev.ty) / prev.scale;
      camTargetRef.current = {
        scale: nextScale,
        tx: cx - wx * nextScale,
        ty: cy - wy * nextScale,
      };
    },
    [size.width, size.height],
  );

  // Highlight neighborhood of hovered node (or selected node when idle)
  const focusId = connectingFromId ?? hoveredId ?? selectedId;
  const focusNeighbors = useMemo(() => {
    const set = new Set<number>();
    if (focusId == null) return set;
    set.add(focusId);
    for (const l of links) {
      if (l.source_id === focusId) set.add(l.target_id);
      if (l.target_id === focusId) set.add(l.source_id);
    }
    return set;
  }, [links, focusId]);

  const degreeMap = useMemo(() => {
    const counts = new Map<number, number>();
    for (const l of links) {
      counts.set(l.source_id, (counts.get(l.source_id) ?? 0) + 1);
      counts.set(l.target_id, (counts.get(l.target_id) ?? 0) + 1);
    }
    return counts;
  }, [links]);

  const openContextMenuAt = (clientX: number, clientY: number, payload: ContextMenuPayload) => {
    const frame = frameRef.current;
    if (!frame) return;
    const rect = frame.getBoundingClientRect();
    const menuW = 248;
    const menuH = 260;
    const x = Math.max(8, Math.min(rect.width - menuW - 8, clientX - rect.left));
    const y = Math.max(8, Math.min(rect.height - menuH - 8, clientY - rect.top));
    setMenu({ ...payload, x, y });
  };

  async function handleFinishConnect(targetId: number) {
    if (connectingFromId == null || connectingFromId === targetId) {
      setConnectingFromId(null);
      return;
    }
    const sourceId = connectingFromId;
    setConnectingFromId(null);
    await onUpsertLink(sourceId, targetId, "related");
    alphaRef.current = 0.55;
  }

  const connectingFromNode = connectingFromId != null ? nodesRef.current.get(connectingFromId) : null;
  const connectingFromConcept = connectingFromId != null ? conceptById.get(connectingFromId) : null;

  const menuNodeLinks = useMemo(() => {
    if (!menu || menu.kind !== "node") return [];
    return graph.links
      .filter((l) => l.source_id === menu.conceptId || l.target_id === menu.conceptId)
      .map((l) => {
        const otherId = l.source_id === menu.conceptId ? l.target_id : l.source_id;
        return { otherId, otherName: conceptById.get(otherId)?.name ?? `#${otherId}`, relation: l.relation };
      });
  }, [menu, graph.links, conceptById]);

  const dotStep = 28 * camera.scale;

  return (
    <div
      ref={frameRef}
      className="graph-canvas relative min-h-[480px] flex-1 select-none overflow-hidden"
      style={{
        backgroundColor: "#18181a",
        backgroundImage: "radial-gradient(rgba(255,255,255,0.06) 1px, transparent 1px)",
        backgroundSize: `${Math.max(12, dotStep)}px ${Math.max(12, dotStep)}px`,
        backgroundPosition: `${camera.tx % Math.max(12, dotStep)}px ${camera.ty % Math.max(12, dotStep)}px`,
      }}
      onContextMenu={(e) => e.preventDefault()}
    >
      {/* Top-left search bar */}
      <div className="absolute left-3 top-3 z-10 flex items-center gap-2">
        <input
          className="field w-52 bg-[#161618]/90 backdrop-blur"
          placeholder="Search nodes…"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          aria-label="Search nodes"
        />
        {connectingFromConcept && (
          <div className="flex items-center gap-2 rounded border border-[#7f6df2] bg-[#1e1b2e]/95 px-2.5 py-1.5 text-[12px] text-[#e8e3ff] shadow-lg">
            <span>
              Click a node to connect to <strong>{connectingFromConcept.name}</strong>
            </span>
            <button
              type="button"
              onClick={() => setConnectingFromId(null)}
              className="rounded px-1.5 py-0.5 text-[11px] text-[#a995ff] hover:bg-white/10"
            >
              Esc
            </button>
          </div>
        )}
      </div>

      {/* Bottom-right zoom & fit controls */}
      <div className="absolute bottom-3 right-3 z-10 flex items-center gap-1 rounded border border-[#333] bg-[#161618]/90 p-1 text-[12px] text-[#ccc] backdrop-blur">
        <button
          type="button"
          title="Zoom in"
          onClick={() => zoomBy(1.22)}
          className="h-7 w-7 rounded hover:bg-white/10"
        >
          +
        </button>
        <button
          type="button"
          title="Zoom out"
          onClick={() => zoomBy(1 / 1.22)}
          className="h-7 w-7 rounded hover:bg-white/10"
        >
          −
        </button>
        <button
          type="button"
          title="Fit graph to view"
          onClick={fitView}
          className="rounded px-2 py-1 text-[11px] hover:bg-white/10"
        >
          Fit
        </button>
      </div>

      {/* Bottom-left subtle usage hint */}
      {!connectingFromConcept && (
        <div className="pointer-events-none absolute bottom-3 left-3 z-10 rounded border border-[#2a2a2d]/80 bg-[#161618]/85 px-2.5 py-1 text-[11px] text-[#8a8a96] backdrop-blur">
          Drag node · Scroll to zoom · Right-click node or edge to edit
        </div>
      )}

      <svg
        ref={svgRef}
        width={size.width}
        height={size.height}
        className={`h-full w-full ${panRef.current ? "cursor-grabbing" : connectingFromId != null ? "cursor-crosshair" : "cursor-grab"}`}
        onWheel={(event) => {
          event.preventDefault();
          const rect = event.currentTarget.getBoundingClientRect();
          const factor = event.deltaY < 0 ? 1.1 : 1 / 1.1;
          zoomBy(factor, event.clientX - rect.left, event.clientY - rect.top);
        }}
        onPointerDown={(event) => {
          if (event.button !== 0) return;
          setMenu(null);
          if (connectingFromId != null) {
            setConnectingFromId(null);
            return;
          }
          panRef.current = {
            startX: event.clientX,
            startY: event.clientY,
            origTx: cameraRef.current.tx,
            origTy: cameraRef.current.ty,
            lastX: event.clientX,
            lastY: event.clientY,
            vx: 0,
            vy: 0,
          };
          camTargetRef.current = cameraRef.current;
          event.currentTarget.setPointerCapture(event.pointerId);
        }}
        onPointerMove={(event) => {
          const world = screenToWorld(event.clientX, event.clientY);
          if (world) setPointerWorld(world);

          if (dragNodeRef.current != null && world) {
            const node = nodesRef.current.get(dragNodeRef.current.id);
            if (node) {
              node.x = world.x;
              node.y = world.y;
              node.vx = 0;
              node.vy = 0;
              dragNodeRef.current.moved = true;
              alphaRef.current = Math.max(alphaRef.current, 0.4);
              setFrameTick((t) => (t + 1) % 1_000_000);
            }
            return;
          }

          if (panRef.current) {
            const dx = event.clientX - panRef.current.startX;
            const dy = event.clientY - panRef.current.startY;
            panRef.current.vx = event.clientX - panRef.current.lastX;
            panRef.current.vy = event.clientY - panRef.current.lastY;
            panRef.current.lastX = event.clientX;
            panRef.current.lastY = event.clientY;
            const nextCam: Camera = {
              scale: cameraRef.current.scale,
              tx: panRef.current.origTx + dx,
              ty: panRef.current.origTy + dy,
            };
            cameraRef.current = nextCam;
            camTargetRef.current = nextCam;
            setCamera(nextCam);
          }
        }}
        onPointerUp={() => {
          if (panRef.current) {
            // Subtle inertia glide on release
            const { vx, vy } = panRef.current;
            if (Math.hypot(vx, vy) > 1.5) {
              camTargetRef.current = {
                scale: cameraRef.current.scale,
                tx: cameraRef.current.tx + vx * 6,
                ty: cameraRef.current.ty + vy * 6,
              };
            }
          }
          dragNodeRef.current = null;
          panRef.current = null;
        }}
        onPointerLeave={() => {
          dragNodeRef.current = null;
          panRef.current = null;
          setHoveredId(null);
          setHoveredLinkKey(null);
        }}
      >
        <g transform={`translate(${camera.tx} ${camera.ty}) scale(${camera.scale})`}>
          {/* Edges / Connections */}
          {links.map((link) => {
            const a = nodesRef.current.get(link.source_id);
            const b = nodesRef.current.get(link.target_id);
            if (!a || !b) return null;
            const key = `${link.source_id}-${link.target_id}`;
            const isHovered = hoveredLinkKey === key;
            const isMenuTarget =
              menu?.kind === "link" && menu.sourceId === link.source_id && menu.targetId === link.target_id;
            const isHot =
              isHovered ||
              isMenuTarget ||
              (focusId != null && (link.source_id === focusId || link.target_id === focusId));
            const midX = (a.x + b.x) / 2;
            const midY = (a.y + b.y) / 2;

            return (
              <g key={key}>
                {/* Wide invisible hit target so right-clicking any connection is effortless */}
                <line
                  x1={a.x}
                  y1={a.y}
                  x2={b.x}
                  y2={b.y}
                  stroke="transparent"
                  strokeWidth={14 / camera.scale}
                  className="cursor-pointer"
                  onPointerEnter={() => setHoveredLinkKey(key)}
                  onPointerLeave={() => setHoveredLinkKey((cur) => (cur === key ? null : cur))}
                  onContextMenu={(event) => {
                    event.preventDefault();
                    event.stopPropagation();
                    setConnectingFromId(null);
                    setRelationDraft(link.relation);
                    openContextMenuAt(event.clientX, event.clientY, {
                      kind: "link",
                      sourceId: link.source_id,
                      targetId: link.target_id,
                      relation: link.relation,
                    });
                  }}
                />
                <line
                  x1={a.x}
                  y1={a.y}
                  x2={b.x}
                  y2={b.y}
                  stroke={isHovered || isMenuTarget ? "#a995ff" : isHot ? "#7f6df2" : "#5e5e6b"}
                  strokeWidth={(isHovered || isMenuTarget ? 2.4 : isHot ? 1.85 : 1.2) / Math.sqrt(camera.scale)}
                  strokeOpacity={focusId != null && !isHot ? 0.32 : 0.92}
                  pointerEvents="none"
                />
                {(isHovered || isMenuTarget) && (
                  <g transform={`translate(${midX} ${midY})`} pointerEvents="none">
                    <rect
                      x={-(link.relation.length * 3.6 + 8)}
                      y={-10}
                      width={link.relation.length * 7.2 + 16}
                      height={18}
                      rx={4}
                      fill="#16161a"
                      stroke="#7f6df2"
                      strokeWidth={0.9}
                    />
                    <text
                      textAnchor="middle"
                      y={3}
                      fill="#d8ceff"
                      fontSize={10.5}
                      fontFamily="-apple-system, Segoe UI, sans-serif"
                    >
                      {link.relation}
                    </text>
                  </g>
                )}
              </g>
            );
          })}

          {/* Live rubber-band line while connecting two nodes */}
          {connectingFromNode && pointerWorld && (
            <line
              x1={connectingFromNode.x}
              y1={connectingFromNode.y}
              x2={pointerWorld.x}
              y2={pointerWorld.y}
              stroke="#a995ff"
              strokeWidth={2 / Math.sqrt(camera.scale)}
              strokeDasharray="6 5"
              pointerEvents="none"
            />
          )}

          {/* Nodes */}
          {concepts.map((concept) => {
            const point = nodesRef.current.get(concept.id);
            if (!point) return null;
            const isSelected = concept.id === selectedId;
            const isHovered = concept.id === hoveredId;
            const isConnectSource = concept.id === connectingFromId;
            const isConnectCandidate = connectingFromId != null && concept.id !== connectingFromId && isHovered;
            const isDim = focusId != null && !focusNeighbors.has(concept.id) && connectingFromId == null;
            const degree = degreeMap.get(concept.id) ?? 0;
            const baseR = 5.5 + Math.min(5, degree * 0.7 + Math.min(2, concept.sighting_count * 0.4));
            const r = isSelected || isConnectSource ? baseR + 2 : isHovered ? baseR + 1.2 : baseR;

            return (
              <g
                key={concept.id}
                transform={`translate(${point.x} ${point.y})`}
                opacity={isDim ? 0.35 : 1}
                className="cursor-pointer"
                onPointerEnter={() => setHoveredId(concept.id)}
                onPointerLeave={() => setHoveredId((cur) => (cur === concept.id ? null : cur))}
                onPointerDown={(event) => {
                  if (event.button !== 0) return;
                  event.stopPropagation();
                  setMenu(null);
                  if (connectingFromId != null) {
                    void handleFinishConnect(concept.id);
                    return;
                  }
                  onSelect(concept.id);
                  dragNodeRef.current = { id: concept.id, moved: false };
                  alphaRef.current = Math.max(alphaRef.current, 0.4);
                }}
                onDoubleClick={(event) => {
                  event.stopPropagation();
                  if (connectingFromId == null) onOpenNote(concept.id);
                }}
                onContextMenu={(event) => {
                  event.preventDefault();
                  event.stopPropagation();
                  setConnectingFromId(null);
                  onSelect(concept.id);
                  openContextMenuAt(event.clientX, event.clientY, {
                    kind: "node",
                    conceptId: concept.id,
                  });
                }}
              >
                {(isSelected || isHovered || isConnectSource || isConnectCandidate) && (
                  <circle
                    r={r + 5.5}
                    fill={isConnectCandidate ? "rgba(68, 207, 110, 0.22)" : "rgba(127, 109, 242, 0.22)"}
                    stroke={isConnectCandidate ? "#44cf6e" : "#7f6df2"}
                    strokeWidth={1.1}
                  />
                )}
                <circle
                  r={r}
                  fill={
                    isConnectCandidate
                      ? "#44cf6e"
                      : isSelected || isConnectSource
                        ? "#7f6df2"
                        : isHovered
                          ? "#a995ff"
                          : "#d4d4d8"
                  }
                />
                <text
                  x={r + 8}
                  y={4}
                  fill={isSelected || isHovered ? "#ffffff" : "#d4d4d8"}
                  fontSize={13}
                  fontWeight={isSelected ? 600 : 400}
                  fontFamily="-apple-system, BlinkMacSystemFont, Segoe UI, sans-serif"
                  style={{ paintOrder: "stroke", stroke: "#18181a", strokeWidth: 3.5, strokeLinejoin: "round" }}
                >
                  {concept.name}
                </text>
              </g>
            );
          })}
        </g>
      </svg>

      {/* Right-click context menu for Nodes and Connections */}
      {menu && (
        <div
          className="absolute z-30 w-60 rounded-md border border-[#383842] bg-[#1e1e22] p-1.5 text-[13px] text-[#dcddde] shadow-2xl"
          style={{ left: menu.x, top: menu.y }}
          onPointerDown={(e) => e.stopPropagation()}
        >
          {menu.kind === "node" ? (
            (() => {
              const concept = conceptById.get(menu.conceptId);
              if (!concept) return null;
              return (
                <div className="space-y-1">
                  <div className="truncate px-2 py-1 text-[11px] font-semibold uppercase tracking-wide text-[#8e8e98]">
                    {concept.name}
                  </div>
                  <button
                    type="button"
                    className="flex w-full items-center justify-between rounded px-2 py-1.5 text-left hover:bg-[#7f6df2] hover:text-white"
                    onClick={() => {
                      setConnectingFromId(concept.id);
                      setMenu(null);
                    }}
                  >
                    <span>Connect to another node…</span>
                    <span className="text-[11px] opacity-75">→</span>
                  </button>
                  <button
                    type="button"
                    className="flex w-full items-center justify-between rounded px-2 py-1.5 text-left hover:bg-white/10"
                    onClick={() => {
                      setMenu(null);
                      onOpenNote(concept.id);
                    }}
                  >
                    <span>Open note</span>
                  </button>
                  <button
                    type="button"
                    className="flex w-full items-center justify-between rounded px-2 py-1.5 text-left hover:bg-white/10"
                    onClick={() => {
                      setMenu(null);
                      void onEnrichConcept(concept.id);
                    }}
                  >
                    <span>Summarize with AI</span>
                    <span className="text-[11px] opacity-65">✦</span>
                  </button>

                  {menuNodeLinks.length > 0 && (
                    <div className="mt-1 border-t border-[#32323a] pt-1">
                      <div className="px-2 py-0.5 text-[11px] text-[#8e8e98]">
                        Connections ({menuNodeLinks.length})
                      </div>
                      <div className="max-h-36 overflow-y-auto">
                        {menuNodeLinks.map((item) => (
                          <div
                            key={item.otherId}
                            className="flex items-center justify-between gap-2 rounded px-2 py-1 text-[12px] hover:bg-white/5"
                          >
                            <span className="truncate">
                              {item.otherName}{" "}
                              <span className="text-[10px] text-[#8e8e98]">({item.relation})</span>
                            </span>
                            <button
                              type="button"
                              title={`Remove connection to ${item.otherName}`}
                              className="shrink-0 rounded px-1.5 py-0.5 text-[11px] text-[#fb464c] hover:bg-[#fb464c]/15"
                              onClick={() => {
                                setMenu(null);
                                void onDeleteLink(concept.id, item.otherId);
                              }}
                            >
                              Unlink
                            </button>
                          </div>
                        ))}
                      </div>
                    </div>
                  )}

                  <div className="border-t border-[#32323a] pt-1">
                    <button
                      type="button"
                      className="flex w-full items-center rounded px-2 py-1.5 text-left text-[#fb464c] hover:bg-[#fb464c]/15"
                      onClick={() => {
                        setMenu(null);
                        void onDeleteConcept(concept.id);
                      }}
                    >
                      Delete note
                    </button>
                  </div>
                </div>
              );
            })()
          ) : (
            (() => {
              const sourceName = conceptById.get(menu.sourceId)?.name ?? `#${menu.sourceId}`;
              const targetName = conceptById.get(menu.targetId)?.name ?? `#${menu.targetId}`;
              const saveLabel = async (label: string) => {
                setMenu(null);
                await onUpsertLink(menu.sourceId, menu.targetId, label);
              };
              return (
                <div className="space-y-2 p-1">
                  <div className="truncate text-[11px] font-semibold text-[#a995ff]">
                    {sourceName} ↔ {targetName}
                  </div>
                  <form
                    className="flex gap-1.5"
                    onSubmit={(e) => {
                      e.preventDefault();
                      void saveLabel(relationDraft);
                    }}
                  >
                    <input
                      className="field py-1 text-[12px]"
                      value={relationDraft}
                      onChange={(e) => setRelationDraft(e.target.value)}
                      placeholder="Relation label…"
                      autoFocus
                    />
                    <button type="submit" className="mod-cta shrink-0 px-2.5 py-1 text-[12px]">
                      Save
                    </button>
                  </form>
                  <div className="flex flex-wrap gap-1">
                    {QUICK_RELATIONS.map((rel) => (
                      <button
                        key={rel}
                        type="button"
                        onClick={() => void saveLabel(rel)}
                        className={`rounded border px-1.5 py-0.5 text-[11px] ${
                          menu.relation === rel
                            ? "border-[#7f6df2] bg-[#7f6df2]/20 text-[#d8ceff]"
                            : "border-[#35353f] text-[#aaa] hover:border-[#666] hover:text-white"
                        }`}
                      >
                        {rel}
                      </button>
                    ))}
                  </div>
                  <div className="border-t border-[#32323a] pt-1.5">
                    <button
                      type="button"
                      className="flex w-full items-center rounded px-2 py-1.5 text-left text-[#fb464c] hover:bg-[#fb464c]/15"
                      onClick={() => {
                        setMenu(null);
                        void onDeleteLink(menu.sourceId, menu.targetId);
                      }}
                    >
                      Remove connection
                    </button>
                  </div>
                </div>
              );
            })()
          )}
        </div>
      )}
    </div>
  );
}
