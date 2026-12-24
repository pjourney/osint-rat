import { useEffect, useMemo, useState, type CSSProperties, type ReactNode } from "react";
import type { ApiClient } from "../../api/client";
import { provenanceBadge } from "../../api/client";
import type {
  AppView,
  CaseEvent,
  Entity,
  Finding,
  GeoArc,
  GeoFeature,
  GeoView,
  Marking,
  ProvenanceBadgeCode,
  Relationship,
  Source,
  TimelineItem,
} from "../../api/types";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import { entityDisplay, formatTimestamp, kindOf } from "../../lib/format";
import { kindColor } from "../graph/colors";
import { GraphExportPopover } from "../graph/GraphExportPopover";
import {
  buildPresentationEdges,
  buildPresentationNodes,
} from "../graph/graphExport";
import { computeLayout } from "../graph/layout";
import {
  captureGraphLens,
  formatLensCaption,
  type GraphLensSnapshot,
  type GraphLayoutMode,
} from "../graph/lensState";
import { PinnedLensesPopover } from "../graph/PinnedLensesPopover";
import {
  MAP_HEIGHT,
  MAP_WIDTH,
  greatCircleArcPath,
  polygonToSvgPath,
  projectEquirectangular,
} from "../geo/geoProjection";
import { WORLD_LAND_POLYGONS } from "../geo/worldMapPolygons";
import {
  buildHistogramBuckets,
  buildTimelineItems,
} from "../timeline/buildTimeline";
import { TimelineHistogram } from "../timeline/TimelineHistogram";
import {
  PROVENANCE_FILTERS,
  TRIAD_LAYOUTS,
  clearTriadSelection,
  clearTriadTimeWindow,
  computeTriadCounts,
  createInitialTriadState,
  deleteAnalyticalLens,
  filterGraphForTriad,
  filterMapForTriad,
  filterTimelineForTriad,
  isTimelineItemRelated,
  layoutShowsGraph,
  layoutShowsMap,
  layoutShowsTimeline,
  oneHopNeighborhood,
  saveAnalyticalLens,
  selectTriadEntity,
  setTriadLayout,
  setTriadTimeWindow,
  switchAnalyticalLens,
  toggleTriadProvenance,
  triadCrossFilters,
  type TriadLayout,
  type TriadState,
} from "./triadState";

const MARKER_COLORS: Record<ProvenanceBadgeCode, string> = {
  COL: "#5b91e0",
  EXT: "#4db6ac",
  ANL: "#d4923c",
  AI: "#8f79e3",
};

const LAYOUT_LABELS: Record<TriadLayout, string> = {
  triad: "Triad",
  "graph-map": "Graph · Map",
  "graph-timeline": "Graph · Timeline",
  "map-timeline": "Map · Timeline",
};

type Props = {
  client: ApiClient;
  caseId: string;
  caseName?: string;
  caseMarking?: Marking;
  entities: Entity[];
  relationships: Relationship[];
  events: CaseEvent[];
  findings: Finding[];
  sources: Source[];
  onSelectEntity: (entityId: string | null) => void;
  onExpandView: (view: Extract<AppView, "graph" | "map" | "timeline">) => void;
};

type BundleError = string | null;

export function TriadWorkspace({
  client,
  caseId,
  caseName = "Investigation",
  caseMarking = "unmarked",
  entities,
  relationships,
  events,
  findings,
  sources,
  onSelectEntity,
  onExpandView,
}: Props) {
  const [state, setState] = useState<TriadState>(createInitialTriadState);
  const [geo, setGeo] = useState<GeoView | null>(null);
  const [geoError, setGeoError] = useState<BundleError>(null);
  const [lensName, setLensName] = useState("");
  const [hoverNodeId, setHoverNodeId] = useState<string | null>(null);
  const [exportOpen, setExportOpen] = useState(false);
  const [lensesOpen, setLensesOpen] = useState(false);
  const [showLegend, setShowLegend] = useState(true);
  const [showBanner, setShowBanner] = useState(true);

  useEffect(() => {
    let cancelled = false;
    void (async () => {
      try {
        const view = await client.getGeo(caseId);
        if (!cancelled) {
          setGeo(view);
          setGeoError(null);
        }
      } catch (error) {
        if (!cancelled) {
          setGeo(null);
          setGeoError(error instanceof Error ? error.message : "Failed to load geo");
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [caseId, client]);

  const filters = useMemo(() => triadCrossFilters(state), [state]);

  const timelineAll = useMemo(() => {
    const base = buildTimelineItems({ events, findings, sources });
    return attachEntityHints(base, entities, findings, sources);
  }, [entities, events, findings, sources]);

  const filteredGraph = useMemo(
    () => filterGraphForTriad(entities, relationships, filters),
    [entities, filters, relationships],
  );
  const filteredMap = useMemo(
    () => filterMapForTriad(geo?.points ?? [], geo?.arcs ?? [], filters),
    [filters, geo],
  );
  const filteredTimeline = useMemo(
    () => filterTimelineForTriad(timelineAll, filters),
    [filters, timelineAll],
  );
  const neighborhood = useMemo(
    () => oneHopNeighborhood(state.selectedEntityId, relationships),
    [relationships, state.selectedEntityId],
  );
  const buckets = useMemo(
    () => buildHistogramBuckets(timelineAll),
    [timelineAll],
  );
  const counts = useMemo(
    () =>
      computeTriadCounts({
        graph: filteredGraph,
        map: filteredMap,
        timeline: filteredTimeline,
      }),
    [filteredGraph, filteredMap, filteredTimeline],
  );

  const lensSnapshot = useMemo(
    () =>
      captureGraphLens({
        layoutMode: state.layout as GraphLayoutMode,
        provenanceFilters: [...state.provenances],
        asOf: state.timeWindow.end,
        diffFrom: state.timeWindow.start,
        diffTo: state.timeWindow.end,
        selectedEntityIds: state.selectedEntityId ? [state.selectedEntityId] : [],
        focusedEntityId: state.selectedEntityId,
        showLegend,
        showBanner,
      }),
    [showBanner, showLegend, state],
  );

  const presentationExport = useMemo(() => {
    const width = 640;
    const height = 320;
    const layout = computeLayout({
      kind: state.selectedEntityId ? "radial" : "force",
      nodes: filteredGraph.entities.map((entity) => ({
        id: entity.id,
        kind: kindOf(entity),
      })),
      edges: filteredGraph.relationships.map((relationship) => ({
        id: relationship.id,
        from: relationship.from_id,
        to: relationship.to_id,
      })),
      anchorId: state.selectedEntityId,
      width,
      height,
      iterations: 40,
    });
    const nodes = buildPresentationNodes(
      filteredGraph.entities,
      layout.positions,
      kindOf,
      entityDisplay,
    );
    const visible = new Set(nodes.map((node) => node.id));
    const edges = buildPresentationEdges(filteredGraph.relationships, visible);
    return { nodes, edges };
  }, [filteredGraph, state.selectedEntityId]);

  const applyPinnedLens = (snapshot: GraphLensSnapshot, _name: string) => {
    const layout = TRIAD_LAYOUTS.includes(snapshot.layoutMode as TriadLayout)
      ? (snapshot.layoutMode as TriadLayout)
      : state.layout;
    setShowLegend(snapshot.showLegend);
    setShowBanner(snapshot.showBanner);
    setState((current) => ({
      ...current,
      layout,
      provenances: new Set(snapshot.provenanceFilters),
      timeWindow: {
        start: snapshot.diffFrom,
        end: snapshot.diffTo ?? snapshot.asOf,
      },
      selectedEntityId: snapshot.focusedEntityId ?? snapshot.selectedEntityIds[0] ?? null,
      activeLensId: null,
    }));
    onSelectEntity(snapshot.focusedEntityId ?? snapshot.selectedEntityIds[0] ?? null);
  };

  const selectEntity = (entityId: string | null) => {
    setState((current) => selectTriadEntity(current, entityId));
    onSelectEntity(entityId);
  };

  const showGraph = layoutShowsGraph(state.layout);
  const showMap = layoutShowsMap(state.layout);
  const showTimeline = layoutShowsTimeline(state.layout);

  return (
    <div className="flex h-full min-h-0 flex-col animate-fade-rise" data-testid="triad-workspace">
      <header
        className="flex flex-wrap items-start justify-between gap-3 border-b px-4 py-3"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      >
        <div>
          <div className="text-[10px] uppercase tracking-[0.16em]" style={{ color: "var(--text-faint)" }}>
            Synchronized Gotham Triad
          </div>
          <h1 className="mt-1 text-[18px] font-semibold tracking-tight">
            Graph · Map · Timeline
          </h1>
          <p className="mt-1 max-w-2xl text-[12px]" style={{ color: "var(--text-muted)" }}>
            Shared selection, provenance, and temporal brushing across all three panes.
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-1" data-testid="triad-provenance-pills">
          {PROVENANCE_FILTERS.map((code) => {
            const active = state.provenances.has(code);
            return (
              <button
                key={code}
                type="button"
                className="rounded-[2px] border px-2 py-0.5 text-[11px] mono"
                style={{
                  borderColor: active ? MARKER_COLORS[code] : "var(--border)",
                  color: active ? MARKER_COLORS[code] : "var(--text-muted)",
                  background: active ? "var(--accent-soft)" : "transparent",
                }}
                onClick={() => setState((current) => toggleTriadProvenance(current, code))}
                data-testid={`triad-prov-${code}`}
              >
                {code}
              </button>
            );
          })}
        </div>
      </header>

      <StatusBar
        state={state}
        counts={counts}
        lensName={lensName}
        onLensNameChange={setLensName}
        onSetLayout={(layout) => setState((current) => setTriadLayout(current, layout))}
        onClearTime={() => setState((current) => clearTriadTimeWindow(current))}
        onClearSelection={() => {
          setState((current) => clearTriadSelection(current));
          onSelectEntity(null);
        }}
        onSaveLens={() => {
          setState((current) => saveAnalyticalLens(current, lensName));
          setLensName("");
        }}
        onSwitchLens={(id) => {
          setState((current) => {
            const next = switchAnalyticalLens(current, id);
            onSelectEntity(next.selectedEntityId);
            return next;
          });
        }}
        onDeleteLens={(id) => setState((current) => deleteAnalyticalLens(current, id))}
        pinnedLenses={
          <PinnedLensesPopover
            client={client}
            caseId={caseId}
            snapshot={lensSnapshot}
            open={lensesOpen}
            onOpenChange={(next) => {
              setLensesOpen(next);
              if (next) {
                setExportOpen(false);
              }
            }}
            onApply={applyPinnedLens}
          />
        }
        exportControl={
          <GraphExportPopover
            caseName={caseName}
            caseMarking={caseMarking}
            lensCaption={formatLensCaption(lensSnapshot)}
            nodes={presentationExport.nodes}
            edges={presentationExport.edges}
            open={exportOpen}
            onOpenChange={(next) => {
              setExportOpen(next);
              if (next) {
                setLensesOpen(false);
              }
            }}
          />
        }
      />

      {geoError && (
        <div className="px-4 py-2 text-[12px]" style={{ color: "var(--danger)" }} data-testid="triad-geo-error">
          {geoError}
        </div>
      )}

      <div
        className="grid min-h-0 flex-1 gap-2 p-3"
        style={gridTemplate(state.layout)}
        data-testid={`triad-layout-${state.layout}`}
      >
        {showGraph && (
          <PaneShell
            title="Graph"
            testId="triad-graph-pane"
            onExpand={() => onExpandView("graph")}
            expandLabel="Expand → Graph"
          >
            <CompactGraphPane
              entities={filteredGraph.entities}
              relationships={filteredGraph.relationships}
              selectedEntityId={state.selectedEntityId}
              neighborhood={neighborhood}
              hoverNodeId={hoverNodeId}
              onHover={setHoverNodeId}
              onSelect={selectEntity}
            />
          </PaneShell>
        )}
        {showMap && (
          <PaneShell
            title="Map"
            testId="triad-map-pane"
            onExpand={() => onExpandView("map")}
            expandLabel="Expand → Map"
          >
            <CompactMapPane
              points={filteredMap.points}
              arcs={filteredMap.arcs}
              selectedEntityId={state.selectedEntityId}
              onSelect={selectEntity}
            />
          </PaneShell>
        )}
        {showTimeline && (
          <PaneShell
            title="Timeline"
            testId="triad-timeline-pane"
            onExpand={() => onExpandView("timeline")}
            expandLabel="Expand → Timeline"
            className={state.layout === "triad" ? "col-span-2" : undefined}
          >
            <CompactTimelinePane
              buckets={buckets}
              items={filteredTimeline}
              timeWindow={state.timeWindow}
              selectedEntityId={state.selectedEntityId}
              onSelectBucket={(start, end) => {
                setState((current) => {
                  const same =
                    current.timeWindow.start === start && current.timeWindow.end === end;
                  if (same) {
                    return clearTriadTimeWindow(current);
                  }
                  return setTriadTimeWindow(current, { start, end });
                });
              }}
              onSelectItem={(item) => {
                const related = item.entityIds[0] ?? null;
                if (related) {
                  selectEntity(related);
                }
              }}
            />
          </PaneShell>
        )}
      </div>
    </div>
  );
}

function gridTemplate(layout: TriadLayout): CSSProperties {
  switch (layout) {
    case "graph-map":
      return {
        gridTemplateColumns: "1fr 1fr",
        gridTemplateRows: "1fr",
      };
    case "graph-timeline":
    case "map-timeline":
      return {
        gridTemplateColumns: "1fr",
        gridTemplateRows: "1.2fr 0.8fr",
      };
    case "triad":
    default:
      return {
        gridTemplateColumns: "1fr 1fr",
        gridTemplateRows: "minmax(0, 1.2fr) minmax(0, 0.9fr)",
      };
  }
}

function StatusBar({
  state,
  counts,
  lensName,
  onLensNameChange,
  onSetLayout,
  onClearTime,
  onClearSelection,
  onSaveLens,
  onSwitchLens,
  onDeleteLens,
  pinnedLenses,
  exportControl,
}: {
  state: TriadState;
  counts: ReturnType<typeof computeTriadCounts>;
  lensName: string;
  onLensNameChange: (value: string) => void;
  onSetLayout: (layout: TriadLayout) => void;
  onClearTime: () => void;
  onClearSelection: () => void;
  onSaveLens: () => void;
  onSwitchLens: (id: string) => void;
  onDeleteLens: (id: string) => void;
  pinnedLenses: ReactNode;
  exportControl: ReactNode;
}) {
  return (
    <div
      className="flex flex-wrap items-center gap-2 border-b px-4 py-2 text-[11px]"
      style={{ borderColor: "var(--border)", background: "var(--bg-0)", color: "var(--text-muted)" }}
      data-testid="triad-status-bar"
    >
      <span className="mono" data-testid="triad-counts">
        Graph: {counts.graphNodes} nodes / {counts.graphEdges} edges · Map: {counts.mapPoints}{" "}
        pts / {counts.mapArcs} arcs · Timeline: {counts.timelineItems} items
      </span>
      {(state.timeWindow.start || state.timeWindow.end) && (
        <button
          type="button"
          className="rounded-[2px] border px-1.5 py-0.5"
          style={{ borderColor: "var(--accent)", color: "var(--accent)" }}
          onClick={onClearTime}
          data-testid="triad-clear-time"
        >
          Time {formatTimestamp(state.timeWindow.start)} → {formatTimestamp(state.timeWindow.end)} ✕
        </button>
      )}
      {state.selectedEntityId && (
        <button
          type="button"
          className="rounded-[2px] border px-1.5 py-0.5"
          style={{ borderColor: "var(--border)", color: "var(--text)" }}
          onClick={onClearSelection}
          data-testid="triad-clear-selection"
        >
          Sel {state.selectedEntityId.slice(0, 8)} ✕
        </button>
      )}
      <span className="mx-1 h-4 w-px" style={{ background: "var(--border)" }} />
      {TRIAD_LAYOUTS.map((layout) => {
        const active = state.layout === layout;
        return (
          <button
            key={layout}
            type="button"
            className="rounded-[2px] border px-1.5 py-0.5"
            style={{
              borderColor: active ? "var(--accent)" : "var(--border)",
              color: active ? "var(--accent)" : "var(--text-muted)",
              background: active ? "var(--accent-soft)" : "transparent",
            }}
            onClick={() => onSetLayout(layout)}
            data-testid={`triad-layout-btn-${layout}`}
          >
            {LAYOUT_LABELS[layout]}
          </button>
        );
      })}
      <span className="mx-1 h-4 w-px" style={{ background: "var(--border)" }} />
      {pinnedLenses}
      {exportControl}
      <span className="mx-1 h-4 w-px" style={{ background: "var(--border)" }} />
      <div className="flex flex-wrap items-center gap-1" data-testid="triad-lenses">
        <input
          value={lensName}
          onChange={(event) => onLensNameChange(event.target.value)}
          placeholder="Session lens"
          className="rounded-[2px] border bg-transparent px-1.5 py-0.5 text-[11px]"
          style={{ borderColor: "var(--border)", width: 110 }}
          data-testid="triad-lens-name"
        />
        <button
          type="button"
          className="rounded-[2px] border px-1.5 py-0.5"
          style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
          onClick={onSaveLens}
          data-testid="triad-lens-save"
        >
          Save session
        </button>
        {state.lenses.map((lens) => {
          const active = state.activeLensId === lens.id;
          return (
            <span key={lens.id} className="inline-flex items-center gap-0.5">
              <button
                type="button"
                className="rounded-[2px] border px-1.5 py-0.5"
                style={{
                  borderColor: active ? "var(--accent)" : "var(--border)",
                  color: active ? "var(--accent)" : "var(--text-muted)",
                }}
                onClick={() => onSwitchLens(lens.id)}
                data-testid={`triad-lens-${lens.id}`}
              >
                {lens.name}
              </button>
              <button
                type="button"
                className="rounded-[2px] border px-1 py-0.5"
                style={{ borderColor: "var(--border)", color: "var(--text-faint)" }}
                onClick={() => onDeleteLens(lens.id)}
                data-testid={`triad-lens-delete-${lens.id}`}
                aria-label={`Delete lens ${lens.name}`}
              >
                ×
              </button>
            </span>
          );
        })}
      </div>
    </div>
  );
}

function PaneShell({
  title,
  testId,
  onExpand,
  expandLabel,
  className,
  children,
}: {
  title: string;
  testId: string;
  onExpand: () => void;
  expandLabel: string;
  className?: string;
  children: ReactNode;
}) {
  return (
    <section
      className={`flex min-h-0 flex-col overflow-hidden rounded-[3px] border ${className ?? ""}`}
      style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      data-testid={testId}
    >
      <div
        className="flex items-center justify-between border-b px-2 py-1.5"
        style={{ borderColor: "var(--border)" }}
      >
        <span className="text-[11px] font-semibold tracking-wide">{title}</span>
        <button
          type="button"
          className="rounded-[2px] border px-1.5 py-0.5 text-[10px]"
          style={{ borderColor: "var(--border)", color: "var(--text-faint)" }}
          onClick={onExpand}
          data-testid={`${testId}-expand`}
        >
          {expandLabel}
        </button>
      </div>
      <div className="min-h-0 flex-1 overflow-hidden">{children}</div>
    </section>
  );
}

function CompactGraphPane({
  entities,
  relationships,
  selectedEntityId,
  neighborhood,
  hoverNodeId,
  onHover,
  onSelect,
}: {
  entities: Entity[];
  relationships: Relationship[];
  selectedEntityId: string | null;
  neighborhood: Set<string>;
  hoverNodeId: string | null;
  onHover: (id: string | null) => void;
  onSelect: (id: string | null) => void;
}) {
  const width = 640;
  const height = 320;
  const layout = useMemo(
    () =>
      computeLayout({
        kind: selectedEntityId ? "radial" : "force",
        nodes: entities.map((entity) => ({
          id: entity.id,
          kind: kindOf(entity),
        })),
        edges: relationships.map((relationship) => ({
          id: relationship.id,
          from: relationship.from_id,
          to: relationship.to_id,
        })),
        anchorId: selectedEntityId,
        width,
        height,
        iterations: 40,
      }),
    [entities, height, relationships, selectedEntityId, width],
  );
  const hoverEntity = entities.find((entity) => entity.id === hoverNodeId) ?? null;

  return (
    <div className="relative h-full w-full" data-testid="triad-graph-canvas">
      {hoverEntity && (
        <div
          className="pointer-events-none absolute left-2 top-2 z-10 rounded-[2px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
          data-testid="triad-graph-tooltip"
        >
          {entityDisplay(hoverEntity)} · {kindOf(hoverEntity)}
        </div>
      )}
      <svg
        viewBox={`0 0 ${width} ${height}`}
        className="h-full w-full"
        role="img"
        aria-label="Synchronized triad graph"
      >
        <rect width={width} height={height} fill="transparent" />
        {relationships.map((relationship) => {
          const from = layout.positions.get(relationship.from_id);
          const to = layout.positions.get(relationship.to_id);
          if (!from || !to) {
            return null;
          }
          const inNeighborhood =
            neighborhood.size === 0 ||
            (neighborhood.has(relationship.from_id) && neighborhood.has(relationship.to_id));
          return (
            <line
              key={relationship.id}
              x1={from.x}
              y1={from.y}
              x2={to.x}
              y2={to.y}
              stroke="var(--border-strong)"
              strokeWidth={1}
              opacity={inNeighborhood ? 0.9 : 0.2}
              data-testid={`triad-graph-edge-${relationship.id}`}
            />
          );
        })}
        {entities.map((entity) => {
          const point = layout.positions.get(entity.id);
          if (!point) {
            return null;
          }
          const selected = entity.id === selectedEntityId;
          const inNeighborhood = neighborhood.size === 0 || neighborhood.has(entity.id);
          return (
            <g
              key={entity.id}
              transform={`translate(${point.x} ${point.y})`}
              style={{ cursor: "pointer" }}
              onClick={() => onSelect(entity.id)}
              onMouseEnter={() => onHover(entity.id)}
              onMouseLeave={() => onHover(null)}
              data-testid={`triad-graph-node-${entity.id}`}
              opacity={inNeighborhood ? 1 : 0.25}
            >
              <circle
                r={selected ? 9 : 7}
                fill={kindColor(kindOf(entity))}
                stroke={selected ? "#e2e8f0" : "#0b0f14"}
                strokeWidth={selected ? 2 : 1}
              />
              <title>{entityDisplay(entity)}</title>
            </g>
          );
        })}
      </svg>
      {entities.length === 0 && (
        <div
          className="absolute inset-0 flex items-center justify-center text-[11px]"
          style={{ color: "var(--text-faint)" }}
        >
          No graph nodes in the current filter window.
        </div>
      )}
    </div>
  );
}

function CompactMapPane({
  points,
  arcs,
  selectedEntityId,
  onSelect,
}: {
  points: GeoFeature[];
  arcs: GeoArc[];
  selectedEntityId: string | null;
  onSelect: (id: string | null) => void;
}) {
  const [hover, setHover] = useState<string | null>(null);

  return (
    <div className="relative h-full w-full" data-testid="triad-map-canvas">
      {hover && (
        <div
          className="pointer-events-none absolute bottom-2 left-2 z-10 rounded-[2px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
          data-testid="triad-map-tooltip"
        >
          {hover}
        </div>
      )}
      <svg
        viewBox={`0 0 ${MAP_WIDTH} ${MAP_HEIGHT}`}
        className="h-full w-full"
        role="img"
        aria-label="Synchronized triad map"
        data-testid="triad-map-svg"
      >
        <rect width={MAP_WIDTH} height={MAP_HEIGHT} fill="#0b0f14" />
        {WORLD_LAND_POLYGONS.map((ring, index) => (
          <path
            key={`land-${index}`}
            d={polygonToSvgPath(ring)}
            fill="#161d26"
            stroke="#242f3d"
            strokeWidth={0.6}
          />
        ))}
        {arcs.map((arc) => {
          const incident =
            !selectedEntityId ||
            arc.from_id === selectedEntityId ||
            arc.to_id === selectedEntityId;
          return (
            <path
              key={arc.relationship_id}
              d={greatCircleArcPath(
                { lon: arc.from_lon, lat: arc.from_lat },
                { lon: arc.to_lon, lat: arc.to_lat },
              )}
              fill="none"
              stroke={incident ? "#5b91e0" : "#314053"}
              strokeWidth={incident ? 1.6 : 1}
              opacity={incident ? 1 : 0.35}
              style={{ cursor: "pointer" }}
              onClick={() => onSelect(arc.from_id)}
              data-testid={`triad-map-arc-${arc.relationship_id}`}
            />
          );
        })}
        {points.map((point) => {
          const projected = projectEquirectangular(point.lon, point.lat);
          const badge = provenanceBadge(point.provenance);
          const selected = point.id === selectedEntityId;
          return (
            <g
              key={point.id}
              transform={`translate(${projected.x} ${projected.y})`}
              style={{ cursor: "pointer" }}
              onClick={() => {
                if (point.record_kind === "entity") {
                  onSelect(point.id);
                }
              }}
              onMouseEnter={() =>
                setHover(`${point.label} · ${point.short_ref}`)
              }
              onMouseLeave={() => setHover(null)}
              data-testid={`triad-map-marker-${point.id}`}
            >
              <circle
                r={selected ? 5.5 : 4}
                fill={MARKER_COLORS[badge]}
                stroke={selected ? "#e2e8f0" : "#0b0f14"}
                strokeWidth={selected ? 1.5 : 0.8}
              />
            </g>
          );
        })}
      </svg>
      {points.length === 0 && (
        <div
          className="absolute inset-0 flex items-center justify-center text-[11px]"
          style={{ color: "var(--text-faint)" }}
        >
          No geolocated points in the current filter window.
        </div>
      )}
    </div>
  );
}

function CompactTimelinePane({
  buckets,
  items,
  timeWindow,
  selectedEntityId,
  onSelectBucket,
  onSelectItem,
}: {
  buckets: ReturnType<typeof buildHistogramBuckets>;
  items: TimelineItem[];
  timeWindow: { start: string | null; end: string | null };
  selectedEntityId: string | null;
  onSelectBucket: (start: string, end: string) => void;
  onSelectItem: (item: TimelineItem) => void;
}) {
  return (
    <div className="flex h-full min-h-0 flex-col p-2" data-testid="triad-timeline-canvas">
      <TimelineHistogram
        buckets={buckets}
        selectedStartMs={timeWindow.start ? Date.parse(timeWindow.start) : null}
        selectedEndMs={timeWindow.end ? Date.parse(timeWindow.end) : null}
        onSelectBucket={(bucket) => {
          const start = new Date(bucket.startMs).toISOString();
          const end = new Date(Math.max(bucket.endMs - 1, bucket.startMs)).toISOString();
          onSelectBucket(start, end);
        }}
      />
      <ul className="scroll-thin mt-2 min-h-0 flex-1 space-y-1 overflow-auto">
        {items.map((item) => {
          const related = isTimelineItemRelated(item, selectedEntityId);
          return (
            <li key={item.id}>
              <button
                type="button"
                className="flex w-full items-start gap-2 rounded-[2px] border px-2 py-1 text-left"
                style={{
                  borderColor: related && selectedEntityId ? "var(--accent)" : "var(--border)",
                  opacity: selectedEntityId && !related ? 0.45 : 1,
                  background: "var(--bg-2)",
                }}
                onClick={() => onSelectItem(item)}
                data-testid={`triad-timeline-item-${item.id}`}
              >
                <span className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                  {formatTimestamp(item.timestamp)}
                </span>
                <span className="min-w-0 flex-1 truncate text-[11px]">{item.title}</span>
                <ProvenanceBadge provenance={item.provenance} />
              </button>
            </li>
          );
        })}
        {items.length === 0 && (
          <li className="px-1 py-2 text-[11px]" style={{ color: "var(--text-faint)" }}>
            No timeline items in the current filter window.
          </li>
        )}
      </ul>
    </div>
  );
}

/** Attach entity hints so timeline selection can sync into the Triad. */
function attachEntityHints(
  items: TimelineItem[],
  entities: Entity[],
  findings: Finding[],
  sources: Source[],
): TimelineItem[] {
  const sourceToEntities = new Map<string, string[]>();
  for (const entity of entities) {
    for (const sourceId of entity.source_ids) {
      const bucket = sourceToEntities.get(sourceId) ?? [];
      bucket.push(entity.id);
      sourceToEntities.set(sourceId, bucket);
    }
  }
  const findingById = new Map(findings.map((finding) => [finding.id, finding]));
  const sourceById = new Map(sources.map((source) => [source.id, source]));
  return items.map((item) => {
    if (item.entityIds.length > 0) {
      return item;
    }
    if (item.findingId) {
      const finding = findingById.get(item.findingId);
      const linked = new Set<string>();
      for (const sourceId of finding?.source_ids ?? []) {
        for (const entityId of sourceToEntities.get(sourceId) ?? []) {
          linked.add(entityId);
        }
      }
      return { ...item, entityIds: [...linked] };
    }
    if (item.sourceId && sourceById.has(item.sourceId)) {
      return {
        ...item,
        entityIds: [...(sourceToEntities.get(item.sourceId) ?? [])],
      };
    }
    return item;
  });
}
