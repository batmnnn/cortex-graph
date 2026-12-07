import { useEffect, useMemo, useRef, useState } from "react";
import type { Concept, ConceptLink, GraphSnapshot } from "../types";

interface Props {
  graph: GraphSnapshot;
  selectedId: number | null;
  onSelect: (id: number) => void;
}

interface Point {
  x: number;
  y: number;
}

function layout(concepts: Concept[], links: ConceptLink[], width: number, height: number): Record<number, Point> {
  const cx = width / 2;
  const cy = height / 2;
  const radius = Math.max(96, Math.min(width, height) * 0.34);
  const ideal = Math.max(88, radius * 0.72);
  const pos: Record<number, Point> = {};
  const vel: Record<number, Point> = {};
  concepts.forEach((concept, index) => {
    const angle = (Math.PI * 2 * index) / Math.max(concepts.length, 1) - Math.PI / 2;
    pos[concept.id] = { x: cx + Math.cos(angle) * radius, y: cy + Math.sin(angle) * radius };
    vel[concept.id] = { x: 0, y: 0 };
  });

  for (let step = 0; step < 90; step += 1) {
    for (let i = 0; i < concepts.length; i += 1) {
      for (let j = i + 1; j < concepts.length; j += 1) {
        const a = concepts[i].id;
        const b = concepts[j].id;
        const dx = pos[b].x - pos[a].x;
        const dy = pos[b].y - pos[a].y;
        const dist = Math.hypot(dx, dy) || 1;
        const force = (ideal * ideal * 0.85) / (dist * dist);
        vel[a].x -= (dx / dist) * force;
        vel[a].y -= (dy / dist) * force;
        vel[b].x += (dx / dist) * force;
        vel[b].y += (dy / dist) * force;
      }
    }
    for (const link of links) {
      const a = pos[link.source_id];
      const b = pos[link.target_id];
      if (!a || !b) continue;
      const dx = b.x - a.x;
      const dy = b.y - a.y;
      const dist = Math.hypot(dx, dy) || 1;
      const pull = (dist - ideal) * 0.02;
      vel[link.source_id].x += (dx / dist) * pull;
      vel[link.source_id].y += (dy / dist) * pull;
      vel[link.target_id].x -= (dx / dist) * pull;
      vel[link.target_id].y -= (dy / dist) * pull;
    }
    for (const concept of concepts) {
      const labelRoom = 16 + concept.name.length * 7;
      vel[concept.id].x += (cx - pos[concept.id].x) * 0.003;
      vel[concept.id].y += (cy - pos[concept.id].y) * 0.003;
      vel[concept.id].x *= 0.72;
      vel[concept.id].y *= 0.72;
      pos[concept.id].x = Math.max(28, Math.min(width - labelRoom, pos[concept.id].x + vel[concept.id].x));
      pos[concept.id].y = Math.max(24, Math.min(height - 24, pos[concept.id].y + vel[concept.id].y));
    }
  }
  return pos;
}

export function GraphView({ graph, selectedId, onSelect }: Props) {
  const [query, setQuery] = useState("");
  const drag = useRef<number | null>(null);
  const [moved, setMoved] = useState<Record<number, Point>>({});
  const svgRef = useRef<SVGSVGElement | null>(null);
  const frameRef = useRef<HTMLDivElement | null>(null);
  const [size, setSize] = useState({ width: 720, height: 560 });
  const { width, height } = size;

  useEffect(() => {
    const frame = frameRef.current;
    if (!frame) return;
    const measure = () => {
      const next = { width: Math.max(280, frame.clientWidth), height: Math.max(320, frame.clientHeight) };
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
    return graph.concepts.filter((concept) => concept.name.toLowerCase().includes(q));
  }, [graph.concepts, query]);
  const ids = useMemo(() => new Set(concepts.map((concept) => concept.id)), [concepts]);
  const links = useMemo(
    () => graph.links.filter((link) => ids.has(link.source_id) && ids.has(link.target_id)),
    [graph.links, ids],
  );
  const base = useMemo(() => layout(concepts, links, width, height), [concepts, links, width, height]);
  const points = { ...base, ...moved };

  const neighbors = useMemo(() => {
    const set = new Set<number>();
    if (selectedId == null) return set;
    set.add(selectedId);
    for (const link of links) {
      if (link.source_id === selectedId) set.add(link.target_id);
      if (link.target_id === selectedId) set.add(link.source_id);
    }
    return set;
  }, [links, selectedId]);

  function at(clientX: number, clientY: number): Point | null {
    const svg = svgRef.current;
    if (!svg) return null;
    const rect = svg.getBoundingClientRect();
    if (!rect.width || !rect.height) return null;
    return {
      x: ((clientX - rect.left) / rect.width) * width,
      y: ((clientY - rect.top) / rect.height) * height,
    };
  }

  return (
    <div ref={frameRef} className="graph-canvas relative min-h-[480px] flex-1">
      <input
        className="field absolute left-3 top-3 z-10 w-52"
        placeholder="Search nodes"
        value={query}
        onChange={(event) => setQuery(event.target.value)}
        aria-label="Search nodes"
      />
      <svg
        ref={svgRef}
        viewBox={`0 0 ${width} ${height}`}
        className="h-full w-full"
        onPointerMove={(event) => {
          if (drag.current == null) return;
          const point = at(event.clientX, event.clientY);
          if (!point) return;
          const id = drag.current;
          setMoved((prev) => ({ ...prev, [id]: point }));
        }}
        onPointerUp={() => {
          drag.current = null;
        }}
        onPointerLeave={() => {
          drag.current = null;
        }}
      >
        {links.map((link) => {
          const a = points[link.source_id];
          const b = points[link.target_id];
          if (!a || !b) return null;
          const hot = selectedId != null && (link.source_id === selectedId || link.target_id === selectedId);
          return (
            <line
              key={`${link.source_id}-${link.target_id}`}
              x1={a.x}
              y1={a.y}
              x2={b.x}
              y2={b.y}
              stroke={hot ? "#7f6df2" : "#3a3a3a"}
              strokeWidth={hot ? 1.6 : 1}
              strokeOpacity={selectedId != null && !hot ? 0.25 : 0.9}
            />
          );
        })}
        {concepts.map((concept) => {
          const point = points[concept.id];
          if (!point) return null;
          const active = concept.id === selectedId;
          const dim = selectedId != null && !neighbors.has(concept.id);
          const r = active ? 9 : 6 + Math.min(4, concept.sighting_count);
          return (
            <g
              key={concept.id}
              transform={`translate(${point.x} ${point.y})`}
              opacity={dim ? 0.72 : 1}
              className="cursor-pointer"
              onPointerDown={(event) => {
                event.stopPropagation();
                drag.current = concept.id;
                onSelect(concept.id);
              }}
            >
              <circle r={r} fill={active ? "#7f6df2" : "#d0d0d0"} />
              <text x={r + 8} y={4} fill="#d4d4d4" fontSize={13} fontFamily="-apple-system, Segoe UI, sans-serif">
                {concept.name}
              </text>
            </g>
          );
        })}
      </svg>
    </div>
  );
}
