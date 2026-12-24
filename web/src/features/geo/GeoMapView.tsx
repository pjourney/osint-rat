import { useEffect, useMemo, useRef, useState } from "react";
import type { ApiClient } from "../../api/client";
import { provenanceBadge } from "../../api/client";
import type {
  GeoArc,
  GeoFeature,
  GeoRecordKind,
  GeoView,
  ProvenanceBadgeCode,
} from "../../api/types";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import { formatTimestamp } from "../../lib/format";
import {
  createDefaultGeoFilters,
  filterGeoArcs,
  filterGeoFeatures,
  toggleFilterValue,
  type GeoFilters,
} from "./geoFilters";
import {
  MAP_HEIGHT,
  MAP_WIDTH,
  greatCircleArcPath,
  polygonToSvgPath,
  projectEquirectangular,
  projectedPolylinePath,
} from "./geoProjection";
import { WORLD_LAND_POLYGONS, buildGraticuleLines } from "./worldMapPolygons";

const RECORD_KINDS: GeoRecordKind[] = ["entity", "event"];
const PROVENANCES: ProvenanceBadgeCode[] = ["COL", "EXT", "ANL", "AI"];

/** Map marker colors per PR brief (distinct from table badges). */
const MARKER_COLORS: Record<ProvenanceBadgeCode, string> = {
  COL: "#5b91e0",
  EXT: "#4db6ac",
  ANL: "#d4923c",
  AI: "#8f79e3",
};

type Props = {
  client: ApiClient;
  caseId: string;
  onOpenInspector: (entityId: string) => void;
  onFocusInGraph: (entityId: string) => void;
};

type ViewTransform = {
  scale: number;
  offsetX: number;
  offsetY: number;
};

const DEFAULT_TRANSFORM: ViewTransform = { scale: 1, offsetX: 0, offsetY: 0 };

export function GeoMapView({ client, caseId, onOpenInspector, onFocusInGraph }: Props) {
  const [geo, setGeo] = useState<GeoView | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [filters, setFilters] = useState<GeoFilters>(createDefaultGeoFilters);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [hoverLabel, setHoverLabel] = useState<string | null>(null);
  const [transform, setTransform] = useState<ViewTransform>(DEFAULT_TRANSFORM);
  const dragRef = useRef<{ x: number; y: number; offsetX: number; offsetY: number } | null>(null);
  const svgRef = useRef<SVGSVGElement | null>(null);

  useEffect(() => {
    let cancelled = false;
    void (async () => {
      try {
        const view = await client.getGeo(caseId);
        if (!cancelled) {
          setGeo(view);
          setLoadError(null);
        }
      } catch (error) {
        if (!cancelled) {
          setLoadError(error instanceof Error ? error.message : "Failed to load geo view");
          setGeo(null);
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [caseId, client]);

  const filteredPoints = useMemo(
    () => (geo ? filterGeoFeatures(geo.points, filters) : []),
    [geo, filters],
  );
  const visibleIds = useMemo(
    () => new Set(filteredPoints.map((point) => point.id)),
    [filteredPoints],
  );
  const filteredArcs = useMemo(
    () => (geo ? filterGeoArcs(geo.arcs, visibleIds, filters.showArcs) : []),
    [geo, visibleIds, filters.showArcs],
  );
  const selected = filteredPoints.find((point) => point.id === selectedId) ?? null;
  const graticule = useMemo(() => buildGraticuleLines(30), []);

  const fitData = () => {
    if (!geo?.bounds || filteredPoints.length === 0) {
      setTransform(DEFAULT_TRANSFORM);
      return;
    }
    const { min_lat, max_lat, min_lon, max_lon } = geo.bounds;
    const topLeft = projectEquirectangular(min_lon, max_lat);
    const bottomRight = projectEquirectangular(max_lon, min_lat);
    const width = Math.max(bottomRight.x - topLeft.x, 40);
    const height = Math.max(bottomRight.y - topLeft.y, 40);
    const scale = Math.min(MAP_WIDTH / width, MAP_HEIGHT / height) * 0.85;
    const centerX = (topLeft.x + bottomRight.x) / 2;
    const centerY = (topLeft.y + bottomRight.y) / 2;
    setTransform({
      scale: Math.max(1, Math.min(scale, 8)),
      offsetX: MAP_WIDTH / 2 - centerX * Math.max(1, Math.min(scale, 8)),
      offsetY: MAP_HEIGHT / 2 - centerY * Math.max(1, Math.min(scale, 8)),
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

  return (
    <div className="scroll-thin flex h-full flex-col overflow-auto p-4 animate-fade-rise" data-testid="geo-map-view">
      <div className="mb-3 flex flex-wrap items-start justify-between gap-3">
        <div>
          <div className="text-[10px] uppercase tracking-[0.16em]" style={{ color: "var(--text-faint)" }}>
            Geospatial Intelligence
          </div>
          <h1 className="mt-1 text-[20px] font-semibold tracking-tight">Offline Gotham Map</h1>
          <p className="mt-1 max-w-2xl text-[12px]" style={{ color: "var(--text-muted)" }}>
            Equirectangular world map with provenance markers and Haversine relationship arcs. Zero
            tile servers — entirely offline SVG.
          </p>
        </div>
        {geo && (
          <div className="flex flex-wrap gap-3 text-[11px] mono" style={{ color: "var(--text-muted)" }}>
            <span data-testid="geo-stat-entities">{geo.geolocated_entities} entities</span>
            <span data-testid="geo-stat-events">{geo.geolocated_events} events</span>
            <span data-testid="geo-stat-arcs">{geo.geolocated_arcs} arcs</span>
          </div>
        )}
      </div>

      <FilterBar filters={filters} onChange={setFilters} />

      {loadError && (
        <div className="mb-3 text-[12px]" style={{ color: "var(--danger)" }} data-testid="geo-load-error">
          {loadError}
        </div>
      )}

      {!loadError && geo && geo.points.length === 0 && (
        <div
          className="mb-3 rounded-[3px] border p-4 text-[12px]"
          style={{ borderColor: "var(--border)", background: "var(--bg-1)", color: "var(--text-muted)" }}
          data-testid="geo-empty-state"
        >
          No geolocated records yet. Add entity or event fields such as{" "}
          <span className="mono">lat</span>/<span className="mono">lon</span>,{" "}
          <span className="mono">latitude</span>/<span className="mono">longitude</span>,{" "}
          <span className="mono">geo_lat</span>/<span className="mono">geo_lon</span>, or a{" "}
          <span className="mono">coordinates</span> string like{" "}
          <span className="mono">&quot;40.71, -74.00&quot;</span>.
        </div>
      )}

      <div
        className="relative mb-3 overflow-hidden rounded-[3px] border"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      >
        <div className="absolute right-2 top-2 z-10 flex gap-1">
          <ZoomButton label="+" onClick={() => zoomBy(1.25)} testId="geo-zoom-in" />
          <ZoomButton label="−" onClick={() => zoomBy(0.8)} testId="geo-zoom-out" />
          <ZoomButton
            label="Reset"
            onClick={() => setTransform(DEFAULT_TRANSFORM)}
            testId="geo-zoom-reset"
          />
          <ZoomButton label="Fit Data" onClick={fitData} testId="geo-zoom-fit" />
        </div>
        {hoverLabel && (
          <div
            className="pointer-events-none absolute bottom-2 left-2 z-10 rounded-[2px] border px-2 py-1 text-[11px]"
            style={{
              borderColor: "var(--border)",
              background: "var(--bg-2)",
              color: "var(--text)",
            }}
            data-testid="geo-hover-tooltip"
          >
            {hoverLabel}
          </div>
        )}
        <svg
          ref={svgRef}
          viewBox={`0 0 ${MAP_WIDTH} ${MAP_HEIGHT}`}
          className="h-[420px] w-full touch-none"
          role="img"
          aria-label="Offline world map"
          data-testid="geo-map-svg"
          onWheel={(event) => {
            event.preventDefault();
            zoomBy(event.deltaY < 0 ? 1.12 : 0.9);
          }}
          onPointerDown={(event) => {
            (event.currentTarget as Element).setPointerCapture(event.pointerId);
            dragRef.current = {
              x: event.clientX,
              y: event.clientY,
              offsetX: transform.offsetX,
              offsetY: transform.offsetY,
            };
          }}
          onPointerMove={(event) => {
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
          onPointerUp={() => {
            dragRef.current = null;
          }}
          onPointerLeave={() => {
            dragRef.current = null;
          }}
        >
          <rect width={MAP_WIDTH} height={MAP_HEIGHT} fill="#0b0f14" />
          <g
            transform={`translate(${transform.offsetX} ${transform.offsetY}) scale(${transform.scale})`}
          >
            {WORLD_LAND_POLYGONS.map((ring, index) => (
              <path
                key={`land-${index}`}
                d={polygonToSvgPath(ring)}
                fill="#161d26"
                stroke="#242f3d"
                strokeWidth={0.6}
              />
            ))}
            {filters.showGraticule &&
              graticule.map((line, index) => {
                const from = projectEquirectangular(line.from[0], line.from[1]);
                const to = projectEquirectangular(line.to[0], line.to[1]);
                const isPrime =
                  line.kind === "meridian" && line.from[0] === 0;
                const isEquator = line.kind === "parallel" && line.from[1] === 0;
                return (
                  <path
                    key={`grat-${index}`}
                    d={projectedPolylinePath([from, to])}
                    fill="none"
                    stroke={isPrime || isEquator ? "#314053" : "#1b2430"}
                    strokeWidth={isPrime || isEquator ? 0.9 : 0.4}
                    data-testid={isEquator ? "geo-equator" : isPrime ? "geo-prime-meridian" : undefined}
                  />
                );
              })}
            {filteredArcs.map((arc) => (
              <ArcPath key={arc.relationship_id} arc={arc} />
            ))}
            {filteredPoints.map((point) => {
              const projected = projectEquirectangular(point.lon, point.lat);
              const badge = provenanceBadge(point.provenance);
              const isSelected = point.id === selectedId;
              return (
                <g
                  key={point.id}
                  transform={`translate(${projected.x} ${projected.y})`}
                  style={{ cursor: "pointer" }}
                  onClick={() => setSelectedId(point.id)}
                  onMouseEnter={() =>
                    setHoverLabel(
                      `${point.label} · ${point.short_ref} · ${point.lat.toFixed(2)}, ${point.lon.toFixed(2)}`,
                    )
                  }
                  onMouseLeave={() => setHoverLabel(null)}
                  data-testid={`geo-marker-${point.id}`}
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

      <FeatureTable
        points={filteredPoints}
        selectedId={selectedId}
        onSelect={setSelectedId}
        onOpenInspector={onOpenInspector}
        onFocusInGraph={onFocusInGraph}
      />

      {selected && (
        <div
          className="mt-3 rounded-[3px] border p-3 text-[12px]"
          style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
          data-testid="geo-selection-panel"
        >
          <div className="flex flex-wrap items-center gap-2">
            <span className="font-semibold">{selected.label}</span>
            <span className="mono text-[11px]" style={{ color: "var(--text-faint)" }}>
              {selected.short_ref}
            </span>
            <ProvenanceBadge provenance={selected.provenance} />
          </div>
          <div className="mt-1 mono text-[11px]" style={{ color: "var(--text-muted)" }}>
            {selected.lat.toFixed(4)}, {selected.lon.toFixed(4)} · {selected.record_kind} ·{" "}
            {selected.entity_kind}
          </div>
          <div className="mt-2 flex flex-wrap gap-2">
            {selected.record_kind === "entity" && (
              <>
                <button
                  type="button"
                  className="rounded-[3px] border px-2 py-1 text-[11px]"
                  style={{ borderColor: "var(--border)", color: "var(--accent)" }}
                  onClick={() => onOpenInspector(selected.id)}
                  data-testid="geo-open-inspector"
                >
                  Open in Inspector
                </button>
                <button
                  type="button"
                  className="rounded-[3px] border px-2 py-1 text-[11px]"
                  style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
                  onClick={() => onFocusInGraph(selected.id)}
                  data-testid="geo-focus-graph"
                >
                  Focus in Graph
                </button>
              </>
            )}
          </div>
        </div>
      )}
    </div>
  );
}

function ArcPath({ arc }: { arc: GeoArc }) {
  const path = greatCircleArcPath(
    { lon: arc.from_lon, lat: arc.from_lat },
    { lon: arc.to_lon, lat: arc.to_lat },
  );
  const mid = projectEquirectangular(
    (arc.from_lon + arc.to_lon) / 2,
    (arc.from_lat + arc.to_lat) / 2,
  );
  return (
    <g data-testid={`geo-arc-${arc.relationship_id}`}>
      <path d={path} fill="none" stroke="#314053" strokeWidth={1.1} opacity={0.9} />
      <text
        x={mid.x}
        y={mid.y - 4}
        textAnchor="middle"
        className="mono"
        fill="#8b98a8"
        fontSize={8}
        data-testid={`geo-arc-distance-${arc.relationship_id}`}
      >
        {arc.distance_km.toFixed(0)} km
      </text>
    </g>
  );
}

function FilterBar({
  filters,
  onChange,
}: {
  filters: GeoFilters;
  onChange: (next: GeoFilters) => void;
}) {
  return (
    <div
      className="mb-3 flex flex-wrap items-center gap-2 rounded-[3px] border p-2"
      style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      data-testid="geo-filter-bar"
    >
      {RECORD_KINDS.map((kind) => {
        const active = filters.recordKinds.has(kind);
        return (
          <button
            key={kind}
            type="button"
            className="rounded-[2px] border px-2 py-0.5 text-[11px]"
            style={{
              borderColor: active ? "var(--accent)" : "var(--border)",
              color: active ? "var(--accent)" : "var(--text-muted)",
              background: active ? "var(--accent-soft)" : "transparent",
            }}
            onClick={() =>
              onChange({
                ...filters,
                recordKinds: toggleFilterValue(filters.recordKinds, kind),
              })
            }
            data-testid={`geo-filter-type-${kind}`}
          >
            {kind}
          </button>
        );
      })}
      <span className="mx-1 h-4 w-px" style={{ background: "var(--border)" }} />
      {PROVENANCES.map((code) => {
        const active = filters.provenances.has(code);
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
              onChange({
                ...filters,
                provenances: toggleFilterValue(filters.provenances, code),
              })
            }
            data-testid={`geo-filter-prov-${code}`}
          >
            {code}
          </button>
        );
      })}
      <span className="mx-1 h-4 w-px" style={{ background: "var(--border)" }} />
      <label className="flex items-center gap-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
        Start
        <input
          type="datetime-local"
          className="rounded-[2px] border bg-transparent px-1 py-0.5 text-[11px]"
          style={{ borderColor: "var(--border)", color: "var(--text)" }}
          value={filters.start ? toLocalInput(filters.start) : ""}
          onChange={(event) =>
            onChange({
              ...filters,
              start: event.target.value ? new Date(event.target.value).toISOString() : null,
            })
          }
          data-testid="geo-filter-start"
        />
      </label>
      <label className="flex items-center gap-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
        End
        <input
          type="datetime-local"
          className="rounded-[2px] border bg-transparent px-1 py-0.5 text-[11px]"
          style={{ borderColor: "var(--border)", color: "var(--text)" }}
          value={filters.end ? toLocalInput(filters.end) : ""}
          onChange={(event) =>
            onChange({
              ...filters,
              end: event.target.value ? new Date(event.target.value).toISOString() : null,
            })
          }
          data-testid="geo-filter-end"
        />
      </label>
      <label className="ml-auto flex items-center gap-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
        <input
          type="checkbox"
          checked={filters.showArcs}
          onChange={(event) => onChange({ ...filters, showArcs: event.target.checked })}
          data-testid="geo-toggle-arcs"
        />
        Arcs
      </label>
      <label className="flex items-center gap-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
        <input
          type="checkbox"
          checked={filters.showGraticule}
          onChange={(event) => onChange({ ...filters, showGraticule: event.target.checked })}
          data-testid="geo-toggle-graticule"
        />
        Graticule
      </label>
    </div>
  );
}

function FeatureTable({
  points,
  selectedId,
  onSelect,
  onOpenInspector,
  onFocusInGraph,
}: {
  points: GeoFeature[];
  selectedId: string | null;
  onSelect: (id: string) => void;
  onOpenInspector: (entityId: string) => void;
  onFocusInGraph: (entityId: string) => void;
}) {
  return (
    <div
      className="overflow-auto rounded-[3px] border"
      style={{ borderColor: "var(--border)", background: "var(--bg-1)", maxHeight: 220 }}
      data-testid="geo-feature-table"
    >
      <table className="w-full border-collapse text-left text-[11px]">
        <thead style={{ color: "var(--text-faint)" }}>
          <tr>
            <th className="px-2 py-1.5 font-medium">Ref</th>
            <th className="px-2 py-1.5 font-medium">Label</th>
            <th className="px-2 py-1.5 font-medium">Kind</th>
            <th className="px-2 py-1.5 font-medium">Prov</th>
            <th className="px-2 py-1.5 font-medium">Lat / Lon</th>
            <th className="px-2 py-1.5 font-medium">When</th>
            <th className="px-2 py-1.5 font-medium">Actions</th>
          </tr>
        </thead>
        <tbody>
          {points.map((point) => {
            const active = point.id === selectedId;
            return (
              <tr
                key={point.id}
                className="border-t"
                style={{
                  borderColor: "var(--border)",
                  background: active ? "var(--accent-soft)" : "transparent",
                  cursor: "pointer",
                }}
                onClick={() => onSelect(point.id)}
                data-testid={`geo-row-${point.id}`}
              >
                <td className="px-2 py-1 mono">{point.short_ref}</td>
                <td className="px-2 py-1">{point.label}</td>
                <td className="px-2 py-1">{point.record_kind}</td>
                <td className="px-2 py-1">
                  <ProvenanceBadge provenance={point.provenance} />
                </td>
                <td className="px-2 py-1 mono">
                  {point.lat.toFixed(2)}, {point.lon.toFixed(2)}
                </td>
                <td className="px-2 py-1 mono">{formatTimestamp(point.timestamp)}</td>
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
                        Inspector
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
                        Graph
                      </button>
                    </span>
                  )}
                </td>
              </tr>
            );
          })}
          {points.length === 0 && (
            <tr>
              <td colSpan={7} className="px-2 py-3" style={{ color: "var(--text-faint)" }}>
                No features match the current filters.
              </td>
            </tr>
          )}
        </tbody>
      </table>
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

function toLocalInput(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) {
    return "";
  }
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`;
}
