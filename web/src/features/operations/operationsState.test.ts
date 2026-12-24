import { describe, expect, it } from "vitest";
import type {
  CaseOperationalSummary,
  OperationsOverviewView,
} from "../../api/types";
import {
  attentionQueueTotal,
  attentionScore,
  caseNeedsAttention,
  filterCases,
  filterRecentActivity,
  prepareCasePortfolio,
  sortCases,
  type OperationsFilters,
} from "./operationsState";

function summary(
  overrides: Partial<CaseOperationalSummary> & Pick<CaseOperationalSummary, "investigation_id" | "name">,
): CaseOperationalSummary {
  return {
    description: "",
    marking: "tlp:green",
    updated_at: "2024-01-01T00:00:00Z",
    entity_count: 0,
    relationship_count: 0,
    evidence_count: 0,
    finding_count: 0,
    pending_proposal_count: 0,
    open_conflict_count: 0,
    active_watch_count: 0,
    triggered_watch_count: 0,
    schema_has_custom: false,
    schema_violation_count: 0,
    active_merge_count: 0,
    audit_entry_count: 0,
    audit_chain_valid: true,
    latest_activity_at: null,
    ...overrides,
  };
}

const FILTERS: OperationsFilters = {
  search: "",
  marking: "all",
  needsAttentionOnly: false,
};

describe("caseNeedsAttention / attentionScore", () => {
  it("flags proposals, conflicts, watches, and schema violations", () => {
    expect(caseNeedsAttention(summary({ investigation_id: "a", name: "A" }))).toBe(false);
    expect(
      caseNeedsAttention(
        summary({ investigation_id: "b", name: "B", pending_proposal_count: 1 }),
      ),
    ).toBe(true);
    expect(
      caseNeedsAttention(summary({ investigation_id: "c", name: "C", open_conflict_count: 2 })),
    ).toBe(true);
    expect(
      caseNeedsAttention(
        summary({ investigation_id: "d", name: "D", triggered_watch_count: 1 }),
      ),
    ).toBe(true);
    expect(
      caseNeedsAttention(
        summary({ investigation_id: "e", name: "E", schema_violation_count: 3 }),
      ),
    ).toBe(true);
  });

  it("weights watches above conflicts and proposals", () => {
    const watchHeavy = summary({
      investigation_id: "w",
      name: "W",
      triggered_watch_count: 1,
    });
    const conflictHeavy = summary({
      investigation_id: "c",
      name: "C",
      open_conflict_count: 9,
      pending_proposal_count: 9,
    });
    expect(attentionScore(watchHeavy)).toBeGreaterThan(attentionScore(conflictHeavy));
  });
});

describe("filterCases", () => {
  const cases = [
    summary({
      investigation_id: "1",
      name: "Alpha Green",
      description: "passive dns",
      marking: "tlp:green",
      pending_proposal_count: 1,
    }),
    summary({
      investigation_id: "2",
      name: "Bravo Amber",
      description: "infra",
      marking: "tlp:amber",
      open_conflict_count: 2,
    }),
    summary({
      investigation_id: "3",
      name: "Quiet Clear",
      description: "archive",
      marking: "tlp:clear",
    }),
  ];

  it("filters by text search across name and description", () => {
    const actual = filterCases(cases, { ...FILTERS, search: "DNS" });
    expect(actual.map((row) => row.name)).toEqual(["Alpha Green"]);
  });

  it("filters by marking", () => {
    const actual = filterCases(cases, { ...FILTERS, marking: "tlp:amber" });
    expect(actual.map((row) => row.name)).toEqual(["Bravo Amber"]);
  });

  it("filters to needs-attention cases only", () => {
    const actual = filterCases(cases, { ...FILTERS, needsAttentionOnly: true });
    expect(actual.map((row) => row.name)).toEqual(["Alpha Green", "Bravo Amber"]);
  });
});

describe("sortCases", () => {
  const cases = [
    summary({
      investigation_id: "b",
      name: "Bravo",
      entity_count: 5,
      relationship_count: 1,
      latest_activity_at: "2024-02-01T00:00:00Z",
      pending_proposal_count: 1,
    }),
    summary({
      investigation_id: "a",
      name: "Alpha",
      entity_count: 10,
      relationship_count: 2,
      latest_activity_at: "2024-01-01T00:00:00Z",
      triggered_watch_count: 2,
    }),
    summary({
      investigation_id: "c",
      name: "Charlie",
      entity_count: 10,
      relationship_count: 9,
      latest_activity_at: "2024-03-01T00:00:00Z",
    }),
  ];

  it("sorts by recent activity newest-first with stable id tie-break", () => {
    expect(sortCases(cases, "recent_activity").map((row) => row.name)).toEqual([
      "Charlie",
      "Bravo",
      "Alpha",
    ]);
  });

  it("sorts by attention priority", () => {
    expect(sortCases(cases, "attention_priority").map((row) => row.name)).toEqual([
      "Alpha",
      "Bravo",
      "Charlie",
    ]);
  });

  it("sorts by entity scale then links", () => {
    expect(sortCases(cases, "entity_scale").map((row) => row.name)).toEqual([
      "Charlie",
      "Alpha",
      "Bravo",
    ]);
  });

  it("sorts by name ascending", () => {
    expect(sortCases(cases, "name").map((row) => row.name)).toEqual([
      "Alpha",
      "Bravo",
      "Charlie",
    ]);
  });
});

describe("prepareCasePortfolio / activity / queue", () => {
  it("composes filter then sort deterministically", () => {
    const overview: OperationsOverviewView = {
      ceiling: null,
      kpis: {
        visible_case_count: 2,
        excluded_case_count: 0,
        total_entities: 3,
        total_relationships: 1,
        total_pending_proposals: 1,
        total_open_conflicts: 0,
        total_triggered_watches: 0,
        total_schema_violations: 0,
        verified_audit_chain_count: 2,
      },
      audit_chain_health: {
        verified_case_count: 2,
        broken_case_count: 0,
        total_audit_entries: 4,
      },
      cases: [
        summary({
          investigation_id: "2",
          name: "Zulu",
          pending_proposal_count: 1,
          latest_activity_at: "2024-01-02T00:00:00Z",
        }),
        summary({
          investigation_id: "1",
          name: "Alpha",
          latest_activity_at: "2024-01-03T00:00:00Z",
        }),
      ],
      recent_activity: [
        {
          investigation_id: "1",
          investigation_name: "Alpha",
          investigation_marking: "tlp:green",
          action: "entity_created",
          actor: "analyst",
          timestamp: "2024-01-03T00:00:00Z",
          summary: "added",
          audit_seq: 1,
        },
        {
          investigation_id: "9",
          investigation_name: "Hidden",
          investigation_marking: "tlp:red",
          action: "export",
          actor: "analyst",
          timestamp: "2024-01-04T00:00:00Z",
          summary: "hidden",
          audit_seq: 1,
        },
      ],
    };
    const portfolio = prepareCasePortfolio(
      overview,
      { ...FILTERS, needsAttentionOnly: true },
      "name",
    );
    expect(portfolio.map((row) => row.name)).toEqual(["Zulu"]);
    const visible = new Set(portfolio.map((row) => row.investigation_id));
    expect(filterRecentActivity(overview.recent_activity, visible)).toEqual([]);
    expect(attentionQueueTotal(overview)).toBe(1);
  });
});
