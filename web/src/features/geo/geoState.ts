/** Pure helpers for the Geospatial & Infrastructure Map Studio. */

import { provenanceBadge, triggerBlobDownload } from "../../api/client";
import type {
  GeoStudioArc,
  GeoStudioCluster,
  GeoStudioPoint,
  GeoStudioRollup,
  GeoStudioView,
  Marking,
  ProvenanceBadgeCode,
} from "../../api/types";

export type GeoStudioTab = "map" | "clusters" | "infrastructure";

export type GeoStudioRadiusKm = 10 | 50 | 250 | 1000;

export type GeoStudioState = {
  tab: GeoStudioTab;
  radiusKm: GeoStudioRadiusKm;
  maxMarking: Marking;
  asOf: string;
  searchQuery: string;
  entityTypes: Set<string>;
  provenances: Set<ProvenanceBadgeCode>;
  showArcs: boolean;
  showClusters: boolean;
  showGraticule: boolean;
  selectedId: string | null;
  selectedClusterId: string | null;
};

export const GEO_STUDIO_TABS: ReadonlyArray<{ id: GeoStudioTab; label: string }> = [
  { id: "map", label: "Map & Points" },
  { id: "clusters", label: "Co-Location Clusters" },
  { id: "infrastructure", label: "Infrastructure (Country / ASN / CIDR)" },
];

export const GEO_STUDIO_RADIUS_OPTIONS: readonly GeoStudioRadiusKm[] = [10, 50, 250, 1000];

export const GEO_STUDIO_PROVENANCE_BADGES: readonly ProvenanceBadgeCode[] = [
  "COL",
  "EXT",
  "ANL",
  "AI",
];

export const GEO_STUDIO_CEILING_OPTIONS: Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];

export function createInitialGeoStudioState(caseMarking: Marking = "tlp:clear"): GeoStudioState {
  const ceiling = caseMarking === "unmarked" ? "tlp:clear" : caseMarking;
  return {
    tab: "map",
    radiusKm: 50,
    maxMarking: ceiling,
    asOf: "",
    searchQuery: "",
    entityTypes: new Set(),
    provenances: new Set(),
    showArcs: true,
    showClusters: true,
    showGraticule: true,
    selectedId: null,
    selectedClusterId: null,
  };
}

export function syncGeoStudioMarkingCeiling(
  state: GeoStudioState,
  caseMarking: Marking,
): GeoStudioState {
  const ceiling = caseMarking === "unmarked" ? "tlp:clear" : caseMarking;
  if (state.maxMarking === ceiling) {
    return state;
  }
  return { ...state, maxMarking: ceiling, selectedId: null, selectedClusterId: null };
}

export function patchGeoStudioState(
  state: GeoStudioState,
  partial: Partial<GeoStudioState>,
): GeoStudioState {
  return { ...state, ...partial };
}

export function toggleGeoStudioSetValue<T>(values: Set<T>, value: T): Set<T> {
  const next = new Set(values);
  if (next.has(value)) {
    next.delete(value);
  } else {
    next.add(value);
  }
  return next;
}

export function uniqueGeoStudioEntityTypes(points: readonly GeoStudioPoint[]): string[] {
  const types = new Set<string>();
  for (const point of points) {
    types.add(point.entity_type);
  }
  return [...types].sort((left, right) => left.localeCompare(right));
}

export function filterGeoStudioPoints(
  points: readonly GeoStudioPoint[],
  state: Pick<GeoStudioState, "searchQuery" | "entityTypes" | "provenances">,
): GeoStudioPoint[] {
  const query = state.searchQuery.trim().toLowerCase();
  return points.filter((point) => {
    if (state.entityTypes.size > 0 && !state.entityTypes.has(point.entity_type)) {
      return false;
    }
    if (state.provenances.size > 0) {
      const badge = provenanceBadge(point.provenance);
      if (!state.provenances.has(badge)) {
        return false;
      }
    }
    if (!query) {
      return true;
    }
    const haystack = [
      point.label,
      point.short_ref,
      point.entity_type,
      point.country ?? "",
      point.city ?? "",
      point.asn ?? "",
      point.cidr ?? "",
      point.ip ?? "",
    ]
      .join(" ")
      .toLowerCase();
    return haystack.includes(query);
  });
}

export function filterGeoStudioArcs(
  arcs: readonly GeoStudioArc[],
  visibleIds: Set<string>,
  showArcs: boolean,
): GeoStudioArc[] {
  if (!showArcs) {
    return [];
  }
  return arcs.filter((arc) => visibleIds.has(arc.from_id) && visibleIds.has(arc.to_id));
}

export function filterGeoStudioClusters(
  clusters: readonly GeoStudioCluster[],
  visibleIds: Set<string>,
  showClusters: boolean,
): GeoStudioCluster[] {
  if (!showClusters) {
    return [];
  }
  return clusters.filter((cluster) =>
    cluster.member_ids.some((memberId) => visibleIds.has(memberId)),
  );
}

export function findGeoStudioPoint(
  view: GeoStudioView | null,
  selectedId: string | null,
): GeoStudioPoint | null {
  if (!view || !selectedId) {
    return null;
  }
  return view.points.find((point) => point.id === selectedId) ?? null;
}

export function findGeoStudioCluster(
  view: GeoStudioView | null,
  selectedClusterId: string | null,
): GeoStudioCluster | null {
  if (!view || !selectedClusterId) {
    return null;
  }
  return view.clusters.find((cluster) => cluster.id === selectedClusterId) ?? null;
}

export function geoStudioBounds(points: readonly GeoStudioPoint[]): {
  min_lat: number;
  max_lat: number;
  min_lon: number;
  max_lon: number;
} | null {
  const first = points[0];
  if (!first) {
    return null;
  }
  let minLat = first.lat;
  let maxLat = first.lat;
  let minLon = first.lon;
  let maxLon = first.lon;
  for (const point of points.slice(1)) {
    minLat = Math.min(minLat, point.lat);
    maxLat = Math.max(maxLat, point.lat);
    minLon = Math.min(minLon, point.lon);
    maxLon = Math.max(maxLon, point.lon);
  }
  return { min_lat: minLat, max_lat: maxLat, min_lon: minLon, max_lon: maxLon };
}

/** RFC 4180 CSV field escaping (quotes, commas, CR/LF). */
export function escapeGeoStudioCsvField(value: string | number): string {
  const text = String(value);
  if (/[",\r\n]/.test(text)) {
    return `"${text.replace(/"/g, '""')}"`;
  }
  return text;
}

export function formatGeoStudioPointsCsv(points: readonly GeoStudioPoint[]): string {
  const headers = [
    "id",
    "record_kind",
    "entity_type",
    "label",
    "short_ref",
    "lat",
    "lon",
    "provenance",
    "marking",
    "confidence",
    "country",
    "city",
    "asn",
    "cidr",
    "ip",
  ];
  const lines = [headers.join(",")];
  for (const point of points) {
    lines.push(
      [
        point.id,
        point.record_kind,
        point.entity_type,
        point.label,
        point.short_ref,
        point.lat,
        point.lon,
        point.provenance,
        point.marking,
        point.confidence,
        point.country ?? "",
        point.city ?? "",
        point.asn ?? "",
        point.cidr ?? "",
        point.ip ?? "",
      ]
        .map(escapeGeoStudioCsvField)
        .join(","),
    );
  }
  return `${lines.join("\r\n")}\r\n`;
}

export function formatGeoStudioGeoJson(view: GeoStudioView): string {
  return `${JSON.stringify(view.geojson, null, 2)}\n`;
}

export function geoStudioExportFilename(caseId: string, format: "csv" | "geojson"): string {
  const safe =
    caseId
      .trim()
      .replace(/[^a-zA-Z0-9._-]+/g, "-")
      .replace(/^-+|-+$/g, "")
      .slice(0, 48) || "case";
  return `geo-map-studio-${safe}.${format === "csv" ? "csv" : "geojson"}`;
}

export function downloadGeoStudioExport(
  content: string,
  filename: string,
  contentType: string,
): void {
  triggerBlobDownload({
    blob: new Blob([content], { type: contentType }),
    filename,
    contentType,
  });
}

export function rollupSummary(rows: readonly GeoStudioRollup[]): {
  groups: number;
  entities: number;
  mapped: number;
  unmapped: number;
} {
  return {
    groups: rows.length,
    entities: rows.reduce((sum, row) => sum + row.entity_count, 0),
    mapped: rows.reduce((sum, row) => sum + row.mapped_count, 0),
    unmapped: rows.reduce((sum, row) => sum + row.unmapped_count, 0),
  };
}

export function tlpDistributionEntries(
  distribution: Record<string, number> | undefined,
): Array<{ marking: string; count: number }> {
  if (!distribution) {
    return [];
  }
  return Object.entries(distribution)
    .map(([marking, count]) => ({ marking, count }))
    .sort((left, right) => left.marking.localeCompare(right.marking));
}
