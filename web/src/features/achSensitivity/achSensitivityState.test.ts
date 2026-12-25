import { beforeEach, describe, expect, it } from "vitest";
import type { AchSensitivityView } from "../../api/types";
import {
  achSensitivityExportFilename,
  appendRatingOverride,
  createInitialAchSensitivityState,
  formatAchSensitivityCsv,
  formatAchSensitivityJson,
  formatAchSensitivityMarkdown,
  gaugeStrokeDash,
  loadAchSensitivitySession,
  rankingBarWidth,
  resetAchSensitivitySessions,
  saveAchSensitivitySession,
  scenarioLabel,
  sortLeaveOneOut,
  toAchSensitivityQuery,
  toAchSimulateRequest,
  toggleExcludedEvidence,
  verdictLabel,
} from "./achSensitivityState";

function viewFixture(): AchSensitivityView {
  return {
    investigation_id: "case-1",
    marking_ceiling: "tlp:green",
    nato_weighted: false,
    baseline_ranking: [
      {
        hypothesis_id: "h1",
        title: "Alpha",
        inconsistency_score: 1,
        consistency_count: 2,
        support_score: 3,
        rank: 1,
      },
    ],
    baseline_leader_id: "h1",
    baseline_leader_title: "Alpha",
    lead_margin: 2,
    leave_one_out: [
      {
        evidence_id: "e2",
        evidence_kind: "source",
        label: "Weak rumor",
        provenance: "external",
        diagnosticity_score: 10,
        flips_leader: false,
        lead_margin_delta: 0,
        impact_tier: "non_diagnostic",
      },
      {
        evidence_id: "e1",
        evidence_kind: "source",
        label: "DNS",
        provenance: "collected",
        diagnosticity_score: 80,
        flips_leader: true,
        new_leader_id: "h2",
        new_leader_title: "Beta",
        lead_margin_delta: -2,
        impact_tier: "critical_flip",
      },
    ],
    stress_tests: [
      {
        scenario_id: "baseline",
        leader_id: "h1",
        leader_title: "Alpha",
        leader_changed: false,
        lead_margin: 2,
        included_evidence_count: 3,
        ranking: [],
      },
      {
        scenario_id: "no_ai_evidence",
        leader_id: "h2",
        leader_title: "Beta",
        leader_changed: true,
        lead_margin: 1,
        included_evidence_count: 2,
        ranking: [],
      },
    ],
    robustness_score: 55,
    fragility_verdict: "sensitive",
    visible_hypothesis_count: 2,
    visible_evidence_count: 3,
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

describe("achSensitivityState", () => {
  beforeEach(() => {
    resetAchSensitivitySessions();
  });

  it("builds query and simulate payloads from UI state", () => {
    const state = {
      ...createInitialAchSensitivityState(),
      natoWeighted: true,
      query: "dns",
      excludeAi: true,
      minNatoReliability: "B",
      excludedEvidenceIds: ["e1"],
    };
    expect(toAchSensitivityQuery(state, { markingCeiling: "tlp:green" })).toEqual({
      nato_weighted: true,
      marking_ceiling: "tlp:green",
      q: "dns",
    });
    expect(toAchSimulateRequest(state, { markingCeiling: "tlp:green" })).toEqual({
      nato_weighted: true,
      marking_ceiling: "tlp:green",
      excluded_evidence_ids: ["e1"],
      exclude_provenances: ["ai"],
      min_nato_reliability: "B",
      rating_overrides: [],
    });
  });

  it("sorts leave-one-out rows, toggles exclusions, and upserts overrides", () => {
    const sorted = sortLeaveOneOut(viewFixture().leave_one_out);
    expect(sorted[0]?.evidence_id).toBe("e1");
    expect(toggleExcludedEvidence(["e1"], "e2")).toEqual(["e1", "e2"]);
    expect(toggleExcludedEvidence(["e1", "e2"], "e1")).toEqual(["e2"]);
    expect(
      appendRatingOverride(
        [{ evidence_id: "e1", hypothesis_id: "h1", rating: "consistent" }],
        { evidence_id: "e1", hypothesis_id: "h1", rating: "inconsistent" },
      ),
    ).toEqual([{ evidence_id: "e1", hypothesis_id: "h1", rating: "inconsistent" }]);
  });

  it("formats deterministic exports and session state", () => {
    const view = viewFixture();
    expect(verdictLabel(view.fragility_verdict)).toBe("SENSITIVE");
    expect(scenarioLabel("no_ai_evidence")).toBe("No AI");
    expect(formatAchSensitivityJson(view)).toContain("\"robustness_score\": 55");
    expect(formatAchSensitivityCsv(view)).toContain("critical_flip");
    expect(formatAchSensitivityMarkdown(view)).toContain("LEADER FLIP");
    expect(achSensitivityExportFilename("case 1", "md")).toBe("ach-sensitivity-case_1.md");
    expect(gaugeStrokeDash(50, 10).offset).toBeGreaterThan(0);
    const leader = view.baseline_ranking[0];
    expect(leader).toBeDefined();
    if (leader) {
      expect(rankingBarWidth(leader, view.baseline_ranking)).toBe(100);
    }
    saveAchSensitivitySession("case-1", { ...createInitialAchSensitivityState(), excludeAi: true });
    expect(loadAchSensitivitySession("case-1", createInitialAchSensitivityState()).excludeAi).toBe(true);
  });
});
