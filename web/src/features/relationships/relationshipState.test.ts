import { describe, expect, it } from "vitest";
import type { RelationshipStudioView } from "../../api/types";
import {
  clampLimit,
  clampSearch,
  corroborationRate,
  createInitialRelationshipState,
  formatPercent,
  formatRelationshipCsv,
  formatRelationshipJson,
  heatmapIntensity,
  relationshipExportFilename,
  sortRelationshipRows,
  toRelationshipStudioQuery,
  toggleHeatmapCell,
} from "./relationshipState";

function viewFixture(): RelationshipStudioView {
  return {
    investigation_id: "case-1",
    marking_ceiling: "tlp:green",
    total_visible_relationships: 2,
    filtered_count: 2,
    truncated: false,
    summary: {
      total_relationships: 2,
      corroborated_count: 1,
      uncorroborated_count: 1,
      ai_only_count: 1,
      reciprocal_pair_count: 1,
      average_confidence: 0.75,
      by_kind: [{ kind: "resolves_to", count: 1 }],
      by_provenance: [{ provenance: "collected", badge: "COL", count: 1 }],
    },
    adjacency_matrix: {
      kinds: ["domain", "ip"],
      cells: [
        {
          source_kind: "domain",
          target_kind: "ip",
          count: 1,
          corroborated_count: 1,
          ai_only_count: 0,
          avg_confidence: 0.75,
        },
      ],
    },
    relationships: [
      {
        id: "rel-1",
        kind: "resolves_to",
        source_id: "e1",
        source_label: "hub.example",
        source_kind: "domain",
        target_id: "e2",
        target_label: "192.0.2.10",
        target_kind: "ip",
        provenance: "collected",
        provenance_badge: "COL",
        confidence: 0.75,
        marking: "tlp:green",
        created_at: "2024-01-02T00:00:00Z",
        corroborating_evidence_count: 1,
        has_reciprocal: true,
        risk_flags: [],
        rationale: "collected dns",
      },
      {
        id: "rel-2",
        kind: "alias_of",
        source_id: "e1",
        source_label: "hub.example",
        source_kind: "domain",
        target_id: "e3",
        target_label: "ai-only.example",
        target_kind: "domain",
        provenance: "agent",
        provenance_badge: "AI",
        confidence: 0.75,
        marking: "tlp:green",
        created_at: "2024-01-02T00:00:00Z",
        corroborating_evidence_count: 0,
        has_reciprocal: false,
        risk_flags: ["ai_only", "uncorroborated", "high_conf_uncorroborated"],
        rationale: "ai inference",
      },
    ],
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

describe("relationshipState", () => {
  it("builds a TLP-aware query and clamps search and limit", () => {
    const state = createInitialRelationshipState("2024-01-02T00:00:00Z", "2024-01-03T00:00:00Z");
    state.search = "hub";
    state.kind = "resolves_to";
    state.provenance = "AI";
    state.risk = "ai_only";
    state.uncorroboratedOnly = true;
    state.minConfidence = "0.75";
    const query = toRelationshipStudioQuery(state, { markingCeiling: "tlp:green" });
    expect(query.marking_ceiling).toBe("tlp:green");
    expect(query.as_of).toBe("2024-01-02T00:00:00Z");
    expect(query.known_at).toBe("2024-01-03T00:00:00Z");
    expect(query.q).toBe("hub");
    expect(query.provenance).toBe("ai");
    expect(query.risk).toBe("ai_only");
    expect(query.uncorroborated_only).toBe(true);
    expect(clampLimit(0)).toBe(1);
    expect(clampLimit(900)).toBe(500);
    expect(clampSearch("x".repeat(240)).length).toBe(200);
  });

  it("toggles heatmap cell filters and sorts rows", () => {
    const state = createInitialRelationshipState();
    const selected = toggleHeatmapCell(state, "domain", "ip");
    expect(selected.sourceKind).toBe("domain");
    expect(selected.targetKind).toBe("ip");
    expect(toggleHeatmapCell(selected, "domain", "ip").sourceKind).toBe("");
    const view = viewFixture();
    const sorted = sortRelationshipRows(view.relationships, "corroboration", "desc");
    expect(sorted[0]?.id).toBe("rel-1");
    expect(corroborationRate(view)).toBe(0.5);
    expect(formatPercent(0.5)).toBe("50%");
    expect(heatmapIntensity(2, 4)).toBe(0.5);
  });

  it("exports deterministic JSON and CSV of filtered rows", () => {
    const view = viewFixture();
    expect(formatRelationshipJson(view)).toContain("resolves_to");
    expect(formatRelationshipCsv(view)).toContain("hub.example");
    expect(relationshipExportFilename("case/1", "csv")).toBe("relationships-case_1.csv");
  });
});
