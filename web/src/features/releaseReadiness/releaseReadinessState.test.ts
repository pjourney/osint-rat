import { beforeEach, describe, expect, it } from "vitest";
import type { ReleaseReadinessView } from "../../api/types";
import {
  allowedReleaseCeilings,
  clampReleaseCeiling,
  createInitialReleaseReadinessState,
  filterReleaseGates,
  loadReleaseReadinessSession,
  saveReleaseReadinessSession,
  formatReleaseReadinessCsv,
  formatReleaseReadinessJson,
  formatReleaseReadinessMarkdown,
  gaugeStrokeDash,
  recommendedStudioView,
  releaseReadinessExportFilename,
  resetReleaseReadinessSessions,
  toReleaseReadinessQuery,
  verdictLabel,
} from "./releaseReadinessState";

function viewFixture(): ReleaseReadinessView {
  return {
    investigation_id: "case-1",
    marking_ceiling: "tlp:green",
    release_ceiling: "tlp:amber",
    strict: false,
    verdict: "blocked",
    readiness_score: 41,
    gate_counts: { passed: 5, warned: 2, blocked: 1 },
    audit_chain_head_hash: "abc123",
    audit_entry_count: 4,
    redaction_preview: {
      release_ceiling: "tlp:amber",
      entities: { included: 3, redacted: 1 },
      relationships: { included: 2, redacted: 0 },
      evidence: { included: 2, redacted: 0 },
      assertions: { included: 1, redacted: 0 },
      redaction_rate_pct: 11.1,
    },
    gates: [
      {
        gate_id: "assertion_conflicts",
        title: "Assertion conflicts",
        category: "assertions",
        status: "block",
        score_weight: 14,
        earned_points: 0,
        summary: "high-severity conflict",
        metric_label: "1 high",
        affected_count: 1,
        remediation_studio: "assertionConflicts",
        remediation_hint: "Open Assertions",
        affected_ids: ["e1"],
        affected_labels: ["owner"],
      },
      {
        gate_id: "audit_chain_integrity",
        title: "Audit chain integrity",
        category: "custody",
        status: "warn",
        score_weight: 16,
        earned_points: 8,
        summary: "empty chain",
        metric_label: "0 entries",
        affected_count: 0,
        remediation_studio: "auditChain",
        remediation_hint: "Open Audit Chain",
        affected_ids: [],
        affected_labels: [],
      },
    ],
    remediation_queue: [],
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

describe("releaseReadinessState", () => {
  beforeEach(() => {
    resetReleaseReadinessSessions();
  });

  it("builds a query, filters gates, and exports a deterministic certificate", () => {
    const state = createInitialReleaseReadinessState("2024-04-01T00:00:00Z", "", "tlp:green");
    const query = toReleaseReadinessQuery(
      { ...state, strict: true },
      { markingCeiling: "tlp:green" },
    );
    expect(query.release_ceiling).toBe("tlp:green");
    expect(query.strict).toBe(true);
    expect(query.marking_ceiling).toBe("tlp:green");
    expect(query.as_of).toBe("2024-04-01T00:00:00Z");

    const view = viewFixture();
    expect(filterReleaseGates(view.gates, "block")).toHaveLength(1);
    expect(filterReleaseGates(view.gates, "all")).toHaveLength(2);
    expect(verdictLabel(view.verdict)).toBe("BLOCKED");
    expect(recommendedStudioView("assertionConflicts")).toBe("assertionConflicts");
    expect(recommendedStudioView("custody")).toBe("governance");
    expect(recommendedStudioView("unknown")).toBe("governance");
    expect(allowedReleaseCeilings("tlp:clear")).toEqual(["tlp:clear"]);
    expect(clampReleaseCeiling("tlp:red", "tlp:green")).toBe("tlp:green");
    const session = createInitialReleaseReadinessState("", "", "tlp:amber", "tlp:green");
    saveReleaseReadinessSession("case-1", { ...session, strict: true, releaseCeiling: "tlp:green" });
    expect(loadReleaseReadinessSession("case-1", session, "tlp:clear").releaseCeiling).toBe("tlp:clear");
    expect(loadReleaseReadinessSession("case-1", session, "tlp:green").strict).toBe(true);
    expect(gaugeStrokeDash(50, 10).offset).toBeGreaterThan(0);

    const json = formatReleaseReadinessJson(view);
    const csv = formatReleaseReadinessCsv(view);
    const markdown = formatReleaseReadinessMarkdown(view);
    expect(json).toContain("\"verdict\": \"blocked\"");
    expect(csv).toContain("investigation_id,case-1");
    expect(csv).toContain("release_ceiling,tlp:amber");
    expect(csv).toContain("verdict,blocked");
    expect(csv).toContain("readiness_score,41");
    expect(csv).toContain("audit_chain_head_hash,abc123");
    expect(csv).toContain("assertion_conflicts");
    expect(markdown).toContain("Pre-Release Readiness Certificate");
    expect(markdown).toContain("abc123");
    expect(markdown).toContain("case-1");
    expect(markdown).toContain("tlp:amber");
    expect(markdown).toContain("BLOCKED");
    expect(markdown).toContain("41");
    expect(releaseReadinessExportFilename("case 1", "md")).toBe("release-readiness-case_1.md");
  });
});
