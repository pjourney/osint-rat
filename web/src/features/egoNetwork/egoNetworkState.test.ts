import { describe, expect, it, vi } from "vitest";
import type { EgoNetworkView, Entity, Relationship } from "../../api/types";
import {
  buildRadialEgoLayout,
  clampEgoHops,
  clampEgoMaxNodes,
  createInitialEgoNetworkState,
  egoNetworkExportFilename,
  formatEgoNetworkCsv,
  formatEgoNetworkGraphMl,
  formatEgoNetworkJson,
  formatEgoNetworkMermaid,
  highestDegreeEntityId,
  inspectEgoNetworkNode,
  recenterEgoNetwork,
  toEgoNetworkQuery,
  truncateEgoLabel,
} from "./egoNetworkState";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>("../../api/client");
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

function entityFixture(id: string, label: string): Entity {
  return {
    id,
    investigation_id: "case-1",
    seq: 1,
    kind: "domain",
    value: label,
    label,
    notes: "",
    provenance: "collected",
    fields: [],
    source_ids: [],
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
  };
}

function viewFixture(): EgoNetworkView {
  return {
    investigation_id: "case-1",
    case_name: "Demo",
    effective_marking: "tlp:green",
    seed_entity_id: "seed",
    hops: 2,
    direction: "both",
    entity_kinds: [],
    relation_kinds: [],
    provenances: [],
    max_nodes: 100,
    nodes: [
      {
        entity_id: "seed",
        label: "seed.example",
        kind: "domain",
        hop_distance: 0,
        provenance: "collected",
        provenance_badge: "COL",
        confidence: "high",
        in_degree: 0,
        out_degree: 1,
        is_frontier: false,
        unexplored_degree: 0,
      },
      {
        entity_id: "hop1",
        label: "hop1.example",
        kind: "domain",
        hop_distance: 1,
        provenance: "collected",
        provenance_badge: "COL",
        confidence: "high",
        in_degree: 1,
        out_degree: 1,
        is_frontier: false,
        unexplored_degree: 0,
      },
      {
        entity_id: "hop2",
        label: "hop2.example",
        kind: "ip",
        hop_distance: 2,
        provenance: "collected",
        provenance_badge: "COL",
        confidence: "medium",
        in_degree: 1,
        out_degree: 0,
        is_frontier: true,
        unexplored_degree: 2,
      },
    ],
    edges: [
      {
        relationship_id: "e1",
        from_id: "seed",
        to_id: "hop1",
        kind: "resolves_to",
        provenance: "collected",
        provenance_badge: "COL",
        confidence: "high",
      },
      {
        relationship_id: "e2",
        from_id: "hop1",
        to_id: "hop2",
        kind: "resolves_to",
        provenance: "collected",
        provenance_badge: "COL",
        confidence: "medium",
      },
    ],
    ring_summary: [
      { hop: 0, node_count: 1, edge_count: 0, entity_kinds: { domain: 1 } },
      { hop: 1, node_count: 1, edge_count: 1, entity_kinds: { domain: 1 } },
      { hop: 2, node_count: 1, edge_count: 1, entity_kinds: { ip: 1 } },
    ],
    bridging_neighbors: [
      {
        entity_id: "hop1",
        label: "hop1.example",
        kind: "domain",
        reached_far_nodes: 1,
        hop_distance: 1,
      },
    ],
    kpis: {
      total_nodes: 3,
      total_edges: 2,
      ego_density: 0.333,
      clustering_coefficient: 0,
      frontier_count: 1,
      truncated: false,
      truncated_node_count: 0,
    },
    visible_entities: [],
    available_entity_kinds: ["domain", "ip"],
    available_relation_kinds: ["resolves_to"],
    truncated: false,
    truncated_node_count: 0,
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

describe("egoNetworkState", () => {
  it("defaults the seed to the selected entity or the highest-degree entity", () => {
    const entities = [entityFixture("a", "a.example"), entityFixture("b", "b.example")];
    const relationships: Relationship[] = [
      {
        id: "r1",
        investigation_id: "case-1",
        seq: 1,
        from_id: "b",
        to_id: "a",
        kind: "related_to",
        provenance: "collected",
        confidence: "high",
        notes: "",
        source_ids: [],
        created_at: "2024-01-01T00:00:00Z",
      },
    ];
    expect(highestDegreeEntityId(entities, relationships)).toBe("a");
    expect(createInitialEgoNetworkState("b", "a").seedEntityId).toBe("b");
    expect(createInitialEgoNetworkState(null, "a").seedEntityId).toBe("a");
  });

  it("clamps hops and max nodes and re-centers on a clicked node", () => {
    expect(clampEgoHops(0)).toBe(1);
    expect(clampEgoHops(9)).toBe(4);
    expect(clampEgoMaxNodes(0)).toBe(1);
    expect(clampEgoMaxNodes(999)).toBe(300);
    const next = recenterEgoNetwork(createInitialEgoNetworkState("seed", null), "hop2");
    expect(next.seedEntityId).toBe("hop2");
    expect(toEgoNetworkQuery(next, { markingCeiling: "tlp:green" })?.hops).toBe(2);
  });

  it("builds a deterministic radial layout and export payloads", () => {
    const view = viewFixture();
    const layout = buildRadialEgoLayout(view);
    expect(layout.nodes.find((node) => node.id === "seed")).toMatchObject({ hop: 0 });
    expect(layout.rings).toHaveLength(2);
    expect(formatEgoNetworkJson(view)).toContain("seed.example");
    expect(formatEgoNetworkCsv(view)).toContain("hop_distance");
    expect(formatEgoNetworkGraphMl(view)).toContain("<graphml");
    expect(formatEgoNetworkMermaid(view)).toContain("flowchart LR");
    expect(egoNetworkExportFilename("case-1", "seed", "json")).toBe("ego-network-case-1-seed.json");
  });

  it("inspects a node without changing the seed", () => {
    const inspected = inspectEgoNetworkNode(createInitialEgoNetworkState("seed", null), "hop1");
    expect(inspected.seedEntityId).toBe("seed");
    expect(inspected.selectedNodeId).toBe("hop1");
  });

  it("spaces crowded hop rings and truncates long labels", () => {
    const view = viewFixture();
    const seedNode = view.nodes[0];
    const hopTemplate = view.nodes[1];
    if (!seedNode || !hopTemplate) {
      throw new Error("fixture nodes missing");
    }
    view.nodes = [
      seedNode,
      ...Array.from({ length: 12 }, (_, index) => ({
        ...hopTemplate,
        entity_id: `hop1-${index}`,
        label: `very-long-hostname-${index}.example.com`,
      })),
    ];
    const layout = buildRadialEgoLayout(view);
    const hop1 = layout.nodes.filter((node) => node.hop === 1);
    const firstHop = hop1[0];
    if (!firstHop) {
      throw new Error("hop-1 layout missing");
    }
    const radius = Math.hypot(firstHop.x - layout.center, firstHop.y - layout.center);
    expect(radius).toBeGreaterThan(140);
    expect(layout.size).toBeGreaterThan(640);
    expect(truncateEgoLabel("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")).toBe(
      "aaaaaaaaaaaaaaaaaa…",
    );
  });
});
