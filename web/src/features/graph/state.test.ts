import { describe, expect, it } from "vitest";
import type {
  BridgesReport,
  CentralityReport,
  CommunityReport,
  EgoDiffReport,
  ShortestPathsReport,
} from "../../api/types";
import {
  bridgeHighlight,
  centralityRankMap,
  communityMembership,
  egoDiffEdgeRole,
  egoDiffNodeRole,
  egoDiffSummary,
  motifHighlight,
  pathHighlight,
  predicateChain,
  suggestedLinkHighlight,
  toggleOverlay,
} from "./state";

const pathReport: ShortestPathsReport = {
  from_id: "a",
  to_id: "c",
  direction: "undirected",
  max_hops: 8,
  paths: [
    {
      hops: 2,
      entity_ids: ["a", "b", "c"],
      steps: [
        {
          from_id: "a",
          to_id: "b",
          relationship_id: "r1",
          relationship_kind: "resolves_to",
          confidence: "high",
          provenance: "collected",
          reversed: false,
        },
        {
          from_id: "b",
          to_id: "c",
          relationship_id: "r2",
          relationship_kind: "hosted_on",
          confidence: "medium",
          provenance: "analyst",
          reversed: true,
        },
      ],
    },
  ],
};

describe("pathHighlight", () => {
  it("collects node and edge ids for the selected path", () => {
    const highlight = pathHighlight(pathReport.paths, 0);
    expect([...highlight.nodeIds].sort()).toEqual(["a", "b", "c"]);
    expect([...highlight.edgeIds].sort()).toEqual(["r1", "r2"]);
  });

  it("returns empty highlight when disconnected", () => {
    expect(pathHighlight([], 0).nodeIds.size).toBe(0);
  });
});

describe("oqlMatchHighlight", () => {
  it("highlights OQL match entity ids without inventing edges", async () => {
    const { oqlMatchHighlight } = await import("./state");
    const highlight = oqlMatchHighlight(["e1", "e2", "e1"]);
    expect([...highlight.nodeIds].sort()).toEqual(["e1", "e2"]);
    expect(highlight.edgeIds.size).toBe(0);
  });
});

describe("predicateChain", () => {
  it("formats directed and reversed hops", () => {
    expect(predicateChain(pathReport.paths, 0)).toBe("resolves_to → ←hosted_on");
  });
});

describe("overlay helpers", () => {
  it("maps community membership and centrality ranks", () => {
    const communities: CommunityReport = {
      communities: [
        {
          id: 0,
          members: [
            { entity_id: "a", reference: "E-1", kind: "domain", value: "a.com", label: "a" },
          ],
          internal_edges: 0,
          external_edges: 1,
          conductance: 0.5,
        },
      ],
      modularity: 0.2,
      entity_count: 1,
      edge_count: 1,
      converged: true,
    };
    const centrality: CentralityReport = {
      entities: [
        {
          entity_id: "a",
          reference: "E-1",
          kind: "domain",
          value: "a.com",
          label: "a",
          degree: 2,
          pagerank: 0.4,
          betweenness: 0.1,
          core_number: 1,
        },
      ],
      entity_count: 1,
      edge_count: 1,
      max_core: 1,
      iterations: 10,
      converged: true,
    };
    expect(communityMembership(communities).get("a")).toBe(0);
    expect(centralityRankMap(centrality).get("a")?.rank).toBe(1);
  });

  it("highlights bridge edges and articulation nodes", () => {
    const report: BridgesReport = {
      bridges: [
        {
          relationship_id: "r9",
          from_id: "a",
          to_id: "b",
          relationship_kind: "link",
          split_sizes: [2, 3],
        },
      ],
      articulation_points: [
        { entity_id: "a", kind: "domain", value: "a.com", degree: 3, components_created: 2 },
      ],
    };
    const highlight = bridgeHighlight(report);
    expect(highlight.edgeIds.has("r9")).toBe(true);
    expect(highlight.nodeIds.has("a")).toBe(true);
  });

  it("toggles overlay flags immutably", () => {
    const flags = {
      centrality: false,
      communities: false,
      bridges: false,
      motifs: false,
      suggestedLinks: false,
    };
    expect(toggleOverlay(flags, "bridges")).toEqual({
      ...flags,
      bridges: true,
    });
    expect(flags.bridges).toBe(false);
    expect(toggleOverlay(flags, "suggestedLinks").suggestedLinks).toBe(true);
  });

  it("highlights suggested-link endpoints and shared neighbors", () => {
    const highlight = suggestedLinkHighlight({
      from_id: "a",
      to_id: "b",
      from_label: "a",
      to_label: "b",
      from_kind: "domain",
      to_kind: "domain",
      adamic_adar: 1.2,
      jaccard: 0.5,
      common_neighbors: 2,
      preferential_attachment: 4,
      shared_neighbor_ids: ["w", "x"],
      shared_neighbor_labels: ["w", "x"],
      provenance: "ANL",
      rationale: "2 shared neighbors: w, x",
    });
    expect([...highlight.nodeIds].sort()).toEqual(["a", "b", "w", "x"]);
    expect(highlight.edgeIds.size).toBe(0);
  });
});

describe("motifHighlight", () => {
  it("highlights triangle members", () => {
    const highlight = motifHighlight({
      kind: "triangle",
      item: {
        entity_ids: ["a", "b", "c"],
        entities: [],
        relationship_ids: ["r1", "r2", "r3"],
        relationship_kinds: ["x", "y", "z"],
      },
    });
    expect(highlight.nodeIds.size).toBe(3);
    expect(highlight.edgeIds.size).toBe(3);
  });
});

describe("egoDiff helpers", () => {
  const report: EgoDiffReport = {
    seed: { entity_id: "seed", reference: "E-1", kind: "domain", value: "x", label: "x" },
    depth: 2,
    axis: "valid_time",
    from: "2024-01-01T00:00:00Z",
    to: "2024-12-01T00:00:00Z",
    added_entities: [
      { entity_id: "new", reference: "E-2", kind: "ip", value: "1.1.1.1", label: "" },
    ],
    removed_entities: [
      { entity_id: "old", reference: "E-3", kind: "ip", value: "2.2.2.2", label: "" },
    ],
    retained_entity_count: 4,
    added_relationships: ["r-add"],
    removed_relationships: ["r-rem"],
    retained_relationship_count: 7,
    changed_assertions: [],
    counts: {
      added_entities: 1,
      removed_entities: 1,
      retained_entities: 4,
      added_relationships: 1,
      removed_relationships: 1,
      retained_relationships: 7,
      changed_assertions: 0,
    },
  };

  it("classifies node and edge roles", () => {
    expect(egoDiffNodeRole("new", report)).toBe("added");
    expect(egoDiffNodeRole("old", report)).toBe("removed");
    expect(egoDiffNodeRole("seed", report)).toBe("retained");
    expect(egoDiffEdgeRole("r-add", report)).toBe("added");
    expect(egoDiffEdgeRole("r-rem", report)).toBe("removed");
  });

  it("summarizes added/removed/unchanged counts", () => {
    expect(egoDiffSummary(report)).toEqual({
      added: 2,
      removed: 2,
      unchanged: 11,
    });
  });
});
