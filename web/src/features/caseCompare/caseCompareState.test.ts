import { describe, expect, it } from "vitest";
import type { CaseCompareView, InvestigationSummary } from "../../api/types";
import {
  caseCompareExportFilename,
  createInitialCaseCompareState,
  defaultOtherCaseId,
  formatCaseCompareCsv,
  formatCaseCompareJson,
  formatCaseCompareMarkdown,
  jaccardBarWidth,
  toCaseCompareQuery,
  visibleCompareTargets,
} from "./caseCompareState";

function summary(id: string, name: string, marking: InvestigationSummary["investigation"]["marking"]): InvestigationSummary {
  return {
    investigation: {
      id,
      name,
      description: "",
      tags: [],
      marking,
      created_at: "2024-01-01T00:00:00Z",
      updated_at: "2024-01-01T00:00:00Z",
    },
    page_count: 0,
    source_count: 0,
    finding_count: 0,
    entity_count: 1,
  };
}

function viewFixture(): CaseCompareView {
  return {
    left_investigation_id: "left",
    right_investigation_id: "right",
    left_investigation_name: "Left",
    right_investigation_name: "Right",
    left_marking: "tlp:green",
    right_marking: "tlp:green",
    match_mode: "normalized",
    limit: 100,
    truncated: false,
    kpis: {
      left_entity_count: 2,
      right_entity_count: 2,
      shared_entity_count: 1,
      left_only_entity_count: 1,
      right_only_entity_count: 1,
      divergent_entity_count: 1,
      total_attribute_conflicts: 1,
      shared_evidence_count: 1,
      entity_jaccard_pct: 33.3,
      evidence_jaccard_pct: 50,
      kind_breakdown: [{ kind: "domain", shared: 1, left_only: 1, right_only: 1 }],
    },
    matched: [
      {
        match_reason: "canonical_label",
        left: {
          id: "e1",
          kind: "domain",
          label: "shared.example",
          value: "shared.example",
          marking: "tlp:green",
          provenance: "collected",
          provenance_badge: "COL",
          confidence: "high",
          degree: 1,
        },
        right: {
          id: "e2",
          kind: "domain",
          label: "shared.example",
          value: "shared.example",
          marking: "tlp:green",
          provenance: "collected",
          provenance_badge: "COL",
          confidence: "medium",
          degree: 0,
        },
        attribute_diffs: [
          {
            key: "role",
            left_value: "analyst",
            right_value: "operator",
            diff_kind: "conflict",
          },
        ],
        divergent: true,
      },
    ],
    left_only: [
      {
        entity: {
          id: "e3",
          kind: "domain",
          label: "left-only.example",
          value: "left-only.example",
          marking: "tlp:green",
          provenance: "collected",
          provenance_badge: "COL",
          confidence: "unknown",
          degree: 0,
        },
      },
    ],
    right_only: [],
    shared_evidence: [
      {
        match_key: "abc123",
        match_kind: "sha256",
        left_id: "s1",
        right_id: "s2",
        left_title: "Left page",
        right_title: "Right page",
        left_provenance: "collected",
        right_provenance: "collected",
        left_provenance_badge: "COL",
        right_provenance_badge: "COL",
        left_nato_grade: "B2",
        right_nato_grade: "B2",
        content_hash: "abc123",
      },
    ],
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

describe("caseCompareState", () => {
  it("lists other visible cases and hides above-ceiling investigations", () => {
    const cases = [
      summary("left", "Left", "tlp:green"),
      summary("right", "Right", "tlp:green"),
      summary("hidden", "Hidden", "tlp:red"),
    ];
    const targets = visibleCompareTargets(cases, "left", "tlp:green");
    expect(targets.map((row) => row.investigation.id)).toEqual(["right"]);
    expect(defaultOtherCaseId(targets)).toBe("right");
    expect(defaultOtherCaseId([])).toBe("");
  });

  it("builds a query from UI state and formats deterministic exports", () => {
    const state = {
      ...createInitialCaseCompareState("right"),
      matchMode: "identifier" as const,
      entityKind: "domain",
      query: "shared",
    };
    expect(toCaseCompareQuery(state, { markingCeiling: "tlp:green" })).toEqual({
      match_mode: "identifier",
      limit: 100,
      marking_ceiling: "tlp:green",
      entity_kind: "domain",
      q: "shared",
    });
    const view = viewFixture();
    expect(formatCaseCompareJson(view)).toContain("shared.example");
    expect(formatCaseCompareCsv(view)).toContain("canonical_label");
    expect(formatCaseCompareMarkdown(view)).toContain("Cross-Case Comparison Report");
    expect(caseCompareExportFilename("left id", "right/id", "md")).toBe("case-compare-left_id-right_id.md");
    expect(jaccardBarWidth(33.3)).toBe("33.3%");
    expect(jaccardBarWidth(140)).toBe("100%");
  });
});
