import { describe, expect, it } from "vitest";
import type { Entity, PropertyAssertion, PropertyConflict, Source } from "../api/types";
import {
  filterEntityCorroboration,
  groupPropertyAssertionHistory,
  predictedLeadCounterpart,
  summarizeAdmiralty,
} from "./objectExplorer";

const entity: Entity = {
  id: "e1",
  investigation_id: "c1",
  seq: 1,
  kind: "domain",
  value: "example.com",
  label: "Example",
  notes: "",
  provenance: "collected",
  fields: [],
  source_ids: ["s1"],
  created_at: "2024-01-01T00:00:00Z",
  updated_at: "2024-01-01T00:00:00Z",
};

function assertion(
  partial: Partial<PropertyAssertion> & Pick<PropertyAssertion, "id" | "key" | "value" | "provenance">,
): PropertyAssertion {
  return {
    investigation_id: "c1",
    entity_id: "e1",
    confidence: "medium",
    asserted_by: "test",
    asserted_at: "2024-01-02T00:00:00Z",
    ...partial,
  };
}

describe("groupPropertyAssertionHistory", () => {
  it("groups by key, preserves provenance badges, and flags conflicts", () => {
    const assertions = [
      assertion({
        id: "a1",
        key: "owner",
        value: "Alice",
        provenance: "collected",
        asserted_at: "2024-01-01T00:00:00Z",
      }),
      assertion({
        id: "a2",
        key: "owner",
        value: "Bob",
        provenance: "external",
        asserted_at: "2024-02-01T00:00:00Z",
      }),
      assertion({
        id: "a3",
        key: "country",
        value: "US",
        provenance: "analyst",
      }),
    ];
    const conflicts: PropertyConflict[] = [
      {
        key: "owner",
        assertions: [
          {
            assertion_id: "a1",
            entity_id: "e1",
            value: "Alice",
            provenance: "collected",
            confidence: "medium",
            asserted_at: "2024-01-01T00:00:00Z",
          },
          {
            assertion_id: "a2",
            entity_id: "e1",
            value: "Bob",
            provenance: "external",
            confidence: "medium",
            asserted_at: "2024-02-01T00:00:00Z",
          },
        ],
      },
    ];
    const groups = groupPropertyAssertionHistory(assertions, conflicts);
    expect(groups).toHaveLength(2);
    const owner = groups.find((group) => group.key === "owner");
    expect(owner).toBeDefined();
    expect(owner!.hasConflict).toBe(true);
    expect(owner!.assertions[0]?.provenanceBadge).toBe("EXT");
    expect(owner!.assertions[1]?.provenanceBadge).toBe("COL");
    const country = groups.find((group) => group.key === "country");
    expect(country).toBeDefined();
    expect(country!.hasConflict).toBe(false);
    expect(country!.assertions[0]?.provenanceBadge).toBe("ANL");
  });
});

describe("summarizeAdmiralty", () => {
  it("returns strongest NATO grade from linked sources", () => {
    const sources: Source[] = [
      {
        id: "s1",
        investigation_id: "c1",
        seq: 1,
        kind: "http",
        title: "Wire",
        provenance: "collected",
        created_at: "2024-01-01T00:00:00Z",
        admiralty: "C3",
      },
      {
        id: "s2",
        investigation_id: "c1",
        seq: 2,
        kind: "http",
        title: "Brief",
        provenance: "external",
        created_at: "2024-01-01T00:00:00Z",
        admiralty: "A1",
      },
    ];
    const summary = summarizeAdmiralty(
      { ...entity, source_ids: ["s1", "s2"] },
      sources,
    );
    expect(summary.strongest).toBe("A1");
    expect(summary.grades).toHaveLength(2);
  });
});

describe("filterEntityCorroboration", () => {
  it("counts only claims for the entity", () => {
    const filtered = filterEntityCorroboration(
      {
        claims: [
          {
            kind: "assertion",
            claim_key: "owner",
            entity_id: "e1",
            assertion_ids: [],
            finding_ids: [],
            source_ids: [],
            origins: [],
            distinct_sources: 2,
            distinct_origins: 2,
            status: "corroborated",
            circular_warnings: [],
          },
          {
            kind: "assertion",
            claim_key: "other",
            entity_id: "e2",
            assertion_ids: [],
            finding_ids: [],
            source_ids: [],
            origins: [],
            distinct_sources: 1,
            distinct_origins: 1,
            status: "uncorroborated",
            circular_warnings: ["warn"],
          },
        ],
        corroborated: 1,
        single_origin_echo: 0,
        uncorroborated: 1,
        circular_warning_count: 1,
      },
      "e1",
    );
    expect(filtered.claims).toHaveLength(1);
    expect(filtered.corroborated).toBe(1);
    expect(filtered.uncorroborated).toBe(0);
  });
});

describe("predictedLeadCounterpart", () => {
  it("returns the other endpoint relative to the focus entity", () => {
    const lead = {
      from_id: "e1",
      to_id: "e9",
      from_label: "Example",
      to_label: "Other",
      from_kind: "domain",
      to_kind: "ip",
      adamic_adar: 1.2,
      jaccard: 0.5,
      common_neighbors: 2,
      preferential_attachment: 4,
      shared_neighbor_ids: [],
      shared_neighbor_labels: [],
      provenance: "ANL" as const,
      rationale: "shared neighbors",
    };
    expect(predictedLeadCounterpart(lead, "e1").id).toBe("e9");
    expect(predictedLeadCounterpart(lead, "e9").label).toBe("Example");
  });
});
