import { describe, expect, it } from "vitest";
import type { EntityMergeRecord } from "../../api/types";
import {
  absorbedSnapshotSummary,
  buildCompareFields,
  canSubmitMerge,
  canSubmitUnmerge,
  createEmptyCompareDraft,
  filterMergesByStatus,
  provenanceGlyph,
  survivorChipLabel,
} from "./mergeState";

const activeMerge: EntityMergeRecord = {
  id: "m1",
  investigation_id: "c1",
  kept_entity_id: "e1",
  absorbed_entity_id: "e2",
  absorbed_entity: {
    id: "e2",
    investigation_id: "c1",
    seq: 2,
    kind: "hostname",
    canonical_value: "www.example.com",
    label: "",
    notes: "",
    provenance: "external",
    fields: [],
    source_ids: [],
    marking: "tlp:green",
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-02T00:00:00Z",
  },
  repointed_state: {
    resolution_id: "r1",
    property_writes: [],
    source_writes: [],
    reparented_assertions: [],
    aliases_added: [],
    repointed_relationships: [],
  },
  reason: "same host",
  merged_by: "analyst",
  merged_at: "2024-01-03T00:00:00Z",
  status: "active",
  survivor: {
    id: "e1",
    reference: "E-1",
    kind: "domain",
    value: "example.com",
    label: "Example",
    provenance: "collected",
  },
  actor: "analyst",
  created_at: "2024-01-03T00:00:00Z",
};

const unmergedMerge: EntityMergeRecord = {
  ...activeMerge,
  id: "m2",
  status: "unmerged",
  unmerged_at: "2024-01-04T00:00:00Z",
  unmerge_reason: "false positive",
};

describe("mergeState", () => {
  it("filters ledger rows by status", () => {
    const rows = [activeMerge, unmergedMerge];
    expect(filterMergesByStatus(rows, "all")).toHaveLength(2);
    expect(filterMergesByStatus(rows, "active").map((row) => row.id)).toEqual(["m1"]);
    expect(filterMergesByStatus(rows, "unmerged").map((row) => row.id)).toEqual(["m2"]);
  });

  it("gates merge and unmerge on non-empty rationale and distinct ids", () => {
    expect(
      canSubmitMerge({
        survivorId: "e1",
        absorbedId: "e2",
        reason: "same",
      }),
    ).toBe(true);
    expect(
      canSubmitMerge({
        survivorId: "e1",
        absorbedId: "e1",
        reason: "same",
      }),
    ).toBe(false);
    expect(
      canSubmitMerge({
        survivorId: "e1",
        absorbedId: "e2",
        reason: "   ",
      }),
    ).toBe(false);
    expect(canSubmitUnmerge("split identities")).toBe(true);
    expect(canSubmitUnmerge("")).toBe(false);
  });

  it("builds side-by-side compare fields with differs flags", () => {
    const fields = buildCompareFields(
      {
        id: "e1",
        reference: "E-1",
        kind: "domain",
        value: "example.com",
        label: "Example",
        provenance: "collected",
        notes: "",
        marking: "tlp:clear",
      },
      {
        id: "e2",
        reference: "E-2",
        kind: "hostname",
        value: "EXAMPLE.COM",
        label: "",
        provenance: "external",
        notes: "alias",
        marking: "tlp:green",
      },
    );
    expect(fields.find((field) => field.key === "kind")?.differs).toBe(true);
    expect(fields.find((field) => field.key === "provenance")?.survivor).toBe("collected");
    expect(fields.find((field) => field.key === "notes")?.absorbed).toBe("alias");
  });

  it("formats absorbed snapshot summary and survivor chips", () => {
    expect(absorbedSnapshotSummary(activeMerge.absorbed_entity)).toBe(
      "hostname · www.example.com",
    );
    expect(survivorChipLabel(activeMerge)).toBe("E-1");
    expect(provenanceGlyph("agent")).toBe("AI");
    expect(createEmptyCompareDraft({ survivorId: "a", absorbedId: "b", reason: " x " })).toEqual({
      survivorId: "a",
      absorbedId: "b",
      reason: "x",
    });
  });
});
