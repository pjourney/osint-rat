import { useEffect, useMemo, useRef, useState, type PointerEvent } from "react";
import type { ApiClient } from "../../api/client";
import { provenanceBadge } from "../../api/client";
import type {
  GeoStudioCluster,
  GeoStudioPoint,
  GeoStudioRollup,
  GeoStudioView,
  Marking,
  ProvenanceBadgeCode,
} from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import {
  GEO_STUDIO_CEILING_OPTIONS,
  GEO_STUDIO_PROVENANCE_BADGES,
  GEO_STUDIO_RADIUS_OPTIONS,
  GEO_STUDIO_TABS,
  createInitialGeoStudioState,
  downloadGeoStudioExport,
  filterGeoStudioArcs,
  filterGeoStudioClusters,
  filterGeoStudioPoints,
  findGeoStudioCluster,
  findGeoStudioPoint,
  formatGeoStudioGeoJson,
  formatGeoStudioPointsCsv,
  geoStudioBounds,
  geoStudioExportFilename,
  patchGeoStudioState,
  rollupSummary,
  syncGeoStudioMarkingCeiling,
  tlpDistributionEntries,
  toggleGeoStudioSetValue,
  uniqueGeoStudioEntityTypes,
  type GeoStudioState,
} from "./geoState";
import {
  MAP_HEIGHT,
  MAP_WIDTH,
  greatCircleArcPath,
  polygonToSvgPath,
  projectEquirectangular,
  projectedPolylinePath,
} from "./geoProjection";
import { WORLD_LAND_POLYGONS, buildGraticuleLines } from "./worldMapPolygons";

const MARKER_COLORS: Record<ProvenanceBadgeCode, string> = {
  COL: "#5b91e0",
  EXT: "#4db6ac",
  ANL: "#d4923c",
  AI: "#8f79e3",
};

type Props = {
  client: ApiClient;
  caseId: string;
  caseMarking?: Marking;
  selectedEntityId?: string | null;
  onOpenInspector: (entityId: string) => void;
  onFocusInGraph: (entityId: string) => void;
};

type ViewTransform = {
  scale: number;
  offsetX: number;
  offsetY: number;
};

const DEFAULT_TRANSFORM: ViewTransform = { scale: 1, offsetX: 0, offsetY: 0 };

export function GeoMapStudio({
  client,
  caseId,
  caseMarking = "unmarked",
  selectedEntityId = null,
  onOpenInspector,
  onFocusInGraph,
}: Props) {
  const [ui, setUi] = useState<GeoStudioState>(() => createInitialGeoStudioState(caseMarking));
  const [view, setView] = useState<GeoStudioView | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [hoverLabel, setHoverLabel] = useState<string | null>(null);
  const [transform, setTransform] = useState<ViewTransform>(DEFAULT_TRANSFORM);
  const dragRef = useRef<{ x: number; y: number; offsetX: number; offsetY: number } | null>(null);

  const patch = (partial: Partial<GeoStudioState>) => {
    setUi((current) => patchGeoStudioState(current, partial));
  };

  useEffect(() => {
    setUi((current) => syncGeoStudioMarkingCeiling(current, caseMarking));
  }, [caseMarking]);

  useEffect(() => {
    if (!selectedEntityId) {
      return;
    }
    setUi((current) =>
      current.selectedId === selectedEntityId
        ? current
        : patchGeoStudioState(current, {
            selectedId: selectedEntityId,
            selectedClusterId: null,
          }),
    );
  }, [selectedEntityId]);

  useEffect(() => {
    let cancelled = false;
    void (async () => {
      try {
        const next = await client.getGeoStudio(caseId, {
          maxMarking: ui.maxMarking,
          asOf: ui.asOf.trim() || undefined,
          radiusKm: ui.radiusKm,
        });
        if (!cancelled) {
          setView(next);
          setLoadError(null);
        }
      } catch (error) {
        if (!cancelled) {
          setLoadError(error instanceof Error ? error.message : "Failed to load geo studio");
          setView(null);
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [caseId, client, ui.asOf, ui.maxMarking, ui.radiusKm]);

  const filteredPoints = useMemo(
    () => (view ? filterGeoStudioPoints(view.points, ui) : []),
    [view, ui],
  );
  const visibleIds = useMemo(
    () => new Set(filteredPoints.map((point) => point.id)),
    [filteredPoints],
  );
  const filteredArcs = useMemo(
    () => (view ? filterGeoStudioArcs(view.arcs, visibleIds, ui.showArcs) : []),
    [view, visibleIds, ui.showArcs],
  );
  const filteredClusters = useMemo(
    () => (view ? filterGeoStudioClusters(view.clusters, visibleIds, ui.showClusters) : []),
    [view, visibleIds, ui.showClusters],
  );
  const selected = findGeoStudioPoint(view, ui.selectedId);
  const selectedCluster = findGeoStudioCluster(view, ui.selectedClusterId);
  const entityTypes = uniqueGeoStudioEntityTypes(view?.points ?? []);
  const graticule = useMemo(() => buildGraticuleLines(30), []);

  const fitData = () => {
    const bounds = geoStudioBounds(filteredPoints);
    if (!bounds || filteredPoints.length === 0) {
      setTransform(DEFAULT_TRANSFORM);
      return;
    }
    const topLeft = projectEquirectangular(bounds.min_lon, bounds.max_lat);
    const bottomRight = projectEquirectangular(bounds.max_lon, bounds.min_lat);
    const width = Math.max(bottomRight.x - topLeft.x, 40);
    const height = Math.max(bottomRight.y - topLeft.y, 40);
    const scale = Math.min(MAP_WIDTH / width, MAP_HEIGHT / height) * 0.85;
    const clamped = Math.max(1, Math.min(scale, 8));
    const centerX = (topLeft.x + bottomRight.x) / 2;
    const centerY = (topLeft.y + bottomRight.y) / 2;
    setTransform({
      scale: clamped,
      offsetX: MAP_WIDTH / 2 - centerX * clamped,
      offsetY: MAP_HEIGHT / 2 - centerY * clamped,
    });
  };

  const zoomBy = (factor: number) => {
    setTransform((current) => {
      const nextScale = Math.max(0.5, Math.min(current.scale * factor, 12));
      const cx = MAP_WIDTH / 2;
      const cy = MAP_HEIGHT / 2;
      const worldX = (cx - current.offsetX) / current.scale;
      const worldY = (cy - current.offsetY) / current.scale;
      return {
        scale: nextScale,
        offsetX: cx - worldX * nextScale,
        offsetY: cy - worldY * nextScale,
      };
    });
  };

  const exportCsv = () => {
    downloadGeoStudioExport(
      formatGeoStudioPointsCsv(filteredPoints),
      geoStudioExportFilename(caseId, "csv"),
      "text/csv;charset=utf-8",
    );
  };

  const exportGeoJson = () => {
    if (!view) {
      return;
    }
    downloadGeoStudioExport(
      formatGeoStudioGeoJson(view),
      geoStudioExportFilename(caseId, "geojson"),
      "application/geo+json;charset=utf-8",
    );
  };

  return (
    <div
      className="scroll-thin flex h-full flex-col overflow-auto p-4 animate-fade-rise"
      data-testid="geo-map-studio"
    >
      <div className="mb-3 flex flex-wrap items-start justify-between gap-3">
        <div>
          <div className="text-[10px] uppercase tracking-[0.16em]" style={{ color: "var(--text-faint)" }}>
            Geospatial & Infrastructure
          </div>
          <h1 className="mt-1 text-[20px] font-semibold tracking-tight">Geo Map Studio</h1>
          <p className="mt-1 max-w-2xl text-[12px]" style={{ color: "var(--text-muted)" }}>
            Offline SVG world map with TLP-redacted pins, haversine co-location clusters, and
            country / ASN / CIDR rollups. Zero tile servers and zero network lookups.
          </p>
        </div>
        {view && (
          <div className="flex flex-wrap gap-3 text-[11px] mono" style={{ color: "var(--text-muted)" }}>
            <span data-testid="geo-studio-stat-mapped">{view.mapped_entities} mapped</span>
            <span data-testid="geo-studio-stat-clusters">{view.clusters.length} clusters</span>
            <span data-testid="geo-studio-stat-arcs">{view.arcs.length} arcs</span>
          </div>
        )}
      </div>

      <div className="mb-3 flex flex-wrap gap-1" data-testid="geo-studio-tabs">
        {GEO_STUDIO_TABS.map((tab) => {
          const active = ui.tab === tab.id;
          return (
            <button
              key={tab.id}
              type="button"
              className="rounded-[3px] border px-2 py-1 text-[11px]"
              style={{
                borderColor: active ? "var(--accent)" : "var(--border)",
                color: active ? "var(--accent)" : "var(--text-muted)",
                background: active ? "var(--accent-soft)" : "transparent",
              }}
              onClick={() => patch({ tab: tab.id })}
              data-testid={`geo-studio-tab-${tab.id}`}
            >
              {tab.label}
            </button>
          );
        })}
      </div>

      <StudioToolbar
        ui={ui}
        entityTypes={entityTypes}
        onPatch={patch}
        onExportCsv={exportCsv}
        onExportGeoJson={exportGeoJson}
      />

      {loadError && (
        <div className="mb-3 text-[12px]" style={{ color: "var(--danger)" }} data-testid="geo-studio-load-error">
          {loadError}
        </div>
      )}

      {!loadError && view && view.points.length === 0 && (
        <div
          className="mb-3 rounded-[3px] border p-4 text-[12px]"
          style={{ borderColor: "var(--border)", background: "var(--bg-1)", color: "var(--text-muted)" }}
          data-testid="geo-studio-empty-state"
        >
          No geolocated records in the current TLP / as-of slice. Add entity fields such as{" "}
          <span className="mono">lat</span>/<span className="mono">lon</span> or a{" "}
          <span className="mono">coordinates</span> string.
        </div>
      )}

      {ui.tab === "map" && (
        <>
          <WorldMap
            points={filteredPoints}
            arcs={filteredArcs}
            clusters={filteredClusters}
            selectedId={ui.selectedId}
            showGraticule={ui.showGraticule}
            graticule={graticule}
            transform={transform}
            hoverLabel={hoverLabel}
            onHover={setHoverLabel}
            onSelect={(id) => patch({ selectedId: id, selectedClusterId: null })}
            onSelectCluster={(id) => patch({ selectedClusterId: id })}
            onZoom={zoomBy}
            onReset={() => setTransform(DEFAULT_TRANSFORM)}
            onFit={fitData}
            onPanStart={(event) => {
              (event.currentTarget as Element).setPointerCapture(event.pointerId);
              dragRef.current = {
                x: event.clientX,
                y: event.clientY,
                offsetX: transform.offsetX,
                offsetY: transform.offsetY,
              };
            }}
            onPanMove={(event) => {
              const drag = dragRef.current;
              if (!drag) {
                return;
              }
              setTransform({
                scale: transform.scale,
                offsetX: drag.offsetX + (event.clientX - drag.x),
                offsetY: drag.offsetY + (event.clientY - drag.y),
              });
            }}
            onPanEnd={() => {
              dragRef.current = null;
            }}
          />
          <PointsTable
            points={filteredPoints}
            selectedId={ui.selectedId}
            onSelect={(id) => patch({ selectedId: id, selectedClusterId: null })}
            onOpenInspector={onOpenInspector}
            onFocusInGraph={onFocusInGraph}
          />
        </>
      )}

      {ui.tab === "clusters" && (
        <ClustersPanel
          clusters={filteredClusters}
          selectedClusterId={ui.selectedClusterId}
          onSelect={(cluster) =>
            patch({
              selectedClusterId: cluster.id,
              selectedId: cluster.member_ids[0] ?? null,
              tab: "map",
            })
          }
        />
      )}

      {ui.tab === "infrastructure" && view && (
        <InfrastructurePanel countries={view.countries} asns={view.asns} cidrs={view.cidrs} />
      )}

      {(selected || selectedCluster) && (
        <InspectorDrawer
          point={selected}
          cluster={selectedCluster}
          onOpenInspector={onOpenInspector}
          onFocusInGraph={onFocusInGraph}
        />
      )}
    </div>
  );
}

function StudioToolbar({
  ui,
  entityTypes,
  onPatch,
  onExportCsv,
  onExportGeoJson,
}: {
  ui: GeoStudioState;
  entityTypes: string[];
  onPatch: (partial: Partial<GeoStudioState>) => void;
  onExportCsv: () => void;
  onExportGeoJson: () => void;
}) {
  return (
    <div
      className="mb-3 flex flex-wrap items-center gap-2 rounded-[3px] border p-2"
      style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      data-testid="geo-studio-toolbar"
    >
      {GEO_STUDIO_RADIUS_OPTIONS.map((radius) => {
        const active = ui.radiusKm === radius;
        return (
          <button
            key={radius}
            type="button"
            className="rounded-[2px] border px-2 py-0.5 text-[11px] mono"
            style={{
              borderColor: active ? "var(--accent)" : "var(--border)",
              color: active ? "var(--accent)" : "var(--text-muted)",
            }}
            onClick={() => onPatch({ radiusKm: radius })}
            data-testid={`geo-studio-radius-${radius}`}
          >
            {radius} km
          </button>
        );
      })}
      <span className="mx-1 h-4 w-px" style={{ background: "var(--border)" }} />
      {GEO_STUDIO_PROVENANCE_BADGES.map((code) => {
        const active = ui.provenances.has(code);
        return (
          <button
            key={code}
            type="button"
            className="rounded-[2px] border px-2 py-0.5 text-[11px] mono"
            style={{
              borderColor: active ? MARKER_COLORS[code] : "var(--border)",
              color: active ? MARKER_COLORS[code] : "var(--text-muted)",
            }}
            onClick={() =>
              onPatch({ provenances: toggleGeoStudioSetValue(ui.provenances, code) })
            }
            data-testid={`geo-studio-filter-prov-${code}`}
          >
            {code}
          </button>
        );
      })}
      {entityTypes.map((kind) => {
        const active = ui.entityTypes.has(kind);
        return (
          <button
            key={kind}
            type="button"
            className="rounded-[2px] border px-2 py-0.5 text-[11px]"
            style={{
              borderColor: active ? "var(--accent)" : "var(--border)",
              color: active ? "var(--accent)" : "var(--text-muted)",
            }}
            onClick={() =>
              onPatch({ entityTypes: toggleGeoStudioSetValue(ui.entityTypes, kind) })
            }
            data-testid={`geo-studio-filter-type-${kind}`}
          >
            {kind}
          </button>
        );
      })}
      <input
        type="search"
        placeholder="Search label, country, ASN, IP"
        className="rounded-[2px] border bg-transparent px-2 py-0.5 text-[11px]"
        style={{ borderColor: "var(--border)", color: "var(--text)" }}
        value={ui.searchQuery}
        onChange={(event) => onPatch({ searchQuery: event.target.value })}
        data-testid="geo-studio-search"
      />
      <label className="flex items-center gap-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
        TLP
        <select
          className="rounded-[2px] border bg-transparent px-1 py-0.5 text-[11px]"
          style={{ borderColor: "var(--border)", color: "var(--text)" }}
          value={ui.maxMarking}
          onChange={(event) => onPatch({ maxMarking: event.target.value as Marking })}
          data-testid="geo-studio-max-marking"
        >
          {GEO_STUDIO_CEILING_OPTIONS.map((marking) => (
            <option key={marking} value={marking}>
              {marking}
            </option>
          ))}
        </select>
      </label>
      <label className="flex items-center gap-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
        as_of
        <input
          type="text"
          placeholder="RFC3339"
          className="w-44 rounded-[2px] border bg-transparent px-1 py-0.5 text-[11px] mono"
          style={{ borderColor: "var(--border)", color: "var(--text)" }}
          value={ui.asOf}
          onChange={(event) => onPatch({ asOf: event.target.value })}
          data-testid="geo-studio-as-of"
        />
      </label>
      <label className="flex items-center gap-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
        <input
          type="checkbox"
          checked={ui.showArcs}
          onChange={(event) => onPatch({ showArcs: event.target.checked })}
          data-testid="geo-studio-toggle-arcs"
        />
        Arcs
      </label>
      <label className="flex items-center gap-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
        <input
          type="checkbox"
          checked={ui.showClusters}
          onChange={(event) => onPatch({ showClusters: event.target.checked })}
          data-testid="geo-studio-toggle-clusters"
        />
        Clusters
      </label>
      <button
        type="button"
        className="ml-auto rounded-[2px] border px-2 py-0.5 text-[11px]"
        style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
        onClick={onExportCsv}
        data-testid="geo-studio-export-csv"
      >
        CSV
      </button>
      <button
        type="button"
        className="rounded-[2px] border px-2 py-0.5 text-[11px]"
        style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
        onClick={onExportGeoJson}
        data-testid="geo-studio-export-geojson"
      >
        GeoJSON
      </button>
    </div>
  );
}

function WorldMap({
  points,
  arcs,
  clusters,
  selectedId,
  showGraticule,
  graticule,
  transform,
  hoverLabel,
  onHover,
  onSelect,
  onSelectCluster,
  onZoom,
  onReset,
  onFit,
  onPanStart,
  onPanMove,
  onPanEnd,
}: {
  points: GeoStudioPoint[];
  arcs: GeoStudioView["arcs"];
  clusters: GeoStudioCluster[];
  selectedId: string | null;
  showGraticule: boolean;
  graticule: ReturnType<typeof buildGraticuleLines>;
  transform: ViewTransform;
  hoverLabel: string | null;
  onHover: (label: string | null) => void;
  onSelect: (id: string) => void;
  onSelectCluster: (id: string) => void;
  onZoom: (factor: number) => void;
  onReset: () => void;
  onFit: () => void;
  onPanStart: (event: PointerEvent<SVGSVGElement>) => void;
  onPanMove: (event: PointerEvent<SVGSVGElement>) => void;
  onPanEnd: () => void;
}) {
  return (
    <div
      className="relative mb-3 overflow-hidden rounded-[3px] border"
      style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
    >
      <div className="absolute right-2 top-2 z-10 flex gap-1">
        <ZoomButton label="+" onClick={() => onZoom(1.25)} testId="geo-studio-zoom-in" />
        <ZoomButton label="−" onClick={() => onZoom(0.8)} testId="geo-studio-zoom-out" />
        <ZoomButton label="Reset" onClick={onReset} testId="geo-studio-zoom-reset" />
        <ZoomButton label="Fit Data" onClick={onFit} testId="geo-studio-zoom-fit" />
      </div>
      {hoverLabel && (
        <div
          className="pointer-events-none absolute bottom-2 left-2 z-10 rounded-[2px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)", color: "var(--text)" }}
          data-testid="geo-studio-hover-tooltip"
        >
          {hoverLabel}
        </div>
      )}
      <svg
        viewBox={`0 0 ${MAP_WIDTH} ${MAP_HEIGHT}`}
        className="h-[420px] w-full touch-none"
        role="img"
        aria-label="Offline world map"
        data-testid="geo-studio-map-svg"
        onWheel={(event) => {
          event.preventDefault();
          onZoom(event.deltaY < 0 ? 1.12 : 0.9);
        }}
        onPointerDown={onPanStart}
        onPointerMove={onPanMove}
        onPointerUp={onPanEnd}
        onPointerLeave={onPanEnd}
      >
        <rect width={MAP_WIDTH} height={MAP_HEIGHT} fill="#0b0f14" />
        <g transform={`translate(${transform.offsetX} ${transform.offsetY}) scale(${transform.scale})`}>
          {WORLD_LAND_POLYGONS.map((ring, index) => (
            <path
              key={`land-${index}`}
              d={polygonToSvgPath(ring)}
              fill="#161d26"
              stroke="#242f3d"
              strokeWidth={0.6}
            />
          ))}
          {showGraticule &&
            graticule.map((line, index) => {
              const from = projectEquirectangular(line.from[0], line.from[1]);
              const to = projectEquirectangular(line.to[0], line.to[1]);
              const isPrime = line.kind === "meridian" && line.from[0] === 0;
              const isEquator = line.kind === "parallel" && line.from[1] === 0;
              return (
                <path
                  key={`grat-${index}`}
                  d={projectedPolylinePath([from, to])}
                  fill="none"
                  stroke={isPrime || isEquator ? "#314053" : "#1b2430"}
                  strokeWidth={isPrime || isEquator ? 0.9 : 0.4}
                />
              );
            })}
          {clusters.map((cluster) => {
            const projected = projectEquirectangular(cluster.lon, cluster.lat);
            return (
              <g
                key={cluster.id}
                transform={`translate(${projected.x} ${projected.y})`}
                style={{ cursor: "pointer" }}
                onClick={() => onSelectCluster(cluster.id)}
                data-testid={`geo-studio-cluster-${cluster.id}`}
              >
                <circle r={12} fill="rgba(91, 145, 224, 0.16)" stroke="#5b91e0" strokeWidth={0.8} />
                <text textAnchor="middle" y={3} fill="#d6dee8" fontSize={8} className="mono">
                  {cluster.member_count}
                </text>
              </g>
            );
          })}
          {arcs.map((arc) => (
            <path
              key={arc.relationship_id}
              d={greatCircleArcPath(
                { lon: arc.from_lon, lat: arc.from_lat },
                { lon: arc.to_lon, lat: arc.to_lat },
              )}
              fill="none"
              stroke="#314053"
              strokeWidth={1.1}
              data-testid={`geo-studio-arc-${arc.relationship_id}`}
            />
          ))}
          {points.map((point) => {
            const projected = projectEquirectangular(point.lon, point.lat);
            const badge = provenanceBadge(point.provenance);
            const isSelected = point.id === selectedId;
            return (
              <g
                key={point.id}
                transform={`translate(${projected.x} ${projected.y})`}
                style={{ cursor: "pointer" }}
                onClick={() => onSelect(point.id)}
                onMouseEnter={() =>
                  onHover(
                    `${point.label} · ${point.short_ref} · ${point.lat.toFixed(2)}, ${point.lon.toFixed(2)}`,
                  )
                }
                onMouseLeave={() => onHover(null)}
                data-testid={`geo-studio-marker-${point.id}`}
              >
                <circle
                  r={isSelected ? 5.5 : 4}
                  fill={MARKER_COLORS[badge]}
                  stroke={isSelected ? "#e2e8f0" : "#0b0f14"}
                  strokeWidth={isSelected ? 1.5 : 0.8}
                />
              </g>
            );
          })}
        </g>
      </svg>
    </div>
  );
}

function PointsTable({
  points,
  selectedId,
  onSelect,
  onOpenInspector,
  onFocusInGraph,
}: {
  points: GeoStudioPoint[];
  selectedId: string | null;
  onSelect: (id: string) => void;
  onOpenInspector: (entityId: string) => void;
  onFocusInGraph: (entityId: string) => void;
}) {
  return (
    <div
      className="overflow-auto rounded-[3px] border"
      style={{ borderColor: "var(--border)", background: "var(--bg-1)", maxHeight: 220 }}
      data-testid="geo-studio-points-table"
    >
      <table className="w-full border-collapse text-left text-[11px]">
        <thead style={{ color: "var(--text-faint)" }}>
          <tr>
            <th className="px-2 py-1.5 font-medium">Ref</th>
            <th className="px-2 py-1.5 font-medium">Label</th>
            <th className="px-2 py-1.5 font-medium">Type</th>
            <th className="px-2 py-1.5 font-medium">Prov</th>
            <th className="px-2 py-1.5 font-medium">TLP</th>
            <th className="px-2 py-1.5 font-medium">Lat / Lon</th>
            <th className="px-2 py-1.5 font-medium">Infra</th>
            <th className="px-2 py-1.5 font-medium">Actions</th>
          </tr>
        </thead>
        <tbody>
          {points.map((point) => (
            <tr
              key={point.id}
              className="border-t"
              style={{
                borderColor: "var(--border)",
                background: point.id === selectedId ? "var(--accent-soft)" : "transparent",
                cursor: "pointer",
              }}
              onClick={() => onSelect(point.id)}
              data-testid={`geo-studio-row-${point.id}`}
            >
              <td className="px-2 py-1 mono">{point.short_ref}</td>
              <td className="px-2 py-1">{point.label}</td>
              <td className="px-2 py-1">{point.entity_type}</td>
              <td className="px-2 py-1">
                <ProvenanceBadge provenance={point.provenance} />
              </td>
              <td className="px-2 py-1">
                <MarkingPill marking={point.marking} />
              </td>
              <td className="px-2 py-1 mono">
                {point.lat.toFixed(2)}, {point.lon.toFixed(2)}
              </td>
              <td className="px-2 py-1 mono">
                {[point.country, point.asn, point.cidr].filter(Boolean).join(" · ") || "—"}
              </td>
              <td className="px-2 py-1">
                {point.record_kind === "entity" && (
                  <span className="flex gap-1">
                    <button
                      type="button"
                      className="text-[10px]"
                      style={{ color: "var(--accent)" }}
                      onClick={(event) => {
                        event.stopPropagation();
                        onOpenInspector(point.id);
                      }}
                    >
                      Inspect Entity
                    </button>
                    <button
                      type="button"
                      className="text-[10px]"
                      style={{ color: "var(--text-muted)" }}
                      onClick={(event) => {
                        event.stopPropagation();
                        onFocusInGraph(point.id);
                      }}
                    >
                      Open in Graph
                    </button>
                  </span>
                )}
              </td>
            </tr>
          ))}
          {points.length === 0 && (
            <tr>
              <td colSpan={8} className="px-2 py-3" style={{ color: "var(--text-faint)" }}>
                No mapped points match the current filters.
              </td>
            </tr>
          )}
        </tbody>
      </table>
    </div>
  );
}

function ClustersPanel({
  clusters,
  selectedClusterId,
  onSelect,
}: {
  clusters: GeoStudioCluster[];
  selectedClusterId: string | null;
  onSelect: (cluster: GeoStudioCluster) => void;
}) {
  return (
    <div
      className="overflow-auto rounded-[3px] border"
      style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      data-testid="geo-studio-clusters-panel"
    >
      <table className="w-full border-collapse text-left text-[11px]">
        <thead style={{ color: "var(--text-faint)" }}>
          <tr>
            <th className="px-2 py-1.5 font-medium">Cluster</th>
            <th className="px-2 py-1.5 font-medium">Members</th>
            <th className="px-2 py-1.5 font-medium">Centroid</th>
            <th className="px-2 py-1.5 font-medium">Spread</th>
            <th className="px-2 py-1.5 font-medium">Shared</th>
          </tr>
        </thead>
        <tbody>
          {clusters.map((cluster) => (
            <tr
              key={cluster.id}
              className="border-t"
              style={{
                borderColor: "var(--border)",
                background: cluster.id === selectedClusterId ? "var(--accent-soft)" : "transparent",
                cursor: "pointer",
              }}
              onClick={() => onSelect(cluster)}
              data-testid={`geo-studio-cluster-row-${cluster.id}`}
            >
              <td className="px-2 py-1 mono">{cluster.id.slice(0, 24)}</td>
              <td className="px-2 py-1">{cluster.member_count}</td>
              <td className="px-2 py-1 mono">
                {cluster.lat.toFixed(3)}, {cluster.lon.toFixed(3)}
              </td>
              <td className="px-2 py-1 mono">{cluster.max_spread_km.toFixed(1)} km</td>
              <td className="px-2 py-1">
                {[...cluster.shared_countries, ...cluster.shared_asns].join(" · ") || "—"}
              </td>
            </tr>
          ))}
          {clusters.length === 0 && (
            <tr>
              <td colSpan={5} className="px-2 py-3" style={{ color: "var(--text-faint)" }}>
                No co-location clusters at the current radius.
              </td>
            </tr>
          )}
        </tbody>
      </table>
    </div>
  );
}

function InfrastructurePanel({
  countries,
  asns,
  cidrs,
}: {
  countries: GeoStudioRollup[];
  asns: GeoStudioRollup[];
  cidrs: GeoStudioRollup[];
}) {
  return (
    <div className="grid gap-3 md:grid-cols-3" data-testid="geo-studio-infra-panel">
      <RollupTable title="Country" rows={countries} testId="geo-studio-rollup-country" />
      <RollupTable title="ASN" rows={asns} testId="geo-studio-rollup-asn" />
      <RollupTable title="CIDR / prefix" rows={cidrs} testId="geo-studio-rollup-cidr" />
    </div>
  );
}

function RollupTable({
  title,
  rows,
  testId,
}: {
  title: string;
  rows: GeoStudioRollup[];
  testId: string;
}) {
  const summary = rollupSummary(rows);
  return (
    <div
      className="overflow-auto rounded-[3px] border"
      style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      data-testid={testId}
    >
      <div className="border-b px-2 py-1.5 text-[11px]" style={{ borderColor: "var(--border)" }}>
        {title} · {summary.groups} groups · {summary.mapped} mapped / {summary.unmapped} unmapped
      </div>
      <table className="w-full border-collapse text-left text-[11px]">
        <thead style={{ color: "var(--text-faint)" }}>
          <tr>
            <th className="px-2 py-1.5 font-medium">Key</th>
            <th className="px-2 py-1.5 font-medium">Entities</th>
            <th className="px-2 py-1.5 font-medium">Mapped</th>
            <th className="px-2 py-1.5 font-medium">TLP</th>
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => (
            <tr key={row.key} className="border-t" style={{ borderColor: "var(--border)" }}>
              <td className="px-2 py-1 mono">{row.key}</td>
              <td className="px-2 py-1">{row.entity_count}</td>
              <td className="px-2 py-1">
                {row.mapped_count}/{row.entity_count}
              </td>
              <td className="px-2 py-1">
                {tlpDistributionEntries(row.tlp_distribution)
                  .map((entry) => `${entry.marking}:${entry.count}`)
                  .join(" ")}
              </td>
            </tr>
          ))}
          {rows.length === 0 && (
            <tr>
              <td colSpan={4} className="px-2 py-3" style={{ color: "var(--text-faint)" }}>
                No {title.toLowerCase()} tags in this slice.
              </td>
            </tr>
          )}
        </tbody>
      </table>
    </div>
  );
}

function InspectorDrawer({
  point,
  cluster,
  onOpenInspector,
  onFocusInGraph,
}: {
  point: GeoStudioPoint | null;
  cluster: GeoStudioCluster | null;
  onOpenInspector: (entityId: string) => void;
  onFocusInGraph: (entityId: string) => void;
}) {
  return (
    <div
      className="mt-3 rounded-[3px] border p-3 text-[12px]"
      style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      data-testid="geo-studio-inspector"
    >
      {point && (
        <>
          <div className="flex flex-wrap items-center gap-2">
            <span className="font-semibold">{point.label}</span>
            <span className="mono text-[11px]" style={{ color: "var(--text-faint)" }}>
              {point.short_ref}
            </span>
            <ProvenanceBadge provenance={point.provenance} />
            <MarkingPill marking={point.marking} />
          </div>
          <div className="mt-1 mono text-[11px]" style={{ color: "var(--text-muted)" }}>
            {point.lat.toFixed(4)}, {point.lon.toFixed(4)} · {point.entity_type} · {point.confidence}
          </div>
          <div className="mt-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
            {[point.country, point.city, point.asn, point.cidr, point.ip].filter(Boolean).join(" · ") ||
              "No infrastructure tags"}
          </div>
          {point.record_kind === "entity" && (
            <div className="mt-2 flex flex-wrap gap-2">
              <button
                type="button"
                className="rounded-[3px] border px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--border)", color: "var(--accent)" }}
                onClick={() => onOpenInspector(point.id)}
                data-testid="geo-studio-inspect-entity"
              >
                Inspect Entity
              </button>
              <button
                type="button"
                className="rounded-[3px] border px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
                onClick={() => onFocusInGraph(point.id)}
                data-testid="geo-studio-open-graph"
              >
                Open in Graph
              </button>
            </div>
          )}
        </>
      )}
      {cluster && (
        <div className="mt-2 text-[11px]" style={{ color: "var(--text-muted)" }}>
          Cluster {cluster.member_count} members · spread {cluster.max_spread_km.toFixed(1)} km
        </div>
      )}
    </div>
  );
}

function ZoomButton({
  label,
  onClick,
  testId,
}: {
  label: string;
  onClick: () => void;
  testId: string;
}) {
  return (
    <button
      type="button"
      className="rounded-[2px] border px-2 py-0.5 text-[11px]"
      style={{
        borderColor: "var(--border)",
        background: "var(--bg-2)",
        color: "var(--text-muted)",
      }}
      onClick={onClick}
      data-testid={testId}
    >
      {label}
    </button>
  );
}
