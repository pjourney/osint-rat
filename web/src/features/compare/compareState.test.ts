import { describe, expect, it, vi } from "vitest";
import type { CompareEntitiesView, Entity, Relationship } from "../../api/types";
import {
  addCompareEntity,
  compareExportFilename,
  compareSelectorOptions,
  createInitialCompareState,
  filterPropertyDiffs,
  formatCompareCsv,
  formatCompareJson,
  formatCompareMarkdown,
  removeCompareEntity,
  toCompareSpec,
  topDegreeEntityIds,
} from "./compareState";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>("../../api/client");
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

function entity(id: string, label: string): Entity {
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

function viewFixture(): CompareEntitiesView {
  return {
    case_id: "case-1",
    case_name: "Demo",
    effective_marking: "tlp:green",
    entities: [
      {
        id: "a",
        kind: "domain",
        value: "left.example",
        label: "left.example",
        marking: "tlp:clear",
        provenance: "collected",
        provenance_badge: "COL",
        confidence: "high",
        in_degree: 0,
        out_degree: 2,
        evidence_count: 1,
        reliability_posture: "single_source",
        first_seen: "2024-01-01T00:00:00Z",
        last_seen: "2024-01-01T00:00:00Z",
        aliases: [],
        tags: [],
      },
      {
        id: "b",
        kind: "domain",
        value: "right.example",
        label: "right.example",
        marking: "tlp:clear",
        provenance: "collected",
        provenance_badge: "COL",
        confidence: "high",
        in_degree: 1,
        out_degree: 1,
        evidence_count: 1,
        reliability_posture: "single_source",
        first_seen: "2024-01-01T00:00:00Z",
        last_seen: "2024-01-01T00:00:00Z",
        aliases: [],
        tags: [],
      },
    ],
    pairwise: [
      {
        left_id: "a",
        right_id: "b",
        shared_neighbor_count: 1,
        neighbor_jaccard: 0.5,
        shared_evidence_count: 1,
        evidence_jaccard: 1,
        shared_property_value_count: 1,
        property_conflict_count: 1,
        direct_link_count: 1,
        direct_predicates: ["alias_of"],
        shortest_hop_distance: 1,
        composite_similarity: 0.8,
        verdict: "strong_overlap",
      },
    ],
    property_diffs: [
      { key: "owner", status: "identical", cells: [] },
      { key: "registrar", status: "divergent", cells: [] },
      { key: "tags", status: "unique", cells: [] },
    ],
    shared_neighbors: [],
    shared_evidence: [],
    direct_links: [],
    visible_entities: [],
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

describe("compareState", () => {
  it("caps selection at four entities and requires two before requesting", () => {
    let state = createInitialCompareState(["a"]);
    expect(toCompareSpec(state, {})).toBeNull();
    state = addCompareEntity(state, "b");
    state = addCompareEntity(state, "c");
    state = addCompareEntity(state, "d");
    state = addCompareEntity(state, "e");
    expect(state.entityIds).toEqual(["a", "b", "c", "d"]);
    expect(toCompareSpec(state, { markingCeiling: "tlp:green" })?.entity_ids).toHaveLength(4);
    state = removeCompareEntity(state, "d");
    expect(state.entityIds).toEqual(["a", "b", "c"]);
  });

  it("filters property diffs and ranks top-degree chips", () => {
    const view = viewFixture();
    expect(filterPropertyDiffs(view.property_diffs, "differences").map((row) => row.key)).toEqual([
      "registrar",
      "tags",
    ]);
    expect(filterPropertyDiffs(view.property_diffs, "shared").map((row) => row.key)).toEqual(["owner"]);
    const relationships: Relationship[] = [
      {
        id: "r1",
        investigation_id: "case-1",
        seq: 1,
        from_id: "a",
        to_id: "b",
        kind: "alias_of",
        provenance: "collected",
        confidence: "high",
        notes: "",
        source_ids: [],
        created_at: "2024-01-01T00:00:00Z",
      },
    ];
    expect(topDegreeEntityIds([entity("a", "left"), entity("b", "right"), entity("c", "iso")], relationships, 2)).toEqual([
      "a",
      "b",
    ]);
  });

  it("exports deterministic json csv and markdown from the redacted view", () => {
    const view = viewFixture();
    expect(formatCompareJson(view)).toContain("strong_overlap");
    expect(formatCompareCsv(view)).toContain("neighbor_jaccard");
    expect(formatCompareMarkdown(view)).toContain("left.example");
    expect(compareExportFilename("case/1", ["a", "b"], "md")).toBe("compare-case_1-a-b.md");
  });

  it("includes kind in selector labels so same-value entities stay distinct", () => {
    const domain = entity("a", "example.com");
    const hostname = { ...entity("b", "example.com"), kind: "hostname" };
    expect(compareSelectorOptions([domain, hostname], null).map((option) => option.label)).toEqual([
      "example.com · domain",
      "example.com · hostname",
    ]);
  });
});
