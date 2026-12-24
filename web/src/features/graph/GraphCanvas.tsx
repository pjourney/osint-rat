import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type PointerEvent as ReactPointerEvent,
  type WheelEvent as ReactWheelEvent,
} from "react";
import type { Entity, Provenance, Relationship } from "../../api/types";
import { provenanceBadge } from "../../api/client";
import { entityDisplay, kindOf } from "../../lib/format";
import { communityColor, GRAPH_COLORS, kindColor } from "./colors";
import {
  computeLayout,
  layoutBounds,
  type LayoutKind,
  type LayoutPoint,
} from "./layout";
import type { EgoDiffRole, HighlightSet } from "./state";
import type { TemporalDeltaStatus } from "./temporalDiff";

export type CanvasNode = {
  entity: Entity;
  hop?: number;
  communityId?: number | null;
  temporalStatus?: TemporalDeltaStatus;
};

export type CanvasEdge = {
  relationship: Relationship;
  temporalStatus?: TemporalDeltaStatus;
};

export type SuggestedCanvasEdge = {
  key: string;
  fromId: string;
  toId: string;
  active?: boolean;
};

type Props = {
  nodes: CanvasNode[];
  edges: CanvasEdge[];
  suggestedEdges?: SuggestedCanvasEdge[];
  layoutKind: LayoutKind;
  anchorId: string | null;
  selectedNodeId: string | null;
  selectedEdgeId: string | null;
  hoverNodeId: string | null;
  highlight: HighlightSet;
  showCentrality: boolean;
  pagerankById: Map<string, number>;
  maxPagerank: number;
  showCommunities: boolean;
  showBridges: boolean;
  bridgeNodeIds: Set<string>;
  bridgeEdgeIds: Set<string>;
  egoDiffActive: boolean;
  nodeEgoRole: (id: string) => EgoDiffRole;
  edgeEgoRole: (id: string) => EgoDiffRole;
  temporalActive?: boolean;
  pinnedIds: Set<string>;
  pinnedPositions: Map<string, LayoutPoint>;
  onSelectNode: (id: string | null) => void;
  onSelectEdge: (id: string | null) => void;
  onSelectSuggestedEdge?: (key: string | null) => void;
  onHoverNode: (id: string | null) => void;
  onPinNode: (id: string, point: LayoutPoint) => void;
  onUnpinNode: (id: string) => void;
  fitToken: number;
  fitSelectionToken?: number;
  resetToken: number;
  zoomInToken: number;
  zoomOutToken: number;
  onViewportChange?: (info: { zoom: number; nodeCount: number; edgeCount: number }) => void;
  onLayoutSnapshot?: (info: {
    positions: Map<string, LayoutPoint>;
    pan: { x: number; y: number };
    zoom: number;
    width: number;
    height: number;
  }) => void;
};

type DragState =
  | { mode: "pan"; startX: number; startY: number; originX: number; originY: number }
  | {
      mode: "node";
      id: string;
      startX: number;
      startY: number;
      origin: LayoutPoint;
    };

const NODE_BASE_R = 9;
const MIN_ZOOM = 0.2;
const MAX_ZOOM = 4;

export function GraphCanvas({
  nodes,
  edges,
  suggestedEdges = [],
  layoutKind,
  anchorId,
  selectedNodeId,
  selectedEdgeId,
  hoverNodeId,
  highlight,
  showCentrality,
  pagerankById,
  maxPagerank,
  showCommunities,
  showBridges,
  bridgeNodeIds,
  bridgeEdgeIds,
  egoDiffActive,
  nodeEgoRole,
  edgeEgoRole,
  temporalActive = false,
  pinnedIds,
  pinnedPositions,
  onSelectNode,
  onSelectEdge,
  onSelectSuggestedEdge,
  onHoverNode,
  onPinNode,
  onUnpinNode,
  fitToken,
  fitSelectionToken = 0,
  resetToken,
  zoomInToken,
  zoomOutToken,
  onViewportChange,
  onLayoutSnapshot,
}: Props) {
  const containerRef = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ width: 1200, height: 800 });
  const [pan, setPan] = useState({ x: 0, y: 0 });
  const [zoom, setZoom] = useState(1);
  const [drag, setDrag] = useState<DragState | null>(null);
  const [tooltip, setTooltip] = useState<{ x: number; y: number; text: string } | null>(null);

  useEffect(() => {
    const el = containerRef.current;
    if (!el) {
      return;
    }
    const observer = new ResizeObserver((entries) => {
      const entry = entries[0];
      if (!entry) {
        return;
      }
      const { width, height } = entry.contentRect;
      setSize({
        width: Math.max(320, Math.floor(width)),
        height: Math.max(240, Math.floor(height)),
      });
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  const layoutNodes = useMemo(
    () =>
      nodes.map((node) => ({
        id: node.entity.id,
        kind: kindOf(node.entity),
        hop: node.hop,
        communityId: node.communityId,
      })),
    [nodes],
  );

  const layoutEdges = useMemo(
    () =>
      edges.map((edge) => ({
        id: edge.relationship.id,
        from: edge.relationship.from_id,
        to: edge.relationship.to_id,
      })),
    [edges],
  );

  const computed = useMemo(
    () =>
      computeLayout({
        kind: layoutKind,
        nodes: layoutNodes,
        edges: layoutEdges,
        anchorId,
        width: size.width,
        height: size.height,
      }),
    [anchorId, layoutEdges, layoutKind, layoutNodes, size.height, size.width],
  );

  const positions = useMemo(() => {
    const next = new Map(computed.positions);
    for (const [id, point] of pinnedPositions) {
      if (next.has(id)) {
        next.set(id, point);
      }
    }
    return next;
  }, [computed.positions, pinnedPositions]);

  useEffect(() => {
    onViewportChange?.({ zoom, nodeCount: nodes.length, edgeCount: edges.length });
  }, [edges.length, nodes.length, onViewportChange, zoom]);

  useEffect(() => {
    onLayoutSnapshot?.({
      positions,
      pan,
      zoom,
      width: size.width,
      height: size.height,
    });
  }, [onLayoutSnapshot, pan, positions, size.height, size.width, zoom]);

  useEffect(() => {
    const bounds = layoutBounds(positions);
    if (!bounds) {
      return;
    }
    const pad = 48;
    const bw = Math.max(bounds.maxX - bounds.minX, 1);
    const bh = Math.max(bounds.maxY - bounds.minY, 1);
    const scale = Math.min(
      MAX_ZOOM,
      Math.max(MIN_ZOOM, Math.min((size.width - pad * 2) / bw, (size.height - pad * 2) / bh)),
    );
    setZoom(scale);
    setPan({
      x: size.width / 2 - ((bounds.minX + bounds.maxX) / 2) * scale,
      y: size.height / 2 - ((bounds.minY + bounds.maxY) / 2) * scale,
    });
  }, [fitToken]); // eslint-disable-line react-hooks/exhaustive-deps -- fit is intentional

  useEffect(() => {
    if (fitSelectionToken <= 0 || !selectedNodeId) {
      return;
    }
    const selected = positions.get(selectedNodeId);
    if (!selected) {
      return;
    }
    const neighborIds = new Set<string>([selectedNodeId]);
    for (const edge of edges) {
      if (edge.relationship.from_id === selectedNodeId) {
        neighborIds.add(edge.relationship.to_id);
      }
      if (edge.relationship.to_id === selectedNodeId) {
        neighborIds.add(edge.relationship.from_id);
      }
    }
    const subset = new Map<string, LayoutPoint>();
    for (const id of neighborIds) {
      const point = positions.get(id);
      if (point) {
        subset.set(id, point);
      }
    }
    const bounds = layoutBounds(subset);
    if (!bounds) {
      return;
    }
    const pad = 48;
    const bw = Math.max(bounds.maxX - bounds.minX, 1);
    const bh = Math.max(bounds.maxY - bounds.minY, 1);
    const scale = Math.min(
      MAX_ZOOM,
      Math.max(MIN_ZOOM, Math.min((size.width - pad * 2) / bw, (size.height - pad * 2) / bh)),
    );
    setZoom(scale);
    setPan({
      x: size.width / 2 - ((bounds.minX + bounds.maxX) / 2) * scale,
      y: size.height / 2 - ((bounds.minY + bounds.maxY) / 2) * scale,
    });
  }, [fitSelectionToken]); // eslint-disable-line react-hooks/exhaustive-deps -- fit selection is intentional

  useEffect(() => {
    setZoom(1);
    setPan({ x: 0, y: 0 });
  }, [resetToken]);

  useEffect(() => {
    if (zoomInToken <= 0) {
      return;
    }
    setZoom((value) => Math.min(MAX_ZOOM, value * 1.15));
  }, [zoomInToken]);

  useEffect(() => {
    if (zoomOutToken <= 0) {
      return;
    }
    setZoom((value) => Math.max(MIN_ZOOM, value / 1.15));
  }, [zoomOutToken]);

  const nodeById = useMemo(() => {
    const map = new Map<string, CanvasNode>();
    for (const node of nodes) {
      map.set(node.entity.id, node);
    }
    return map;
  }, [nodes]);

  const screenToWorld = (clientX: number, clientY: number): LayoutPoint => {
    const rect = containerRef.current?.getBoundingClientRect();
    const sx = clientX - (rect?.left ?? 0);
    const sy = clientY - (rect?.top ?? 0);
    return {
      x: (sx - pan.x) / zoom,
      y: (sy - pan.y) / zoom,
    };
  };

  const onWheel = (event: ReactWheelEvent) => {
    event.preventDefault();
    const rect = containerRef.current?.getBoundingClientRect();
    const mx = event.clientX - (rect?.left ?? 0);
    const my = event.clientY - (rect?.top ?? 0);
    const factor = event.deltaY < 0 ? 1.1 : 0.9;
    const nextZoom = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, zoom * factor));
    const wx = (mx - pan.x) / zoom;
    const wy = (my - pan.y) / zoom;
    setZoom(nextZoom);
    setPan({
      x: mx - wx * nextZoom,
      y: my - wy * nextZoom,
    });
  };

  const onPointerDownBackground = (event: ReactPointerEvent) => {
    if (event.button !== 0) {
      return;
    }
    try {
      (event.currentTarget as Element).setPointerCapture?.(event.pointerId);
    } catch {
      // jsdom and some hosts lack an active pointer for capture.
    }
    setDrag({
      mode: "pan",
      startX: event.clientX,
      startY: event.clientY,
      originX: pan.x,
      originY: pan.y,
    });
    onSelectNode(null);
    onSelectEdge(null);
  };

  const onPointerMove = (event: ReactPointerEvent) => {
    if (!drag) {
      return;
    }
    if (drag.mode === "pan") {
      setPan({
        x: drag.originX + (event.clientX - drag.startX),
        y: drag.originY + (event.clientY - drag.startY),
      });
      return;
    }
    const world = screenToWorld(event.clientX, event.clientY);
    onPinNode(drag.id, world);
  };

  const onPointerUp = () => {
    setDrag(null);
  };

  const hoverEntity = hoverNodeId ? nodeById.get(hoverNodeId)?.entity : null;

  return (
    <div
      ref={containerRef}
      className="relative h-full w-full overflow-hidden"
      style={{ background: "var(--bg-0)" }}
      data-testid="graph-canvas"
      onWheel={onWheel}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
      onPointerLeave={() => {
        onPointerUp();
        onHoverNode(null);
        setTooltip(null);
      }}
    >
      <svg width={size.width} height={size.height} className="block h-full w-full touch-none">
        <defs>
          <marker
            id="edge-arrow"
            viewBox="0 0 10 10"
            refX="9"
            refY="5"
            markerWidth="6"
            markerHeight="6"
            orient="auto-start-reverse"
          >
            <path d="M 0 0 L 10 5 L 0 10 z" fill={GRAPH_COLORS.arrow} />
          </marker>
          <marker
            id="edge-arrow-path"
            viewBox="0 0 10 10"
            refX="9"
            refY="5"
            markerWidth="6"
            markerHeight="6"
            orient="auto-start-reverse"
          >
            <path d="M 0 0 L 10 5 L 0 10 z" fill={GRAPH_COLORS.pathEdge} />
          </marker>
          <marker
            id="edge-arrow-bridge"
            viewBox="0 0 10 10"
            refX="9"
            refY="5"
            markerWidth="6"
            markerHeight="6"
            orient="auto-start-reverse"
          >
            <path d="M 0 0 L 10 5 L 0 10 z" fill={GRAPH_COLORS.bridge} />
          </marker>
        </defs>
        <rect
          x={0}
          y={0}
          width={size.width}
          height={size.height}
          fill="transparent"
          onPointerDown={onPointerDownBackground}
        />
        <g transform={`translate(${pan.x} ${pan.y}) scale(${zoom})`}>
          {suggestedEdges.map((edge) => {
            const from = positions.get(edge.fromId);
            const to = positions.get(edge.toId);
            if (!from || !to) {
              return null;
            }
            const stroke = edge.active ? GRAPH_COLORS.suggestedActive : GRAPH_COLORS.suggested;
            return (
              <g key={`suggested-${edge.key}`}>
                <line
                  x1={from.x}
                  y1={from.y}
                  x2={to.x}
                  y2={to.y}
                  stroke={stroke}
                  strokeWidth={edge.active ? 1.8 : 1.2}
                  strokeDasharray="4 3"
                  opacity={0.85}
                  style={{ cursor: "pointer" }}
                  onClick={(event) => {
                    event.stopPropagation();
                    onSelectSuggestedEdge?.(edge.key);
                    onSelectEdge(null);
                    onSelectNode(null);
                  }}
                  data-testid={`suggested-edge-${edge.key}`}
                />
                <text
                  x={(from.x + to.x) / 2}
                  y={(from.y + to.y) / 2 - 4}
                  textAnchor="middle"
                  fontSize={8}
                  fill={GRAPH_COLORS.suggested}
                  className="mono"
                  style={{ pointerEvents: "none", userSelect: "none" }}
                >
                  ANL
                </text>
              </g>
            );
          })}
          {edges.map((edge) => {
            const rel = edge.relationship;
            const from = positions.get(rel.from_id);
            const to = positions.get(rel.to_id);
            if (!from || !to) {
              return null;
            }
            const isPath = highlight.edgeIds.has(rel.id);
            const isBridge = showBridges && bridgeEdgeIds.has(rel.id);
            const isSelected = selectedEdgeId === rel.id;
            const temporalStatus = temporalActive
              ? (edge.temporalStatus ?? "live")
              : "live";
            const egoRole =
              !temporalActive && egoDiffActive ? edgeEgoRole(rel.id) : "unknown";
            let stroke: string = GRAPH_COLORS.edge;
            let width = 1.1;
            let marker = "url(#edge-arrow)";
            let dash: string | undefined;
            let opacity = 0.95;
            if (temporalStatus === "added" || egoRole === "added") {
              stroke = GRAPH_COLORS.added;
              width = 1.8;
            } else if (temporalStatus === "removed" || egoRole === "removed") {
              stroke = GRAPH_COLORS.removed;
              width = 1.8;
              dash = "5 4";
              opacity = 0.55;
            } else if (
              (temporalActive && temporalStatus === "unchanged") ||
              (egoRole === "retained" && egoDiffActive)
            ) {
              stroke = GRAPH_COLORS.retained;
              opacity = 0.7;
            }
            if (isBridge) {
              stroke = GRAPH_COLORS.bridge;
              width = 2.2;
              marker = "url(#edge-arrow-bridge)";
            }
            if (isPath) {
              stroke = GRAPH_COLORS.pathEdge;
              width = 2.4;
              marker = "url(#edge-arrow-path)";
            }
            if (isSelected) {
              width += 0.8;
            }
            const mx = (from.x + to.x) / 2;
            const my = (from.y + to.y) / 2;
            return (
              <g key={rel.id}>
                <line
                  x1={from.x}
                  y1={from.y}
                  x2={to.x}
                  y2={to.y}
                  stroke={stroke}
                  strokeWidth={width}
                  strokeDasharray={dash}
                  markerEnd={marker}
                  opacity={opacity}
                  style={{ cursor: "pointer" }}
                  onClick={(event) => {
                    event.stopPropagation();
                    onSelectEdge(rel.id);
                    onSelectNode(null);
                  }}
                  data-testid={`graph-edge-${rel.seq}`}
                  data-temporal-status={temporalActive ? temporalStatus : undefined}
                />
                <text
                  x={mx}
                  y={my - 4}
                  textAnchor="middle"
                  fontSize={9}
                  fill={GRAPH_COLORS.edgeLabel}
                  className="mono"
                  style={{ pointerEvents: "none", userSelect: "none" }}
                >
                  {rel.kind}
                </text>
              </g>
            );
          })}
          {nodes.map((node) => {
            const entity = node.entity;
            const pos = positions.get(entity.id);
            if (!pos) {
              return null;
            }
            const kind = kindOf(entity);
            const pr = pagerankById.get(entity.id);
            const scale =
              showCentrality && pr !== undefined && maxPagerank > 0
                ? 0.85 + (pr / maxPagerank) * 1.6
                : 1;
            const r = NODE_BASE_R * scale;
            const isSelected = selectedNodeId === entity.id;
            const isHover = hoverNodeId === entity.id;
            const isHighlight = highlight.nodeIds.has(entity.id);
            const isBridge = showBridges && bridgeNodeIds.has(entity.id);
            const isPinned = pinnedIds.has(entity.id);
            const temporalStatus = temporalActive
              ? (node.temporalStatus ?? "live")
              : "live";
            const egoRole =
              !temporalActive && egoDiffActive ? nodeEgoRole(entity.id) : "unknown";
            let fill =
              showCommunities && node.communityId !== undefined && node.communityId !== null
                ? communityColor(node.communityId)
                : kindColor(kind);
            let nodeOpacity = 1;
            let nodeDash: string | undefined;
            if (temporalStatus === "added" || egoRole === "added") {
              fill = GRAPH_COLORS.added;
            } else if (temporalStatus === "removed" || egoRole === "removed") {
              fill = GRAPH_COLORS.removed;
              nodeOpacity = 0.55;
              nodeDash = "3 3";
            } else if (
              (temporalActive && temporalStatus === "unchanged") ||
              (egoRole === "retained" && egoDiffActive)
            ) {
              fill = GRAPH_COLORS.retained;
              nodeOpacity = 0.75;
            }
            let stroke = isSelected || isHover ? GRAPH_COLORS.selected : "rgba(11,15,20,0.85)";
            let strokeWidth = isSelected ? 2.4 : 1.2;
            if (isBridge) {
              stroke = GRAPH_COLORS.articulation;
              strokeWidth = 2.6;
            }
            if (isHighlight) {
              stroke = GRAPH_COLORS.path;
              strokeWidth = 2.8;
            }
            return (
              <g
                key={entity.id}
                transform={`translate(${pos.x} ${pos.y})`}
                style={{ cursor: "grab" }}
                onPointerDown={(event) => {
                  event.stopPropagation();
                  try {
                    (event.currentTarget as Element).setPointerCapture?.(event.pointerId);
                  } catch {
                    // jsdom and some hosts lack an active pointer for capture.
                  }
                  setDrag({
                    mode: "node",
                    id: entity.id,
                    startX: event.clientX,
                    startY: event.clientY,
                    origin: pos,
                  });
                  onSelectNode(entity.id);
                  onSelectEdge(null);
                }}
                onDoubleClick={(event) => {
                  event.stopPropagation();
                  if (isPinned) {
                    onUnpinNode(entity.id);
                  } else {
                    onPinNode(entity.id, pos);
                  }
                }}
                onPointerEnter={(event) => {
                  onHoverNode(entity.id);
                  const rect = containerRef.current?.getBoundingClientRect();
                  setTooltip({
                    x: event.clientX - (rect?.left ?? 0) + 12,
                    y: event.clientY - (rect?.top ?? 0) + 12,
                    text: `${entityDisplay(entity)} · E-${entity.seq} · ${kind} · ${provenanceBadge(entity.provenance)}`,
                  });
                }}
                onPointerLeave={() => {
                  onHoverNode(null);
                  setTooltip(null);
                }}
                data-testid={`graph-node-${entity.seq}`}
                data-temporal-status={temporalActive ? temporalStatus : undefined}
              >
                <circle
                  r={r + 3}
                  fill="transparent"
                  stroke={isHighlight ? GRAPH_COLORS.path : "transparent"}
                  strokeWidth={isHighlight ? 1.5 : 0}
                  opacity={0.55}
                />
                <circle
                  r={r}
                  fill={fill}
                  stroke={stroke}
                  strokeWidth={strokeWidth}
                  strokeDasharray={nodeDash}
                  opacity={nodeOpacity}
                />
                {isPinned && (
                  <circle r={2.2} cx={r * 0.55} cy={-r * 0.55} fill="#f8fafc" />
                )}
                <text
                  y={r + 11}
                  textAnchor="middle"
                  fontSize={9}
                  fill="var(--text-muted)"
                  className="mono"
                  style={{ pointerEvents: "none", userSelect: "none" }}
                >
                  {truncateLabel(entityDisplay(entity), 18)}
                </text>
              </g>
            );
          })}
        </g>
      </svg>

      {tooltip && (
        <div
          className="pointer-events-none absolute z-10 max-w-xs rounded-[3px] border px-2 py-1 text-[11px] shadow-lg"
          style={{
            left: tooltip.x,
            top: tooltip.y,
            background: "var(--bg-2)",
            borderColor: "var(--border-strong)",
            color: "var(--text)",
          }}
          data-testid="graph-tooltip"
        >
          {tooltip.text}
        </div>
      )}

      {hoverEntity && (
        <div className="sr-only" aria-live="polite">
          {entityDisplay(hoverEntity)}
        </div>
      )}
    </div>
  );
}

function truncateLabel(value: string, max: number): string {
  if (value.length <= max) {
    return value;
  }
  return `${value.slice(0, max - 1)}…`;
}

export function provenanceGlyph(provenance: Provenance | string): string {
  return provenanceBadge(provenance);
}
