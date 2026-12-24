import { describe, expect, it } from "vitest";
import type { ResolutionStudioCandidate, ResolutionStudioView } from "../../api/types";
import {
  absorbedIdForSurvivor,
  canConfirmMerge,
  canMarkNotSame,
  createInitialResolutionState,
  escapeCsvField,
  filterResolutionCandidates,
  filterResolutionConflicts,
  filterResolutionRejections,
  formatResolutionQueueCsv,
  formatResolutionQueueJson,
  scoreBarWidth,
} from "./resolutionState";

const candidate: ResolutionStudioCandidate = {
  pair_id: "a:b",
  score: 0.82,
  high_confidence: true,
  rule: "normalized_name",
  reason: "normalized person name (hale jordan)",
  evidence: [],
  left: {
    id: "a",
    short_ref: "E-1",
    kind: "person",
    value: "Jordan Hale",
    label: "Jordan Hale",
    marking: "tlp:green",
    provenance: "analyst",
    provenance_badge: "ANL",
    identifier_summary: [],
    neighbor_count: 1,
  },
  right: {
    id: "b",
    short_ref: "E-2",
    kind: "person",
    value: "Hale, Jordan",
    label: "Hale, Jordan",
    marking: "tlp:green",
    provenance: "analyst",
    provenance_badge: "ANL",
    identifier_summary: [],
    neighbor_count: 1,
  },
  breakdown: {
    shared_identifiers: [],
    name_similarity: 1,
    shared_neighbors: { shared_count: 1, neighbor_ids: ["n"], sample_neighbors: ["Northbridge"] },
    field_matches: [],
    field_conflicts: [],
  },
  merge_preview: {
    consolidating_fields: [],
    conflicting_fields: [],
    consolidating_edges: [],
    zero_writeback: true,
  },
};

const view: ResolutionStudioView = {
  investigation_id: "c1",
  min_score: 0,
  kpis: {
    candidate_pair_count: 1,
    high_confidence_pair_count: 1,
    not_same_rejection_count: 1,
    active_merge_ledger_count: 0,
    property_conflict_count: 1,
    never_auto_merge: true,
    reversible_v17_ledger: true,
  },
  candidates: [candidate],
  rejections: [
    {
      entity_a: "a",
      entity_b: "c",
      label_a: "Jordan Hale",
      label_b: "Other Person",
      kind_a: "person",
      kind_b: "person",
      reason: "distinct operators",
      created_at: "2024-09-18T16:00:00Z",
    },
  ],
  property_conflicts: [
    {
      entity_id: "a",
      entity_label: "Jordan Hale",
      entity_kind: "person",
      entity_marking: "tlp:green",
      key: "role",
      assertions: [
        {
          assertion_id: "x",
          entity_id: "a",
          value: "analyst",
          provenance: "collected",
          provenance_badge: "COL",
          admiralty: "A1",
          confidence: "high",
          asserted_at: "2024-09-18T16:00:00Z",
          assertion_ref: "x",
        },
      ],
    },
  ],
};

describe("resolutionState", () => {
  it("creates a deterministic initial state from the case marking", () => {
    const state = createInitialResolutionState("tlp:green");
    expect(state.tab).toBe("candidates");
    expect(state.maxMarking).toBe("tlp:green");
    expect(state.confirmMerge).toBe(false);
  });

  it("filters candidates, conflicts, and rejections by text", () => {
    expect(filterResolutionCandidates(view.candidates, "jordan")).toHaveLength(1);
    expect(filterResolutionCandidates(view.candidates, "missing")).toHaveLength(0);
    expect(filterResolutionConflicts(view.property_conflicts, "role")).toHaveLength(1);
    expect(filterResolutionRejections(view.rejections, "distinct")).toHaveLength(1);
  });

  it("requires survivor, rationale, and explicit confirmation before merge", () => {
    expect(canConfirmMerge("a", "same person", true)).toBe(true);
    expect(canConfirmMerge("a", "same person", false)).toBe(false);
    expect(canConfirmMerge(null, "same person", true)).toBe(false);
    expect(canMarkNotSame("")).toBe(false);
    expect(canMarkNotSame("not the same")).toBe(true);
    expect(absorbedIdForSurvivor(candidate, "a")).toBe("b");
    expect(absorbedIdForSurvivor(candidate, "b")).toBe("a");
  });

  it("exports RFC 4180 CSV and JSON without mutating the view", () => {
    expect(escapeCsvField('Hale, "Jordan"')).toBe('"Hale, ""Jordan"""');
    const csv = formatResolutionQueueCsv(view);
    expect(csv.startsWith("pair_id,score,rule")).toBe(true);
    expect(csv.includes("Jordan Hale")).toBe(true);
    expect(formatResolutionQueueJson(view).includes('"never_auto_merge": true')).toBe(true);
    expect(scoreBarWidth(0.826)).toBe("83%");
  });
});
