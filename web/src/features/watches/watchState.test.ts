import { describe, expect, it } from "vitest";
import type { Alert, WatchRule } from "../../api/types";
import {
  computeWatchTriageKpis,
  createDefaultConditionDraft,
  filterAlerts,
  formatEvaluationSummary,
  sortAlertsByPriority,
  validateWatchConditionDraft,
  validateWatchRuleName,
} from "./watchState";

function alert(partial: Partial<Alert> & Pick<Alert, "id" | "severity" | "status">): Alert {
  return {
    investigation_id: "case-1",
    rule_id: "rule-1",
    rule_name: "Domains",
    provenance: "analytical",
    fingerprint: `fp-${partial.id}`,
    title: `Alert ${partial.id}`,
    summary: "summary",
    matched_entity_ids: [],
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
    ...partial,
  };
}

function rule(partial: Partial<WatchRule> & Pick<WatchRule, "id" | "enabled">): WatchRule {
  return {
    investigation_id: "case-1",
    name: "Rule",
    severity: "medium",
    condition: { type: "oql_match_count", query: "kind = domain", min_matches: 1 },
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
    ...partial,
  };
}

describe("computeWatchTriageKpis", () => {
  it("counts alert statuses and active rules", () => {
    const actual = computeWatchTriageKpis(
      [
        alert({ id: "a1", severity: "high", status: "open" }),
        alert({ id: "a2", severity: "low", status: "acknowledged" }),
        alert({ id: "a3", severity: "medium", status: "resolved" }),
        alert({ id: "a4", severity: "info", status: "dismissed" }),
      ],
      [rule({ id: "r1", enabled: true }), rule({ id: "r2", enabled: false })],
    );
    expect(actual).toEqual({
      openAlerts: 1,
      acknowledgedAlerts: 1,
      resolvedOrDismissed: 2,
      activeRules: 1,
    });
  });
});

describe("filterAlerts", () => {
  const alerts = [
    alert({
      id: "a1",
      severity: "critical",
      status: "open",
      title: "Bridge cut",
      rule_name: "Bridges",
    }),
    alert({
      id: "a2",
      severity: "low",
      status: "acknowledged",
      title: "Domain hit",
      triage_note: "reviewing evil.example",
    }),
    alert({
      id: "a3",
      severity: "high",
      status: "resolved",
      matched_entity_ids: ["ent-abc"],
    }),
  ];

  it("filters by status and severity", () => {
    expect(filterAlerts(alerts, "open", "all", "").map((item) => item.id)).toEqual(["a1"]);
    expect(filterAlerts(alerts, "all", "high", "").map((item) => item.id)).toEqual(["a3"]);
  });

  it("filters by text across title, note, rule, and entity ids", () => {
    expect(filterAlerts(alerts, "all", "all", "bridge").map((item) => item.id)).toEqual(["a1"]);
    expect(filterAlerts(alerts, "all", "all", "evil.example").map((item) => item.id)).toEqual([
      "a2",
    ]);
    expect(filterAlerts(alerts, "all", "all", "ent-abc").map((item) => item.id)).toEqual(["a3"]);
  });
});

describe("sortAlertsByPriority", () => {
  it("orders severity desc, open before ack before resolved/dismissed, newest first, id tie-break", () => {
    const input = [
      alert({
        id: "b",
        severity: "high",
        status: "open",
        created_at: "2024-01-02T00:00:00Z",
      }),
      alert({
        id: "a",
        severity: "high",
        status: "open",
        created_at: "2024-01-02T00:00:00Z",
      }),
      alert({
        id: "c",
        severity: "critical",
        status: "resolved",
        created_at: "2024-01-03T00:00:00Z",
      }),
      alert({
        id: "d",
        severity: "high",
        status: "acknowledged",
        created_at: "2024-01-04T00:00:00Z",
      }),
      alert({
        id: "e",
        severity: "high",
        status: "open",
        created_at: "2024-01-01T00:00:00Z",
      }),
      alert({
        id: "f",
        severity: "medium",
        status: "dismissed",
        created_at: "2024-01-05T00:00:00Z",
      }),
    ];
    expect(sortAlertsByPriority(input).map((item) => item.id)).toEqual([
      "c",
      "a",
      "b",
      "e",
      "d",
      "f",
    ]);
  });
});

describe("validateWatchConditionDraft", () => {
  it("validates every WatchCondition variant", () => {
    expect(
      validateWatchConditionDraft({
        ...createDefaultConditionDraft("oql_match_count"),
        query: "kind = ip",
        threshold: 2,
      }),
    ).toEqual({
      ok: true,
      condition: { type: "oql_match_count", query: "kind = ip", min_matches: 2 },
    });
    expect(
      validateWatchConditionDraft({
        ...createDefaultConditionDraft("schema_violation"),
        threshold: 3,
      }),
    ).toEqual({
      ok: true,
      condition: { type: "schema_violation", min_violations: 3 },
    });
    expect(
      validateWatchConditionDraft({
        ...createDefaultConditionDraft("bridge_detected"),
        threshold: 1,
      }),
    ).toEqual({
      ok: true,
      condition: { type: "bridge_detected", min_bridges: 1 },
    });
    expect(
      validateWatchConditionDraft({
        ...createDefaultConditionDraft("cycle_detected"),
        threshold: 2,
        cycleDirected: false,
        maxCycleLen: 4,
      }),
    ).toEqual({
      ok: true,
      condition: {
        type: "cycle_detected",
        directed: false,
        max_cycle_len: 4,
        min_cycles: 2,
      },
    });
    expect(
      validateWatchConditionDraft({
        ...createDefaultConditionDraft("cross_case_pivot"),
        threshold: 5,
      }),
    ).toEqual({
      ok: true,
      condition: { type: "cross_case_pivot", min_overlaps: 5 },
    });
  });

  it("rejects invalid bounds and empty OQL", () => {
    expect(
      validateWatchConditionDraft({
        ...createDefaultConditionDraft("oql_match_count"),
        query: "   ",
      }).ok,
    ).toBe(false);
    expect(
      validateWatchConditionDraft({
        ...createDefaultConditionDraft("bridge_detected"),
        threshold: 0,
      }).ok,
    ).toBe(false);
    expect(
      validateWatchConditionDraft({
        ...createDefaultConditionDraft("cycle_detected"),
        maxCycleLen: 9,
      }).ok,
    ).toBe(false);
  });
});

describe("validateWatchRuleName", () => {
  it("requires a non-empty name within 120 characters", () => {
    expect(validateWatchRuleName("  ")).toMatch(/empty/i);
    expect(validateWatchRuleName("ok")).toBeNull();
    expect(validateWatchRuleName("x".repeat(121))).toMatch(/120/);
  });
});

describe("formatEvaluationSummary", () => {
  it("renders deterministic evaluation banner text", () => {
    expect(
      formatEvaluationSummary({
        evaluated_rules: 3,
        triggered_rules: 2,
        created_alerts: 1,
        deduped_alerts: 4,
        auto_resolved_alerts: 0,
      }),
    ).toBe(
      "Evaluated 3 · triggered 2 · new alerts 1 · duplicates suppressed 4 · auto-resolved 0",
    );
  });
});
