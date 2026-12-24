import { describe, expect, it } from "vitest";
import type {
  Entity,
  GeoArc,
  GeoFeature,
  Relationship,
  TimelineItem,
} from "../../api/types";
import {
  clearTriadSelection,
  clearTriadTimeWindow,
  computeTriadCounts,
  createInitialTriadState,
  deleteAnalyticalLens,
  filterGraphForTriad,
  filterMapForTriad,
  filterTimelineForTriad,
  isTimelineItemRelated,
  oneHopNeighborhood,
  saveAnalyticalLens,
  selectTriadEntity,
  setTriadLayout,
  setTriadTimeWindow,
  switchAnalyticalLens,
  toggleTriadProvenance,
} from "./triadState";

function entity(partial: Partial<Entity> & Pick<Entity, "id" | "provenance" | "created_at">): Entity {
  return {
    investigation_id: "case-1",
    seq: 1,
    kind: "domain",
    value: partial.id,
    label: partial.id,
    notes: "",
    fields: [],
    source_ids: [],
    updated_at: partial.created_at,
    ...partial,
  };
}

function relationship(
  partial: Partial<Relationship> &
    Pick<Relationship, "id" | "from_id" | "to_id" | "provenance" | "created_at">,
): Relationship {
  return {
    investigation_id: "case-1",
    seq: 1,
    kind: "resolves_to",
    confidence: "medium",
    notes: "",
    source_ids: [],
    ...partial,
  };
}

const ENTITIES: Entity[] = [
  entity({ id: "a", provenance: "collected", created_at: "2024-01-01T00:00:00Z" }),
  entity({ id: "b", provenance: "external", created_at: "2024-02-01T00:00:00Z" }),
  entity({ id: "c", provenance: "analyst", created_at: "2024-03-01T00:00:00Z" }),
  entity({ id: "d", provenance: "agent", created_at: "2024-02-15T00:00:00Z" }),
];

const RELATIONSHIPS: Relationship[] = [
  relationship({
    id: "r-ab",
    from_id: "a",
    to_id: "b",
    provenance: "collected",
    created_at: "2024-02-01T00:00:00Z",
  }),
  relationship({
    id: "r-bc",
    from_id: "b",
    to_id: "c",
    provenance: "external",
    created_at: "2024-03-01T00:00:00Z",
  }),
  relationship({
    id: "r-bd",
    from_id: "b",
    to_id: "d",
    provenance: "agent",
    created_at: "2024-02-15T00:00:00Z",
  }),
];

const POINTS: GeoFeature[] = [
  {
    id: "a",
    record_kind: "entity",
    entity_kind: "ip",
    label: "A",
    short_ref: "E-1",
    lat: 40,
    lon: -74,
    provenance: "collected",
    timestamp: "2024-01-01T00:00:00Z",
    source_count: 1,
  },
  {
    id: "b",
    record_kind: "entity",
    entity_kind: "ip",
    label: "B",
    short_ref: "E-2",
    lat: 51,
    lon: 0,
    provenance: "external",
    timestamp: "2024-02-01T00:00:00Z",
    source_count: 1,
  },
  {
    id: "c",
    record_kind: "entity",
    entity_kind: "ip",
    label: "C",
    short_ref: "E-3",
    lat: 48,
    lon: 2,
    provenance: "analyst",
    timestamp: "2024-03-01T00:00:00Z",
    source_count: 1,
  },
];

const ARCS: GeoArc[] = [
  {
    relationship_id: "r-ab",
    kind: "resolves_to",
    from_id: "a",
    to_id: "b",
    from_lat: 40,
    from_lon: -74,
    to_lat: 51,
    to_lon: 0,
    distance_km: 5570,
    provenance: "collected",
  },
  {
    relationship_id: "r-bc",
    kind: "resolves_to",
    from_id: "b",
    to_id: "c",
    from_lat: 51,
    from_lon: 0,
    to_lat: 48,
    to_lon: 2,
    distance_km: 340,
    provenance: "external",
  },
];

const TIMELINE: TimelineItem[] = [
  {
    id: "event:1",
    recordType: "event",
    timestamp: "2024-01-01T00:00:00Z",
    title: "Kickoff",
    summary: "",
    provenance: "collected",
    entityIds: ["a"],
  },
  {
    id: "finding:1",
    recordType: "finding",
    timestamp: "2024-02-01T00:00:00Z",
    title: "Lead",
    summary: "",
    provenance: "external",
    entityIds: ["b"],
  },
  {
    id: "source:1",
    recordType: "source",
    timestamp: "2024-03-01T00:00:00Z",
    title: "Fetch",
    summary: "",
    provenance: "analyst",
    entityIds: ["c"],
  },
];

describe("triadState cross-pane filtering", () => {
  it("filters graph, map, and timeline by shared timeWindow", () => {
    const filters = {
      timeWindow: {
        start: "2024-02-01T00:00:00Z",
        end: "2024-02-28T23:59:59Z",
      },
      provenances: new Set<never>(),
      selectedEntityId: null,
    };
    const graph = filterGraphForTriad(ENTITIES, RELATIONSHIPS, filters);
    expect(graph.entities.map((item) => item.id).sort()).toEqual(["b", "d"]);
    expect(graph.relationships.map((item) => item.id).sort()).toEqual(["r-bd"]);

    const map = filterMapForTriad(POINTS, ARCS, filters);
    expect(map.points.map((item) => item.id)).toEqual(["b"]);
    expect(map.arcs).toHaveLength(0);

    const timeline = filterTimelineForTriad(TIMELINE, filters);
    expect(timeline.map((item) => item.id)).toEqual(["finding:1"]);

    const counts = computeTriadCounts({ graph, map, timeline });
    expect(counts).toEqual({
      graphNodes: 2,
      graphEdges: 1,
      mapPoints: 1,
      mapArcs: 0,
      timelineItems: 1,
    });
  });

  it("filters all three panes by shared provenances", () => {
    const filters = {
      timeWindow: { start: null, end: null },
      provenances: new Set(["COL", "EXT"] as const),
      selectedEntityId: null,
    };
    const graph = filterGraphForTriad(ENTITIES, RELATIONSHIPS, filters);
    expect(graph.entities.map((item) => item.id).sort()).toEqual(["a", "b"]);
    expect(graph.relationships.map((item) => item.id)).toEqual(["r-ab"]);

    const map = filterMapForTriad(POINTS, ARCS, filters);
    expect(map.points.map((item) => item.id).sort()).toEqual(["a", "b"]);
    expect(map.arcs.map((item) => item.relationship_id)).toEqual(["r-ab"]);

    const timeline = filterTimelineForTriad(TIMELINE, filters);
    expect(timeline.map((item) => item.id).sort()).toEqual(["event:1", "finding:1"]);
  });
});

describe("oneHopNeighborhood", () => {
  it("includes the selected entity and its 1-hop neighbors", () => {
    const actual = oneHopNeighborhood("b", RELATIONSHIPS);
    expect([...actual].sort()).toEqual(["a", "b", "c", "d"]);
  });

  it("returns empty set when nothing is selected", () => {
    expect(oneHopNeighborhood(null, RELATIONSHIPS).size).toBe(0);
  });
});

describe("timeline selection relatedness", () => {
  it("marks timeline items that name the selected entity", () => {
    expect(isTimelineItemRelated(TIMELINE[0]!, "a")).toBe(true);
    expect(isTimelineItemRelated(TIMELINE[0]!, "b")).toBe(false);
    expect(isTimelineItemRelated(TIMELINE[0]!, null)).toBe(true);
  });
});

describe("analytical lenses", () => {
  it("saves, switches, and deletes named lenses without persistence APIs", () => {
    let state = createInitialTriadState();
    state = setTriadLayout(state, "graph-map");
    state = toggleTriadProvenance(state, "COL");
    state = setTriadTimeWindow(state, {
      start: "2024-02-01T00:00:00Z",
      end: "2024-02-28T23:59:59Z",
    });
    state = selectTriadEntity(state, "b");
    state = saveAnalyticalLens(state, "February COL");

    expect(state.lenses).toHaveLength(1);
    expect(state.activeLensId).toBe(state.lenses[0]!.id);
    expect(state.lenses[0]).toMatchObject({
      name: "February COL",
      layout: "graph-map",
      provenances: ["COL"],
      selectedEntityId: "b",
    });

    state = setTriadLayout(state, "triad");
    state = clearTriadSelection(state);
    state = clearTriadTimeWindow(state);
    state = toggleTriadProvenance(state, "COL");
    expect(state.layout).toBe("triad");
    expect(state.selectedEntityId).toBeNull();
    expect(state.provenances.size).toBe(0);

    const lensId = state.lenses[0]!.id;
    state = switchAnalyticalLens(state, lensId);
    expect(state.layout).toBe("graph-map");
    expect(state.selectedEntityId).toBe("b");
    expect([...state.provenances]).toEqual(["COL"]);
    expect(state.timeWindow.start).toBe("2024-02-01T00:00:00Z");
    expect(state.activeLensId).toBe(lensId);

    state = deleteAnalyticalLens(state, lensId);
    expect(state.lenses).toHaveLength(0);
    expect(state.activeLensId).toBeNull();
  });

  it("ignores empty lens names", () => {
    const state = saveAnalyticalLens(createInitialTriadState(), "   ");
    expect(state.lenses).toHaveLength(0);
  });
});
