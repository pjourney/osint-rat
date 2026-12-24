import { provenanceBadge } from "../../api/client";
import type { GeoArc, GeoFeature, GeoRecordKind, ProvenanceBadgeCode } from "../../api/types";

export type GeoFilters = {
  recordKinds: Set<GeoRecordKind>;
  provenances: Set<ProvenanceBadgeCode>;
  start: string | null;
  end: string | null;
  showArcs: boolean;
  showGraticule: boolean;
};

export function createDefaultGeoFilters(): GeoFilters {
  return {
    recordKinds: new Set(),
    provenances: new Set(),
    start: null,
    end: null,
    showArcs: true,
    showGraticule: true,
  };
}

export function toggleFilterValue<T>(values: Set<T>, value: T): Set<T> {
  const next = new Set(values);
  if (next.has(value)) {
    next.delete(value);
  } else {
    next.add(value);
  }
  return next;
}

export function filterGeoFeatures(points: GeoFeature[], filters: GeoFilters): GeoFeature[] {
  return points.filter((point) => {
    if (filters.recordKinds.size > 0 && !filters.recordKinds.has(point.record_kind)) {
      return false;
    }
    if (filters.provenances.size > 0) {
      const badge = provenanceBadge(point.provenance);
      if (!filters.provenances.has(badge)) {
        return false;
      }
    }
    if (filters.start) {
      const startMs = Date.parse(filters.start);
      const pointMs = Date.parse(point.timestamp);
      if (Number.isFinite(startMs) && Number.isFinite(pointMs) && pointMs < startMs) {
        return false;
      }
    }
    if (filters.end) {
      const endMs = Date.parse(filters.end);
      const pointMs = Date.parse(point.timestamp);
      if (Number.isFinite(endMs) && Number.isFinite(pointMs) && pointMs > endMs) {
        return false;
      }
    }
    return true;
  });
}

export function filterGeoArcs(
  arcs: GeoArc[],
  visiblePointIds: Set<string>,
  showArcs: boolean,
): GeoArc[] {
  if (!showArcs) {
    return [];
  }
  return arcs.filter(
    (arc) => visiblePointIds.has(arc.from_id) && visiblePointIds.has(arc.to_id),
  );
}
