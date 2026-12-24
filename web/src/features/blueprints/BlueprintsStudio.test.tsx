import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { BlueprintApplyReport, BlueprintStudioView } from "../../api/types";
import { BlueprintsStudio } from "./BlueprintsStudio";

const studioView: BlueprintStudioView = {
  passive_only: true,
  no_active_collectors: true,
  no_ai_writeback: true,
  investigation_id: "case-1",
  max_marking: "tlp:green",
  blueprints: [
    {
      id: "infrastructure-attribution",
      title: "Infrastructure Attribution & Hosting Pivot",
      category: "infrastructure",
      summary: "Passive hosting pivots.",
      recommended_collectors: ["dns", "rdap"],
      schema_objects: [{ kind: "schema_object", slug: "domain", title: "domain", presence: "new" }],
      schema_links: [],
      watchlists: [],
      views: [],
      hypotheses: [],
      component_count: 1,
      new_count: 1,
      already_present_count: 0,
    },
  ],
};

const dryRun: BlueprintApplyReport = {
  blueprint_id: "infrastructure-attribution",
  dry_run: true,
  passive_only: true,
  no_active_collectors: true,
  no_ai_writeback: true,
  include_schemas: true,
  include_watchlists: true,
  include_views: true,
  include_hypotheses: true,
  would_create: [{ kind: "schema_object", slug: "domain", title: "domain" }],
  would_skip: [],
  created: [],
  skipped: [],
  created_count: 0,
  skipped_count: 0,
  would_create_count: 1,
  would_skip_count: 0,
};

describe("BlueprintsStudio", () => {
  it("loads the gallery, dry-runs, and applies after confirm", async () => {
    const user = userEvent.setup();
    const client = {
      getBlueprintStudio: vi.fn().mockResolvedValue(studioView),
      applyBlueprint: vi
        .fn()
        .mockResolvedValueOnce(dryRun)
        .mockResolvedValueOnce({
          ...dryRun,
          dry_run: false,
          created: dryRun.would_create,
          created_count: 1,
          would_create: [],
          would_create_count: 0,
        }),
    } as unknown as ApiClient;

    render(<BlueprintsStudio client={client} caseId="case-1" caseMarking="tlp:green" />);
    await waitFor(() => {
      expect(screen.getByTestId("blueprint-card-infrastructure-attribution")).toBeTruthy();
    });
    expect(screen.getByTestId("blueprints-passive-badge").textContent).toContain("Passive only");
    expect(screen.getByText("1 new · 0 already present")).toBeTruthy();

    await user.click(screen.getByTestId("blueprints-dry-run"));
    await waitFor(() => {
      expect(screen.getByTestId("blueprints-summary").textContent).toContain("1 would create");
    });
    expect(screen.getByTestId("blueprints-apply")).toBeDisabled();
    await user.click(screen.getByTestId("blueprints-confirm"));
    expect(screen.getByTestId("blueprints-apply")).not.toBeDisabled();
    await user.click(screen.getByTestId("blueprints-apply"));
    await waitFor(() => {
      expect(screen.getByText("Open Schemas")).toBeTruthy();
    });
    expect(client.applyBlueprint).toHaveBeenNthCalledWith(
      1,
      "case-1",
      expect.objectContaining({ dry_run: true, blueprint_id: "infrastructure-attribution" }),
    );
  });
});
