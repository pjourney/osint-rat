/** Pure synchronized Triad state & cross-filter engine (zero side effects). */

import { provenanceBadge } from "../../api/client";
import type {
  Entity,
  GeoArc,
  GeoFeature,
  ProvenanceBadgeCode,
  Relationship,
  TimelineItem,
} from "../../api/types";
import {
  filterGeoArcs,
  filterGeoFeatures,
  type GeoFilters,
} from "../geo/geoFilters";
import {
  filterTimelineItems,
  type TimelineFilters,
} from "../timeline/buildTimeline";

/** Alias matching the PR brief; same codes as ProvenanceBadgeCode. */
export type ProvenanceFilter = ProvenanceBadgeCode;

export type TriadLayout = "triad" | "graph-map" | "graph-timeline" | "map-timeline";

export type TimeWindow = {
  start: string | null;
  end: string | null;
};

export type AnalyticalLens = {
  id: string;
  name: string;
  layout: TriadLayout;
  provenances: ProvenanceFilter[];
  timeWindow: TimeWindow;
  selectedEntityId: string | null;
};

export type TriadState = {
  layout: TriadLayout;
  selectedEntityId: string | null;
  timeWindow: TimeWindow;
  provenances: Set<ProvenanceFilter>;
  lenses: AnalyticalLens[];
  activeLensId: string | null;
  /** Monotonic counter for deterministic lens ids (no Math.random). */
  lensSeq: number;
};

export type TriadCrossFilters = {
  timeWindow: TimeWindow;
  provenances: Set<ProvenanceFilter>;
  selectedEntityId: string | null;
};

export type FilteredGraph = {
  entities: Entity[];
  relationships: Relationship[];
};

export type FilteredMap = {
  points: GeoFeature[];
  arcs: GeoArc[];
};

export type TriadPaneCounts = {
  graphNodes: number;
  graphEdges: number;
  mapPoints: number;
  mapArcs: number;
  timelineItems: number;
};

export const TRIAD_LAYOUTS: TriadLayout[] = [
  "triad",
  "graph-map",
  "graph-timeline",
  "map-timeline",
];

export const PROVENANCE_FILTERS: ProvenanceFilter[] = ["COL", "EXT", "ANL", "AI"];

export function createInitialTriadState(): TriadState {
  return {
    layout: "triad",
    selectedEntityId: null,
    timeWindow: { start: null, end: null },
    provenances: new Set(),
    lenses: [],
    activeLensId: null,
    lensSeq: 0,
  };
}

export function setTriadLayout(state: TriadState, layout: TriadLayout): TriadState {
  return { ...state, layout, activeLensId: null };
}

export function selectTriadEntity(
  state: TriadState,
  entityId: string | null,
): TriadState {
  return { ...state, selectedEntityId: entityId, activeLensId: null };
}

export function clearTriadSelection(state: TriadState): TriadState {
  return { ...state, selectedEntityId: null, activeLensId: null };
}

export function setTriadTimeWindow(
  state: TriadState,
  timeWindow: TimeWindow,
): TriadState {
  return { ...state, timeWindow, activeLensId: null };
}

export function clearTriadTimeWindow(state: TriadState): TriadState {
  return {
    ...state,
    timeWindow: { start: null, end: null },
    activeLensId: null,
  };
}

export function toggleTriadProvenance(
  state: TriadState,
  code: ProvenanceFilter,
): TriadState {
  const next = new Set(state.provenances);
  if (next.has(code)) {
    next.delete(code);
  } else {
    next.add(code);
  }
  return { ...state, provenances: next, activeLensId: null };
}

export function saveAnalyticalLens(state: TriadState, name: string): TriadState {
  const trimmed = name.trim();
  if (!trimmed) {
    return state;
  }
  const seq = state.lensSeq + 1;
  const id = `lens-${seq}-${slugLensName(trimmed)}`;
  const lens: AnalyticalLens = {
    id,
    name: trimmed,
    layout: state.layout,
    provenances: [...state.provenances].sort(),
    timeWindow: { ...state.timeWindow },
    selectedEntityId: state.selectedEntityId,
  };
  return {
    ...state,
    lensSeq: seq,
    lenses: [...state.lenses, lens],
    activeLensId: id,
  };
}

export function switchAnalyticalLens(state: TriadState, lensId: string): TriadState {
  const lens = state.lenses.find((item) => item.id === lensId);
  if (!lens) {
    return state;
  }
  return {
    ...state,
    layout: lens.layout,
    provenances: new Set(lens.provenances),
    timeWindow: { ...lens.timeWindow },
    selectedEntityId: lens.selectedEntityId,
    activeLensId: lens.id,
  };
}

export function deleteAnalyticalLens(state: TriadState, lensId: string): TriadState {
  const lenses = state.lenses.filter((item) => item.id !== lensId);
  return {
    ...state,
    lenses,
    activeLensId: state.activeLensId === lensId ? null : state.activeLensId,
  };
}

export function triadCrossFilters(state: TriadState): TriadCrossFilters {
  return {
    timeWindow: state.timeWindow,
    provenances: state.provenances,
    selectedEntityId: state.selectedEntityId,
  };
}

/** Entity ids in the selected node's closed 1-hop neighborhood (self + neighbors). */
export function oneHopNeighborhood(
  selectedEntityId: string | null,
  relationships: Relationship[],
): Set<string> {
  const ids = new Set<string>();
  if (!selectedEntityId) {
    return ids;
  }
  ids.add(selectedEntityId);
  for (const relationship of relationships) {
    if (relationship.from_id === selectedEntityId) {
      ids.add(relationship.to_id);
    } else if (relationship.to_id === selectedEntityId) {
      ids.add(relationship.from_id);
    }
  }
  return ids;
}

export function isTimestampInWindow(
  timestamp: string | null | undefined,
  window: TimeWindow,
): boolean {
  if (!timestamp) {
    return window.start === null && window.end === null;
  }
  const ts = Date.parse(timestamp);
  if (!Number.isFinite(ts)) {
    return false;
  }
  if (window.start) {
    const startMs = Date.parse(window.start);
    if (Number.isFinite(startMs) && ts < startMs) {
      return false;
    }
  }
  if (window.end) {
    const endMs = Date.parse(window.end);
    if (Number.isFinite(endMs) && ts > endMs) {
      return false;
    }
  }
  return true;
}

export function matchesProvenanceFilter(
  provenance: string,
  provenances: Set<ProvenanceFilter>,
): boolean {
  if (provenances.size === 0) {
    return true;
  }
  return provenances.has(provenanceBadge(provenance));
}

function relationshipTimestamp(relationship: Relationship): string {
  return (relationship.valid_from ?? relationship.created_at ?? "").trim();
}

/**
 * Cross-filters graph nodes/edges by shared time window + provenances.
 * An edge is kept when both endpoints survive and the edge itself matches filters.
 */
export function filterGraphForTriad(
  entities: Entity[],
  relationships: Relationship[],
  filters: TriadCrossFilters,
): FilteredGraph {
  const filteredEntities = entities.filter(
    (entity) =>
      matchesProvenanceFilter(entity.provenance, filters.provenances) &&
      isTimestampInWindow(entity.created_at, filters.timeWindow),
  );
  const entityIds = new Set(filteredEntities.map((entity) => entity.id));
  const filteredRelationships = relationships.filter((relationship) => {
    if (!entityIds.has(relationship.from_id) || !entityIds.has(relationship.to_id)) {
      return false;
    }
    if (!matchesProvenanceFilter(relationship.provenance, filters.provenances)) {
      return false;
    }
    return isTimestampInWindow(relationshipTimestamp(relationship), filters.timeWindow);
  });
  return { entities: filteredEntities, relationships: filteredRelationships };
}

/** Cross-filters map points/arcs using the shared triad filters (via geo filter helpers). */
export function filterMapForTriad(
  points: GeoFeature[],
  arcs: GeoArc[],
  filters: TriadCrossFilters,
): FilteredMap {
  const geoFilters: GeoFilters = {
    recordKinds: new Set(),
    provenances: filters.provenances,
    start: filters.timeWindow.start,
    end: filters.timeWindow.end,
    showArcs: true,
    showGraticule: true,
  };
  const filteredPoints = filterGeoFeatures(points, geoFilters);
  const visibleIds = new Set(filteredPoints.map((point) => point.id));
  const filteredArcs = filterGeoArcs(arcs, visibleIds, true).filter((arc) =>
    matchesProvenanceFilter(arc.provenance, filters.provenances),
  );
  return { points: filteredPoints, arcs: filteredArcs };
}

/**
 * Cross-filters timeline items by shared provenances + time window.
 * When an entity is selected, items that name it in entityIds stay preferred
 * (others remain visible but callers can dim them via `isTimelineItemRelated`).
 */
export function filterTimelineForTriad(
  items: TimelineItem[],
  filters: TriadCrossFilters,
): TimelineItem[] {
  const timelineFilters: TimelineFilters = {
    recordTypes: new Set(),
    provenances: filters.provenances,
    start: filters.timeWindow.start,
    end: filters.timeWindow.end,
  };
  return filterTimelineItems(items, timelineFilters);
}

export function isTimelineItemRelated(
  item: TimelineItem,
  selectedEntityId: string | null,
): boolean {
  if (!selectedEntityId) {
    return true;
  }
  return item.entityIds.includes(selectedEntityId);
}

export function computeTriadCounts(input: {
  graph: FilteredGraph;
  map: FilteredMap;
  timeline: TimelineItem[];
}): TriadPaneCounts {
  return {
    graphNodes: input.graph.entities.length,
    graphEdges: input.graph.relationships.length,
    mapPoints: input.map.points.length,
    mapArcs: input.map.arcs.length,
    timelineItems: input.timeline.length,
  };
}

export function layoutShowsGraph(layout: TriadLayout): boolean {
  return layout === "triad" || layout === "graph-map" || layout === "graph-timeline";
}

export function layoutShowsMap(layout: TriadLayout): boolean {
  return layout === "triad" || layout === "graph-map" || layout === "map-timeline";
}

export function layoutShowsTimeline(layout: TriadLayout): boolean {
  return layout === "triad" || layout === "graph-timeline" || layout === "map-timeline";
}

function slugLensName(name: string): string {
  const slug = name
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
  return slug || "lens";
}
