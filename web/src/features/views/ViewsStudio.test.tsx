import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { ViewsStudioPreview, ViewsStudioView } from "../../api/types";
import { ViewsStudio } from "./ViewsStudio";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>("../../api/client");
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

function studioFixture(): ViewsStudioView {
  return {
    investigation_id: "case-1",
    max_marking: "tlp:clear",
    kpis: {
      total_saved_views: 1,
      oql_query_views: 1,
      graph_lens_views: 0,
      total_evaluated_matches: 1,
      views_with_errors: 0,
      views_with_warnings: 0,
      tlp_redacted_views: 1,
      tlp_redacted_entities: 1,
      tlp_redaction_total: 1,
    },
    views: [
      {
        id: "view-1",
        name: "domains",
        description: "all domains",
        query: "kind = domain",
        kind: "oql",
        tags: ["oql"],
        created_at: "2026-01-01T00:00:00Z",
        updated_at: "2026-01-02T00:00:00Z",
        match_count: 1,
        sample_matches: [
          {
            entity_id: "ent-1",
            label: "clear.example",
            kind: "domain",
            provenance: "COL",
          },
        ],
        provenance_mix: { COL: 1, EXT: 0, ANL: 0, AI: 0 },
        validation_status: "ok",
        exceeds_max_marking: false,
      },
    ],
    redaction_counts: { entities: 1, relationships: 0, sources: 0, findings: 0 },
    safety: { passive_only: true, zero_writeback: true, tlp_enforced: true },
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

function previewFixture(): ViewsStudioPreview {
  return {
    view: {
      id: "view-1",
      investigation_id: "case-1",
      name: "domains",
      query: "kind = domain",
      created_at: "2026-01-01T00:00:00Z",
      updated_at: "2026-01-02T00:00:00Z",
    },
    kind: "oql",
    matches: [
      {
        entity_id: "ent-1",
        reference: "E-1",
        kind: "domain",
        value: "clear.example",
        label: "clear.example",
        degree: 1,
        provenance: "COL",
        marking: "tlp:clear",
        admiralty: "B2",
        created_at: "2026-01-01T00:00:00Z",
      },
    ],
    relationships: [],
    match_count: 1,
    provenance_mix: { COL: 1, EXT: 0, ANL: 0, AI: 0 },
    validation_status: "ok",
    redaction_counts: { entities: 1, relationships: 0 },
    exceeds_max_marking: false,
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

function createClient(): ApiClient {
  return {
    getViewsStudio: vi.fn(async () => studioFixture()),
    previewView: vi.fn(async () => previewFixture()),
    saveView: vi.fn(async () => previewFixture().view),
    updateView: vi.fn(async () => previewFixture().view),
    deleteView: vi.fn(async () => previewFixture().view),
  } as unknown as ApiClient;
}

describe("ViewsStudio", () => {
  it("loads the library, previews matches, and confirm-gates delete", async () => {
    const user = userEvent.setup();
    const client = createClient();
    const onSelectEntity = vi.fn();
    const onOpenInGraph = vi.fn();
    const onOpenInOql = vi.fn();
    render(
      <ViewsStudio
        client={client}
        caseId="case-1"
        caseMarking="tlp:clear"
        onSelectEntity={onSelectEntity}
        onOpenInGraph={onOpenInGraph}
        onOpenInOql={onOpenInOql}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("kpi-views")).toHaveTextContent("1");
    });
    expect(screen.getByText("domains")).toBeInTheDocument();
    expect(screen.queryByText("red.example")).not.toBeInTheDocument();
    await user.click(screen.getByTestId("views-preview-view-1"));
    await waitFor(() => {
      expect(screen.getByTestId("views-match-ent-1")).toBeInTheDocument();
    });
    await user.click(screen.getByText("clear.example"));
    expect(onSelectEntity).toHaveBeenCalledWith("ent-1");
    await user.click(screen.getByTestId("views-tab-library"));
    await user.click(screen.getByTestId("views-delete-view-1"));
    expect(client.deleteView).not.toHaveBeenCalled();
    await user.click(screen.getByTestId("views-delete-view-1"));
    await waitFor(() => {
      expect(client.deleteView).toHaveBeenCalledWith("case-1", "domains");
    });
  });
});
