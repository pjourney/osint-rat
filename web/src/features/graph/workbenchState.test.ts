import { describe, expect, it } from "vitest";
import type { GraphWorkbenchView } from "../../api/types";
import { workbenchBridges, workbenchCentrality, workbenchCommunities } from "./workbenchState";

const view: GraphWorkbenchView = {
  nodes: [
    {
      id: "e1",
      reference: "E-1",
      kind: "domain",
      value: "example.com",
      label: "Example",
      provenance: "collected",
      marking: "tlp:green",
      community_id: 0,
      centrality_score: 1,
      pagerank: 0.4,
      degree: 2,
      is_articulation_point: true,
    },
  ],
  edges: [
    {
      id: "r1",
      reference: "R-1",
      kind: "resolves_to",
      from_id: "e1",
      to_id: "e2",
      from_ref: "E-1",
      to_ref: "E-2",
      provenance: "collected",
      confidence: "high",
      is_bridge: true,
      on_shortest_path: true,
    },
  ],
  node_count: 1,
  edge_count: 1,
  truncated: false,
  provenance: { collected: 2, external: 0, analyst: 0, analytical: 0, agent: 0 },
  provenance_badges: { COL: 2, EXT: 0, ANL: 0, AI: 0 },
  redaction: { entities: 0, relationships: 0, total_redacted: 0 },
  communities: [{ id: 0, member_ids: ["e1"], size: 1 }],
  articulation_ids: ["e1"],
  bridge_ids: ["r1"],
  passive_only: true,
  zero_writeback: true,
};

describe("workbench overlay adapters", () => {
  it("maps centrality, communities, and bridges onto existing report shapes", () => {
    expect(workbenchCentrality(view).entities[0]?.pagerank).toBe(0.4);
    expect(workbenchCommunities(view).communities[0]?.members[0]?.reference).toBe("E-1");
    expect(workbenchBridges(view).bridges[0]?.relationship_id).toBe("r1");
    expect(workbenchBridges(view).articulation_points[0]?.entity_id).toBe("e1");
  });
});
