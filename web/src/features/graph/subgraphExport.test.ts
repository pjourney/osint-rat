import { describe, expect, it } from "vitest";
import type { Entity, Relationship } from "../../api/types";
import { buildSubgraphExport, subgraphToCsv, subgraphToJson } from "./subgraphExport";

const entities: Entity[] = [
  {
    id: "e2",
    investigation_id: "c1",
    seq: 2,
    kind: "ip",
    value: "192.0.2.1",
    label: "",
    notes: "",
    provenance: "analyst",
    fields: [],
    source_ids: [],
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
  },
  {
    id: "e1",
    investigation_id: "c1",
    seq: 1,
    kind: "domain",
    value: "example.com",
    label: "Example",
    notes: "",
    provenance: "collected",
    fields: [],
    source_ids: [],
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
  },
];

const relationships: Relationship[] = [
  {
    id: "r1",
    investigation_id: "c1",
    seq: 1,
    from_id: "e1",
    to_id: "e2",
    kind: "resolves_to",
    provenance: "collected",
    confidence: "high",
    notes: "",
    source_ids: [],
    created_at: "2024-01-01T00:00:00Z",
  },
];

describe("subgraph export", () => {
  it("orders nodes by seq and emits stable JSON", () => {
    const exported = buildSubgraphExport(entities, relationships);
    expect(exported.nodes.map((node) => node.reference)).toEqual(["E-1", "E-2"]);
    expect(subgraphToJson(entities, relationships)).toContain('"E-1"');
  });

  it("writes RFC-style CSV rows for nodes and edges", () => {
    const csv = subgraphToCsv(entities, relationships);
    expect(csv.split("\n")[0]).toBe("record,id,reference,kind,value_or_from,label_or_to,provenance");
    expect(csv).toContain("node,e1,E-1,domain,example.com,Example,COL");
    expect(csv).toContain("edge,r1,R-1,resolves_to,e1,e2,COL");
  });
});
