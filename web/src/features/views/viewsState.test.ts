import { describe, expect, it } from "vitest";
import type { SavedViewStudioRow } from "../../api/types";
import {
  canSaveWorkspaceView,
  createInitialViewsState,
  filterStudioRows,
  formatViewsStudioCsv,
  looksLikeOql,
  previewMatchIds,
} from "./viewsState";

function row(partial: Partial<SavedViewStudioRow> & Pick<SavedViewStudioRow, "id" | "name">): SavedViewStudioRow {
  return {
    description: "",
    query: "kind = domain",
    kind: "oql",
    tags: ["oql"],
    created_at: "2026-01-01T00:00:00Z",
    updated_at: "2026-01-01T00:00:00Z",
    match_count: 1,
    sample_matches: [],
    provenance_mix: { COL: 1, EXT: 0, ANL: 0, AI: 0 },
    validation_status: "ok",
    exceeds_max_marking: false,
    ...partial,
  };
}

describe("viewsState", () => {
  it("filters and sorts library rows deterministically", () => {
    const rows = [
      row({ id: "2", name: "zeta", query: "kind = ip" }),
      row({ id: "1", name: "Alpha", kind: "graph_lens", query: "degree >= 0" }),
      row({ id: "3", name: "alpha", query: "kind = domain" }),
    ];
    const filtered = filterStudioRows(rows, "kind = domain", "oql");
    expect(filtered.map((item) => item.name)).toEqual(["alpha"]);
    const sorted = filterStudioRows(rows, "", "");
    expect(sorted.map((item) => item.name)).toEqual(["Alpha", "alpha", "zeta"]);
  });

  it("requires confirm plus name and query before save", () => {
    expect(canSaveWorkspaceView("domains", "kind = domain", false)).toBe(false);
    expect(canSaveWorkspaceView("", "kind = domain", true)).toBe(false);
    expect(canSaveWorkspaceView("domains", "kind = domain", true)).toBe(true);
    expect(looksLikeOql("")).toBe(false);
    expect(looksLikeOql("kind = domain")).toBe(true);
  });

  it("exports csv without leaking extra punctuation", () => {
    const csv = formatViewsStudioCsv([row({ id: "1", name: "domains, primary" })]);
    expect(csv).toContain("\"domains, primary\"");
    expect(createInitialViewsState("tlp:green").maxMarking).toBe("tlp:green");
    expect(previewMatchIds(null)).toEqual([]);
  });
});
