import { describe, expect, it } from "vitest";
import type { OntologyHealthView } from "../../api/types";
import {
  clampStaleDays,
  createInitialHealthState,
  filterHealthFindings,
  formatHealthCsv,
  formatHealthJson,
  formatHealthMarkdown,
  formatPercent,
  gaugeStrokeDash,
  healthExportFilename,
  recommendedStudioView,
  toHealthStudioQuery,
} from "./healthState";

function viewFixture(): OntologyHealthView {
  return {
    investigation_id: "case-1",
    marking_ceiling: "tlp:green",
    stale_days: 90,
    reference_time: "2024-04-01T00:00:00Z",
    scorecard: {
      overall_score: 72,
      grade: "C",
      counts: {
        total_findings: 2,
        critical: 0,
        high: 1,
        medium: 1,
        low: 0,
        visible_entities: 4,
        visible_relationships: 3,
        visible_evidence: 2,
        visible_hypotheses: 1,
        corroborated_entity_ratio: 0.5,
        nato_graded_evidence_ratio: 0.5,
        ai_only_entity_ratio: 0.25,
      },
      findings: [
        {
          id: "provenance:entity:ai",
          category: "provenance",
          severity: "high",
          title: "AI-only entity ai.example",
          summary: "backed solely by AI",
          subject_kind: "entity",
          subject_id: "ai",
          subject_label: "ai.example",
          provenance: "agent",
          provenance_badge: "AI",
          remediation_hint: "Open Lineage",
          recommended_studio: "lineage",
        },
        {
          id: "topology:entity:orphan",
          category: "topology",
          severity: "medium",
          title: "Isolated entity orphan.example",
          summary: "0 relationships",
          subject_kind: "entity",
          subject_id: "orphan",
          subject_label: "orphan.example",
          provenance: "analyst",
          provenance_badge: "ANL",
          remediation_hint: "Open Graph",
          recommended_studio: "graph",
        },
      ],
    },
    dimensions: [
      {
        category: "provenance",
        score: 88,
        status: "pass",
        finding_count: 1,
        weight: 18,
      },
    ],
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

describe("healthState", () => {
  it("builds a TLP-aware query and clamps stale_days", () => {
    const state = createInitialHealthState("2024-01-02T00:00:00Z", "2024-01-03T00:00:00Z");
    state.staleDays = 12;
    state.severity = "high";
    state.category = "provenance";
    const query = toHealthStudioQuery(state, { markingCeiling: "tlp:green" });
    expect(query.marking_ceiling).toBe("tlp:green");
    expect(query.as_of).toBe("2024-01-02T00:00:00Z");
    expect(query.known_at).toBe("2024-01-03T00:00:00Z");
    expect(query.stale_days).toBe(12);
    expect(query.severity).toBe("high");
    expect(clampStaleDays(0)).toBe(1);
    expect(clampStaleDays(99999)).toBe(3650);
  });

  it("filters findings by severity, category, and search text", () => {
    const view = viewFixture();
    expect(
      filterHealthFindings(view.scorecard.findings, {
        severity: "high",
        category: "",
        search: "",
      }),
    ).toHaveLength(1);
    expect(
      filterHealthFindings(view.scorecard.findings, {
        severity: "",
        category: "topology",
        search: "orphan",
      })[0]?.subject_id,
    ).toBe("orphan");
  });

  it("exports deterministic JSON, CSV, and Markdown", () => {
    const view = viewFixture();
    expect(formatHealthJson(view)).toContain("investigation_id");
    expect(formatHealthCsv(view)).toContain("provenance:entity:ai");
    expect(formatHealthMarkdown(view)).toContain("Ontology health scorecard");
    expect(healthExportFilename("case/1", "md")).toBe("health-case_1.md");
    expect(formatPercent(0.256)).toBe("26%");
    expect(gaugeStrokeDash(50, 10).offset).toBeGreaterThan(0);
    expect(recommendedStudioView("evidence")).toBe("ontology");
  });
});
