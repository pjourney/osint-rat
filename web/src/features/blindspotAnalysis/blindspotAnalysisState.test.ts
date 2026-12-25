import { describe, expect, it, vi } from "vitest";
import type { BlindSpotFinding, BlindSpotStudioView, CollectorCoverageCell } from "../../api/types";
import {
  blindSpotExportFilename,
  clampStaleDays,
  createInitialBlindSpotState,
  filterBlindSpots,
  formatBlindSpotCsv,
  formatBlindSpotJson,
  formatBlindSpotMarkdown,
  provenanceBadges,
  sortBlindSpots,
  sortCollectorMatrix,
  toBlindSpotStudioQuery,
} from "./blindspotAnalysisState";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>("../../api/client");
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

function findingFixture(
  partial: Partial<BlindSpotFinding> & Pick<BlindSpotFinding, "finding_id" | "severity" | "score">,
): BlindSpotFinding {
  return {
    category: "collector_gap",
    title: partial.finding_id,
    explanation: "gap",
    remediation: "collect",
    target_studio: "collectors",
    entity_ids: ["e1"],
    evidence_ids: ["s1"],
    provenance_mix: { collected: 1, external: 0, analyst: 0, analytical: 0, agent: 1 },
    ...partial,
  };
}

function viewFixture(): BlindSpotStudioView {
  return {
    investigation_id: "case-1",
    case_name: "Demo",
    effective_marking: "tlp:green",
    stale_days: 90,
    reference_time: "2024-01-20T00:00:00Z",
    categories: [],
    severities: [],
    limit: 100,
    resilience_score: 62,
    posture: "watch",
    category_scores: [
      { category: "single_source", score: 70, finding_count: 1 },
      { category: "ai_reliance", score: 55, finding_count: 1 },
      { category: "collector_gap", score: 40, finding_count: 1 },
      { category: "temporal_gap", score: 80, finding_count: 0 },
      { category: "graph_isolation", score: 75, finding_count: 1 },
      { category: "hypothesis_gap", score: 50, finding_count: 1 },
    ],
    findings_by_severity: { critical: 0, high: 2, medium: 2, low: 1 },
    findings_by_category: {
      single_source: 1,
      ai_reliance: 1,
      collector_gap: 1,
      temporal_gap: 0,
      graph_isolation: 1,
      hypothesis_gap: 1,
    },
    collector_matrix: [
      {
        entity_kind: "domain",
        collector: "http",
        eligible_entities: 1,
        covered_entities: 0,
        coverage_pct: 0,
      },
      {
        entity_kind: "domain",
        collector: "dns",
        eligible_entities: 1,
        covered_entities: 1,
        coverage_pct: 100,
      },
    ],
    blind_spots: [
      findingFixture({ finding_id: "b-low", severity: "low", score: 30, category: "temporal_gap" }),
      findingFixture({ finding_id: "b-high", severity: "high", score: 80, category: "ai_reliance" }),
      findingFixture({
        finding_id: "a-high",
        severity: "high",
        score: 80,
        category: "collector_gap",
      }),
    ],
    truncated: false,
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

describe("blindspotAnalysisState", () => {
  it("builds a deterministic query from UI state", () => {
    const state = createInitialBlindSpotState("tlp:green");
    state.staleDays = 14;
    state.categoryFilter = "collector_gap";
    state.severityFilter = "high";
    expect(
      toBlindSpotStudioQuery(state, { asOf: "2024-01-20T00:00:00Z", markingCeiling: "tlp:amber" }),
    ).toEqual({
      stale_days: 14,
      limit: 100,
      categories: "collector_gap",
      severities: "high",
      as_of: "2024-01-20T00:00:00Z",
      marking_ceiling: "tlp:green",
    });
  });

  it("clamps stale_days into the allowed range", () => {
    expect(clampStaleDays(0)).toBe(1);
    expect(clampStaleDays(4000)).toBe(3650);
    expect(clampStaleDays(Number.NaN)).toBe(90);
  });

  it("sorts findings by severity, score, then id", () => {
    const sorted = sortBlindSpots(viewFixture().blind_spots);
    expect(sorted.map((row) => row.finding_id)).toEqual(["a-high", "b-high", "b-low"]);
  });

  it("filters findings without mutating the source order contract", () => {
    const filtered = filterBlindSpots(viewFixture().blind_spots, {
      severityFilter: "high",
      categoryFilter: "collector_gap",
    });
    expect(filtered).toHaveLength(1);
    expect(filtered[0]?.finding_id).toBe("a-high");
  });

  it("sorts collector matrix cells deterministically", () => {
    const cells: CollectorCoverageCell[] = viewFixture().collector_matrix;
    expect(sortCollectorMatrix(cells).map((cell) => cell.collector)).toEqual(["dns", "http"]);
  });

  it("never relabels AI provenance badges as COL", () => {
    expect(
      provenanceBadges({ collected: 0, external: 0, analyst: 0, analytical: 0, agent: 2 }),
    ).toEqual(["AI"]);
  });

  it("exports JSON CSV and Markdown debriefs", () => {
    const view = viewFixture();
    expect(formatBlindSpotJson(view)).toContain("\"resilience_score\": 62");
    expect(formatBlindSpotCsv(view).split("\n")[0]).toContain("finding_id");
    expect(formatBlindSpotMarkdown(view)).toContain("Red-Team Blind-Spot Debrief");
    expect(blindSpotExportFilename("case 1", "md")).toBe("blindspot-analysis-case_1.md");
  });
});
