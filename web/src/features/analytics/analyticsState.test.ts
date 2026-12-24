import { describe, expect, it } from "vitest";
import type {
  BridgesReport,
  CentralityReport,
  CommunityReport,
  CyclesReport,
  EntityCentralityView,
  MotifsReport,
  ShortestPathsReport,
} from "../../api/types";
import {
  bridgeEntityIds,
  collectMotifEntries,
  communityEntityIds,
  computeAnalyticsTelemetry,
  createInitialAnalyticsUiState,
  cycleEntityIds,
  formatMetricValue,
  metricValueForEntity,
  pathEntityIdsFromReport,
  rankKeyPlayers,
  selectAnalyticsCommunity,
  setAnalyticsMaxMarking,
  setAnalyticsMetric,
  setAnalyticsPanel,
  setAnalyticsPathDirected,
  setAnalyticsPathFrom,
  setAnalyticsPathTo,
  sharedPivotEntityIds,
  starEntityIds,
  summarizeCommunities,
  triangleEntityIds,
} from "./analyticsState";

function entity(
  overrides: Partial<EntityCentralityView> & { entity_id: string },
): EntityCentralityView {
  return {
    reference: "E-1",
    kind: "person",
    value: "Alice",
    label: "Alice",
    degree: 1,
    pagerank: 0.1,
    betweenness: 0.05,
    core_number: 1,
    ...overrides,
  };
}

function sampleCentrality(): CentralityReport {
  return {
    entities: [
      entity({
        entity_id: "e-b",
        reference: "E-2",
        value: "Bob",
        label: "Bob",
        pagerank: 0.4,
        betweenness: 0.1,
        degree: 3,
        core_number: 2,
      }),
      entity({
        entity_id: "e-a",
        reference: "E-1",
        value: "Alice",
        label: "Alice",
        pagerank: 0.4,
        betweenness: 0.2,
        degree: 5,
        core_number: 2,
      }),
      entity({
        entity_id: "e-c",
        reference: "E-3",
        value: "Carol",
        label: "Carol",
        pagerank: 0.2,
        betweenness: 0.05,
        degree: 2,
        core_number: 1,
      }),
    ],
    entity_count: 3,
    edge_count: 4,
    max_core: 2,
    iterations: 10,
    converged: true,
  };
}

function sampleBridges(): BridgesReport {
  return {
    bridges: [
      {
        relationship_id: "r1",
        from_id: "e-a",
        to_id: "e-b",
        relationship_kind: "associated_with",
        split_sizes: [2, 1],
      },
    ],
    articulation_points: [
      {
        entity_id: "e-a",
        kind: "person",
        value: "Alice",
        degree: 5,
        components_created: 2,
      },
    ],
  };
}

function sampleCommunities(): CommunityReport {
  return {
    communities: [
      {
        id: 1,
        members: [
          {
            entity_id: "e-b",
            reference: "E-2",
            kind: "person",
            value: "Bob",
            label: "Bob",
          },
          {
            entity_id: "e-a",
            reference: "E-1",
            kind: "domain",
            value: "example.com",
            label: "",
          },
        ],
        internal_edges: 1,
        external_edges: 0,
        conductance: 0,
      },
      {
        id: 0,
        members: [
          {
            entity_id: "e-c",
            reference: "E-3",
            kind: "person",
            value: "Carol",
            label: "Carol",
          },
        ],
        internal_edges: 0,
        external_edges: 0,
        conductance: 0,
      },
    ],
    modularity: 0.3,
    entity_count: 3,
    edge_count: 4,
    converged: true,
  };
}

function sampleMotifs(): MotifsReport {
  return {
    triangles: [
      {
        entity_ids: ["e-a", "e-b", "e-c"],
        entities: [],
        relationship_ids: ["r1", "r2", "r3"],
        relationship_kinds: ["associated_with", "mentions", "resolves_to"],
      },
    ],
    stars: [
      {
        hub: {
          entity_id: "e-a",
          reference: "E-1",
          kind: "person",
          value: "Alice",
          label: "Alice",
        },
        degree: 4,
        spoke_ids: ["e-b", "e-c", "e-d"],
        spokes: [],
        spoke_kind_counts: { person: 2, domain: 1 },
      },
    ],
    shared_pivots: [
      {
        left: {
          entity_id: "e-a",
          reference: "E-1",
          kind: "person",
          value: "Alice",
          label: "Alice",
        },
        right: {
          entity_id: "e-b",
          reference: "E-2",
          kind: "person",
          value: "Bob",
          label: "Bob",
        },
        shared_pivot_count: 2,
        shared_pivot_ids: ["e-c", "e-d"],
        shared_pivots: [],
        shared_pivot_kinds: ["ip", "domain"],
      },
    ],
    truncated: false,
    max_motifs: 50,
    min_star_degree: 3,
    min_shared_pivots: 2,
  };
}

function sampleCycles(): CyclesReport {
  return {
    cycles: [
      {
        entity_ids: ["e-a", "e-b", "e-c"],
        entities: [],
        relationship_ids: ["r1", "r2", "r3"],
        length: 3,
        directed: true,
      },
    ],
    truncated: false,
    directed: true,
    max_cycle_len: 5,
    max_cycles: 50,
  };
}

describe("createInitialAnalyticsUiState", () => {
  it("defaults unmarked ceiling to tlp:clear", () => {
    const state = createInitialAnalyticsUiState("unmarked");
    expect(state.maxMarking).toBe("tlp:clear");
    expect(state.panel).toBe("players");
    expect(state.metric).toBe("pagerank");
  });
});

describe("analytics ui setters", () => {
  it("updates panel, metric, path ends, directed, and ceiling", () => {
    let state = createInitialAnalyticsUiState("tlp:green");
    state = setAnalyticsPanel(state, "paths");
    state = setAnalyticsMetric(state, "betweenness");
    state = setAnalyticsPathFrom(state, "e-a");
    state = setAnalyticsPathTo(state, "e-b");
    state = setAnalyticsPathDirected(state, true);
    state = setAnalyticsMaxMarking(state, "tlp:amber");
    expect(state.panel).toBe("paths");
    expect(state.metric).toBe("betweenness");
    expect(state.pathFromId).toBe("e-a");
    expect(state.pathToId).toBe("e-b");
    expect(state.pathDirected).toBe(true);
    expect(state.maxMarking).toBe("tlp:amber");
  });

  it("toggles community selection", () => {
    let state = createInitialAnalyticsUiState();
    state = selectAnalyticsCommunity(state, 2);
    expect(state.selectedCommunityId).toBe(2);
    state = selectAnalyticsCommunity(state, 2);
    expect(state.selectedCommunityId).toBeNull();
  });
});

describe("rankKeyPlayers", () => {
  it("returns empty for null report", () => {
    expect(rankKeyPlayers(null, "pagerank")).toEqual([]);
  });

  it("ranks by pagerank with entity_id tie-break and 0..100 bars", () => {
    const ranked = rankKeyPlayers(sampleCentrality(), "pagerank", sampleBridges());
    expect(ranked.map((row) => row.entity.entity_id)).toEqual(["e-a", "e-b", "e-c"]);
    expect(ranked[0]?.barPercent).toBe(100);
    expect(ranked[0]?.isArticulation).toBe(true);
    expect(ranked[0]?.bridgeCount).toBe(1);
    expect(ranked[1]?.barPercent).toBe(100);
    expect(ranked[2]?.barPercent).toBe(50);
  });

  it("ranks by betweenness and degree deterministically", () => {
    const byBetweenness = rankKeyPlayers(sampleCentrality(), "betweenness");
    expect(byBetweenness.map((row) => row.entity.entity_id)).toEqual([
      "e-a",
      "e-b",
      "e-c",
    ]);
    const byDegree = rankKeyPlayers(sampleCentrality(), "degree");
    expect(byDegree.map((row) => row.entity.entity_id)).toEqual(["e-a", "e-b", "e-c"]);
    expect(byDegree[0]?.metricValue).toBe(5);
  });

  it("formats metric values for integer and fractional metrics", () => {
    expect(formatMetricValue(5, "degree")).toBe("5");
    expect(formatMetricValue(0.12345, "pagerank")).toBe("0.1235");
    expect(formatMetricValue(1.25, "betweenness")).toBe("1.250");
    expect(metricValueForEntity(entity({ entity_id: "x", core_number: 3 }), "core_number")).toBe(
      3,
    );
  });
});

describe("summarizeCommunities", () => {
  it("returns empty for null", () => {
    expect(summarizeCommunities(null)).toEqual([]);
  });

  it("ranks by member count and builds kind breakdown + hub", () => {
    const summaries = summarizeCommunities(sampleCommunities());
    expect(summaries.map((row) => row.community.id)).toEqual([1, 0]);
    expect(summaries[0]?.memberCount).toBe(2);
    expect(summaries[0]?.kindBreakdown).toEqual([
      { kind: "domain", count: 1 },
      { kind: "person", count: 1 },
    ]);
    expect(summaries[0]?.topHub?.entityId).toBe("e-a");
    expect(communityEntityIds(summaries[0]!)).toEqual(["e-b", "e-a"]);
  });
});

describe("path and bridge entity extraction", () => {
  it("extracts path entity ids from the first path", () => {
    const report: ShortestPathsReport = {
      from_id: "e-a",
      to_id: "e-c",
      direction: "undirected",
      max_hops: 8,
      paths: [
        {
          hops: 2,
          entity_ids: ["e-a", "e-b", "e-c", "e-a"],
          steps: [],
        },
      ],
    };
    expect(pathEntityIdsFromReport(report)).toEqual(["e-a", "e-b", "e-c"]);
    expect(pathEntityIdsFromReport(null)).toEqual([]);
  });

  it("extracts bridge endpoints", () => {
    expect(
      bridgeEntityIds({
        relationship_id: "r1",
        from_id: "e-a",
        to_id: "e-b",
        relationship_kind: "associated_with",
        split_sizes: [1, 1],
      }),
    ).toEqual(["e-a", "e-b"]);
  });
});

describe("motif and cycle entity extraction", () => {
  it("collects deterministic motif entries with entity ids", () => {
    const motifs = sampleMotifs();
    const cycles = sampleCycles();
    expect(triangleEntityIds(motifs.triangles[0]!)).toEqual(["e-a", "e-b", "e-c"]);
    expect(starEntityIds(motifs.stars[0]!)).toEqual(["e-a", "e-b", "e-c", "e-d"]);
    expect(sharedPivotEntityIds(motifs.shared_pivots[0]!)).toEqual([
      "e-a",
      "e-b",
      "e-c",
      "e-d",
    ]);
    expect(cycleEntityIds(cycles.cycles[0]!)).toEqual(["e-a", "e-b", "e-c"]);
    const entries = collectMotifEntries(motifs, cycles);
    expect(entries).toHaveLength(4);
    expect(entries.map((entry) => entry.kind)).toEqual([
      "triangle",
      "star",
      "shared_pivot",
      "cycle",
    ]);
  });
});

describe("computeAnalyticsTelemetry", () => {
  it("aggregates executive telemetry from loaded reports", () => {
    const telemetry = computeAnalyticsTelemetry({
      centrality: sampleCentrality(),
      communities: sampleCommunities(),
      bridges: sampleBridges(),
      motifs: sampleMotifs(),
      cycles: sampleCycles(),
      metric: "pagerank",
      maxMarking: "tlp:green",
    });
    expect(telemetry.nodeCount).toBe(3);
    expect(telemetry.edgeCount).toBe(4);
    expect(telemetry.topKeyPlayer).toBe("Alice");
    expect(telemetry.communityCount).toBe(2);
    expect(telemetry.bridgeCount).toBe(1);
    expect(telemetry.articulationCount).toBe(1);
    expect(telemetry.motifCount).toBe(4);
    expect(telemetry.activeCeiling).toBe("tlp:green");
  });
});
