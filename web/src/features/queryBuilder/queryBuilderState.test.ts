import { describe, expect, it } from "vitest";
import type { VisualQueryResultView } from "../../api/types";
import {
  QUERY_BUILDER_RECIPES,
  applyQueryBuilderRecipe,
  canSaveCompiledView,
  clearQueryBuilderSession,
  createInitialQueryBuilderState,
  loadQueryBuilderSession,
  saveQueryBuilderSession,
  formatQueryBuilderCsv,
  formatQueryBuilderJson,
  resetQueryBuilderFilters,
  sortQueryBuilderRows,
  toVisualQuerySpec,
  toggleFacetFilter,
  toggleListValue,
} from "./queryBuilderState";

function resultFixture(): VisualQueryResultView {
  return {
    case_id: "case-12345678",
    case_name: "Demo",
    effective_marking: "tlp:green",
    target: "entities",
    compiled_oql: "kind = domain ORDER BY label ASC LIMIT 100",
    total_before_filter: 2,
    matched_count: 2,
    truncated: false,
    facets: {
      by_kind: [{ key: "domain", label: "domain", count: 2 }],
      by_provenance: [
        { key: "COL", label: "COL", count: 2 },
        { key: "EXT", label: "EXT", count: 0 },
        { key: "ANL", label: "ANL", count: 0 },
        { key: "AI", label: "AI", count: 0 },
      ],
      by_marking: [{ key: "tlp:clear", label: "TLP:CLEAR", count: 2 }],
      by_confidence_band: [
        { key: "high", label: "high (>=0.8)", count: 0 },
        { key: "medium", label: "medium (0.5-0.79)", count: 0 },
        { key: "low", label: "low (<0.5)", count: 0 },
        { key: "unrated", label: "unrated", count: 2 },
      ],
      top_predicates: [{ key: "resolves_to", label: "resolves_to", count: 1 }],
    },
    rows: [
      {
        id: "b",
        target: "entities",
        kind: "domain",
        label: "zeta.example",
        sublabel: "zeta.example",
        provenance: "COL",
        marking: "tlp:clear",
        confidence: null,
        degree: 1,
        created_at: "2026-01-02T00:00:00Z",
      },
      {
        id: "a",
        target: "entities",
        kind: "domain",
        label: "alpha.example",
        sublabel: "alpha.example",
        provenance: "COL",
        marking: "tlp:clear",
        confidence: null,
        degree: 2,
        created_at: "2026-01-01T00:00:00Z",
      },
    ],
  };
}

describe("queryBuilderState", () => {
  it("toggles chips and resets filters", () => {
    const initial = createInitialQueryBuilderState();
    expect(toggleListValue(initial.kinds, "domain")).toEqual(["domain"]);
    const withKind = { ...initial, kinds: ["domain"] };
    expect(toggleListValue(withKind.kinds, "domain")).toEqual([]);
    const reset = resetQueryBuilderFilters({ ...withKind, valueContains: "ex" });
    expect(reset.kinds).toEqual([]);
    expect(reset.valueContains).toBe("");
  });

  it("applies starter recipes deterministically", () => {
    const initial = createInitialQueryBuilderState();
    const collected = applyQueryBuilderRecipe(initial, "high-confidence-collected");
    expect(collected.target).toBe("entities");
    expect(collected.provenances).toEqual(["collected"]);
    expect(collected.minConfidence).toBe(0.8);
    const ai = applyQueryBuilderRecipe(initial, "ai-claims");
    expect(ai.target).toBe("evidence");
    expect(ai.kinds).toEqual(["finding"]);
    expect(QUERY_BUILDER_RECIPES).toHaveLength(4);
  });

  it("builds a visual query spec from UI state and global context", () => {
    const state = {
      ...createInitialQueryBuilderState(),
      kinds: ["ip", "domain"],
      provenances: ["collected" as const],
      valueContains: "  example  ",
      minConfidence: 0.5,
    };
    const spec = toVisualQuerySpec(state, {
      maxMarking: "tlp:green",
      asOf: "2026-01-01T00:00:00Z",
      knownAt: "2026-01-02T00:00:00Z",
    });
    expect(spec.kinds).toEqual(["domain", "ip"]);
    expect(spec.value_contains).toBe("example");
    expect(spec.min_confidence).toBe(0.5);
    expect(spec.max_marking).toBe("tlp:green");
    expect(spec.as_of).toBe("2026-01-01T00:00:00Z");
  });

  it("toggles facet bars onto the matching filters", () => {
    const initial = createInitialQueryBuilderState();
    const byKind = toggleFacetFilter(initial, "kind", "domain");
    expect(byKind.kinds).toEqual(["domain"]);
    const byProv = toggleFacetFilter(initial, "provenance", "COL");
    expect(byProv.provenances).toEqual(["collected"]);
    const byPred = toggleFacetFilter(initial, "predicate", "resolves_to");
    expect(byPred.predicate).toBe("resolves_to");
  });

  it("sorts rows and exports JSON/CSV offline", () => {
    const view = resultFixture();
    const sorted = sortQueryBuilderRows(view.rows, "label", "asc");
    expect(sorted.map((row) => row.label)).toEqual(["alpha.example", "zeta.example"]);
    expect(formatQueryBuilderJson(view)).toContain("compiled_oql");
    expect(formatQueryBuilderCsv(view).split("\n")[0]).toContain("id,target,kind");
    expect(canSaveCompiledView("Domains", view.compiled_oql, true)).toBe(true);
    expect(canSaveCompiledView("Domains", view.compiled_oql, false)).toBe(false);
  });

  it("keeps in-memory studio filters per case without browser storage", () => {
    clearQueryBuilderSession();
    const initial = createInitialQueryBuilderState();
    saveQueryBuilderSession("case-a", { ...initial, kinds: ["domain"], provenances: ["collected"] });
    expect(loadQueryBuilderSession("case-a").kinds).toEqual(["domain"]);
    expect(loadQueryBuilderSession("case-b").kinds).toEqual([]);
    clearQueryBuilderSession("case-a");
    expect(loadQueryBuilderSession("case-a").kinds).toEqual([]);
  });
});
