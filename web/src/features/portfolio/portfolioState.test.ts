import { describe, expect, it } from "vitest";
import type { PortfolioCaseRow, PortfolioMatrixView } from "../../api/types";
import {
  DEFAULT_PORTFOLIO_FILTERS,
  filterPortfolioCases,
  overlapLookup,
  portfolioExportCsv,
  portfolioExportJson,
  preparePortfolioCases,
  sortPortfolioCases,
} from "./portfolioState";

function row(
  overrides: Partial<PortfolioCaseRow> & Pick<PortfolioCaseRow, "case_id" | "case_name">,
): PortfolioCaseRow {
  return {
    marking: "tlp:green",
    updated_at: "2024-01-01T00:00:00Z",
    entities: 0,
    links: 0,
    evidence: 0,
    hypotheses: 0,
    pending_proposals: 0,
    active_alerts: 0,
    resolution_candidates: 0,
    provenance_mix: { collected: 0, extracted: 0, analyst: 0, ai: 0 },
    audit_chain_ok: true,
    audit_entry_count: 0,
    pressure_score: 0,
    pressure_band: "nominal",
    ...overrides,
  };
}

describe("filterPortfolioCases", () => {
  const cases = [
    row({ case_id: "a", case_name: "Alpha", pressure_band: "critical", audit_chain_ok: false }),
    row({ case_id: "b", case_name: "Bravo", pressure_band: "elevated" }),
    row({ case_id: "c", case_name: "Charlie", pressure_band: "nominal" }),
  ];

  it("filters by search, pressure band, and broken audit", () => {
    expect(
      filterPortfolioCases(cases, { ...DEFAULT_PORTFOLIO_FILTERS, search: "alp" }).map(
        (item) => item.case_id,
      ),
    ).toEqual(["a"]);
    expect(
      filterPortfolioCases(cases, { ...DEFAULT_PORTFOLIO_FILTERS, pressure: "elevated" }).map(
        (item) => item.case_id,
      ),
    ).toEqual(["b"]);
    expect(
      filterPortfolioCases(cases, { ...DEFAULT_PORTFOLIO_FILTERS, audit: "broken" }).map(
        (item) => item.case_id,
      ),
    ).toEqual(["a"]);
  });
});

describe("sortPortfolioCases", () => {
  it("sorts by risk, entities, and name deterministically", () => {
    const cases = [
      row({ case_id: "b", case_name: "Bravo", pressure_score: 4, entities: 9 }),
      row({ case_id: "a", case_name: "Alpha", pressure_score: 12, entities: 2 }),
    ];
    expect(sortPortfolioCases(cases, "risk").map((item) => item.case_id)).toEqual(["a", "b"]);
    expect(sortPortfolioCases(cases, "entities").map((item) => item.case_id)).toEqual(["b", "a"]);
    expect(sortPortfolioCases(cases, "name").map((item) => item.case_id)).toEqual(["a", "b"]);
  });
});

describe("portfolio export helpers", () => {
  it("emits JSON and CSV for the filtered case list", () => {
    const view: PortfolioMatrixView = {
      effective_marking: "tlp:green",
      redacted_case_count: 1,
      totals: {
        visible_cases: 1,
        total_entities: 2,
        total_links: 1,
        total_evidence: 1,
        total_pending_proposals: 0,
        total_active_alerts: 0,
        total_resolution_candidates: 0,
        shared_entity_bridges: 0,
        audit_chains_valid: 1,
        audit_chains_broken: 0,
      },
      tlp_distribution: [{ marking: "tlp:green", case_count: 1, entity_count: 2 }],
      cases: [row({ case_id: "a", case_name: "Alpha, One", entities: 2 })],
      overlap_matrix: [],
      shared_hotspots: [],
    };
    const prepared = preparePortfolioCases(view, DEFAULT_PORTFOLIO_FILTERS, "name");
    expect(portfolioExportJson(view, prepared)).toContain("Alpha, One");
    expect(portfolioExportCsv(prepared)).toContain('"Alpha, One"');
    expect(overlapLookup([{ case_a_id: "a", case_b_id: "b", shared_entity_count: 1, jaccard_score: 0.5, top_shared_kinds: ["domain"] }]).get("a::b")?.shared_entity_count).toBe(1);
  });
});
