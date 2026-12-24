import { describe, expect, it } from "vitest";
import type { BlueprintApplyReport, BlueprintStudioCard, BlueprintStudioView } from "../../api/types";
import {
  applySummary,
  canApplyBlueprint,
  createInitialBlueprintUiState,
  diffCountLabel,
  formatBlueprintCatalogJson,
  selectedBlueprint,
  sortBlueprintCards,
  visibleBlueprintItems,
} from "./blueprintState";

const card = (id: string, extras: Partial<BlueprintStudioCard> = {}): BlueprintStudioCard => ({
  id,
  title: id,
  category: "infrastructure",
  summary: "summary",
  recommended_collectors: ["dns"],
  schema_objects: [{ kind: "schema_object", slug: "domain", title: "domain", presence: "new" }],
  schema_links: [{ kind: "schema_link", slug: "resolves_to", title: "resolves_to", presence: "new" }],
  watchlists: [{ kind: "watchlist", slug: "infra-domains", title: "infra domains present", presence: "already_present" }],
  views: [{ kind: "saved_view", slug: "infra-domains", title: "infra-domains", presence: "new" }],
  hypotheses: [{ kind: "hypothesis", slug: "infra-shared-hosting", title: "Observed domains share a hosting operator", presence: "new" }],
  component_count: 5,
  new_count: 4,
  already_present_count: 1,
  ...extras,
});

const view: BlueprintStudioView = {
  passive_only: true,
  no_active_collectors: true,
  no_ai_writeback: true,
  blueprints: [card("threat-actor-tracking"), card("infrastructure-attribution")],
};

describe("blueprintState", () => {
  it("sorts cards and selects the first or requested blueprint", () => {
    expect(sortBlueprintCards(view.blueprints).map((item) => item.id)).toEqual([
      "infrastructure-attribution",
      "threat-actor-tracking",
    ]);
    expect(selectedBlueprint(view, null)?.id).toBe("infrastructure-attribution");
    expect(selectedBlueprint(view, "threat-actor-tracking")?.id).toBe("threat-actor-tracking");
  });

  it("formats live diff counts and filters toggled components", () => {
    const selected = card("infrastructure-attribution");
    expect(diffCountLabel(selected)).toBe("4 new · 1 already present");
    const toggles = createInitialBlueprintUiState("tlp:green").toggles;
    expect(visibleBlueprintItems(selected, { ...toggles, includeWatchlists: false })).toHaveLength(4);
  });

  it("requires a dry-run preview and explicit confirm before apply", () => {
    const preview: BlueprintApplyReport = {
      blueprint_id: "infrastructure-attribution",
      dry_run: true,
      passive_only: true,
      no_active_collectors: true,
      no_ai_writeback: true,
      include_schemas: true,
      include_watchlists: true,
      include_views: true,
      include_hypotheses: true,
      would_create: [],
      would_skip: [],
      created: [],
      skipped: [],
      created_count: 0,
      skipped_count: 0,
      would_create_count: 4,
      would_skip_count: 1,
    };
    expect(applySummary(preview)).toBe("4 would create · 1 would skip");
    expect(canApplyBlueprint(preview, false)).toBe(false);
    expect(canApplyBlueprint(preview, true)).toBe(true);
    expect(formatBlueprintCatalogJson(view)).toContain("infrastructure-attribution");
  });
});
