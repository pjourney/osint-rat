import { describe, expect, it } from "vitest";
import type { CorroborationRiskRow, LineageDag, LineageStudioView } from "../../api/types";
import {
  bezierPath,
  filterVulnerabilityRows,
  formatLineageCsv,
  formatLineageJson,
  highlightLineageChain,
  layoutLineageDag,
  lineageExportFilename,
} from "./lineageState";

function dagFixture(): LineageDag {
  return {
    nodes: [
      {
        id: "src:dns",
        layer: 0,
        kind: "source",
        label: "dns",
        provenance: "collected",
        marking: "tlp:clear",
      },
      {
        id: "ev:1",
        layer: 1,
        kind: "evidence",
        label: "DNS lookup",
        provenance: "collected",
        marking: "tlp:clear",
      },
      {
        id: "ent:a",
        layer: 2,
        kind: "claim",
        label: "solo.example",
        provenance: "collected",
        marking: "tlp:clear",
        corroboration_grade: "single_source",
        distinct_source_count: 1,
        target_id: "a",
      },
    ],
    edges: [
      { from_id: "src:dns", to_id: "ev:1", kind: "source_evidence" },
      { from_id: "ev:1", to_id: "ent:a", kind: "evidence_claim" },
    ],
  };
}

function riskRow(
  partial: Partial<CorroborationRiskRow> & Pick<CorroborationRiskRow, "target_id" | "label">,
): CorroborationRiskRow {
  return {
    target_kind: "entity",
    provenance: "collected",
    marking: "tlp:clear",
    corroboration_grade: "unverified",
    distinct_source_count: 0,
    evidence_count: 0,
    has_ai_provenance: false,
    recommendation: "Attach collected evidence before publishing the assessment",
    ...partial,
  };
}

describe("lineageState", () => {
  it("lays out a deterministic 3-column DAG", () => {
    const laidOut = layoutLineageDag(dagFixture());
    expect(laidOut.map((node) => [node.id, node.x, node.y])).toEqual([
      ["src:dns", 96, 36],
      ["ev:1", 340, 36],
      ["ent:a", 584, 36],
    ]);
  });

  it("highlights the upstream and downstream chain", () => {
    const highlight = highlightLineageChain(dagFixture(), "ev:1");
    expect([...highlight.nodeIds].sort()).toEqual(["ent:a", "ev:1", "src:dns"]);
    expect(highlight.edgeKeys.has("src:dns->ev:1")).toBe(true);
    expect(highlight.edgeKeys.has("ev:1->ent:a")).toBe(true);
  });

  it("filters vulnerability rows by risk and search", () => {
    const rows = [
      riskRow({ target_id: "2", label: "pair.example", corroboration_grade: "corroborated" }),
      riskRow({
        target_id: "3",
        label: "ghost.example",
        corroboration_grade: "ai_only",
        has_ai_provenance: true,
        recommendation: "AI-only inference — verify against collected evidence before release",
      }),
      riskRow({ target_id: "1", label: "solo.example", corroboration_grade: "single_source" }),
    ];
    expect(filterVulnerabilityRows(rows, "ai_only", "").map((row) => row.label)).toEqual([
      "ghost.example",
    ]);
    expect(filterVulnerabilityRows(rows, "all", "solo").map((row) => row.label)).toEqual([
      "solo.example",
    ]);
    expect(filterVulnerabilityRows(rows, "all", "").map((row) => row.corroboration_grade)).toEqual([
      "ai_only",
      "single_source",
      "corroborated",
    ]);
  });

  it("exports deterministic JSON and CSV without remote URLs", () => {
    const studio = {
      case_id: "case-1",
      case_name: "Lineage",
      effective_marking: "tlp:clear",
      kpis: {
        source_count: 1,
        evidence_count: 1,
        entity_count: 1,
        link_count: 0,
        corroborated_count: 0,
        single_source_count: 1,
        ai_only_count: 0,
        unverified_count: 0,
        provenance_mix: { collected: 1, extracted: 0, analyst: 0, ai: 0 },
      },
      dag: dagFixture(),
      admiralty_matrix: [],
      unrated_evidence_count: 1,
      source_profiles: [],
      vulnerabilities: [
        riskRow({ target_id: "1", label: "solo.example", corroboration_grade: "single_source" }),
      ],
      passive_only: true,
      zero_writeback: true,
      tlp_enforced: true,
    } as LineageStudioView;
    const json = formatLineageJson(studio);
    const csv = formatLineageCsv(studio.vulnerabilities);
    expect(json).toContain("solo.example");
    expect(csv).toContain("single_source");
    expect(json.includes("http://") || json.includes("https://")).toBe(false);
    expect(csv.includes("http://") || csv.includes("https://")).toBe(false);
    expect(lineageExportFilename("case/1", "csv")).toBe("lineage-studio-case_1.csv");
    expect(bezierPath(10, 20, 40, 50)).toContain("C");
  });
});
