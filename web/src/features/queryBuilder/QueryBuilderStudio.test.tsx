import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { VisualQueryResultView } from "../../api/types";
import { QueryBuilderStudio } from "./QueryBuilderStudio";
import { clearQueryBuilderSession } from "./queryBuilderState";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>("../../api/client");
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

function resultFixture(): VisualQueryResultView {
  return {
    case_id: "case-1",
    case_name: "Query Case",
    effective_marking: "tlp:green",
    target: "entities",
    compiled_oql: "kind = domain ORDER BY label ASC LIMIT 100",
    total_before_filter: 2,
    matched_count: 1,
    truncated: false,
    facets: {
      by_kind: [{ key: "domain", label: "domain", count: 1 }],
      by_provenance: [
        { key: "COL", label: "COL", count: 1 },
        { key: "EXT", label: "EXT", count: 0 },
        { key: "ANL", label: "ANL", count: 0 },
        { key: "AI", label: "AI", count: 0 },
      ],
      by_marking: [{ key: "tlp:clear", label: "TLP:CLEAR", count: 1 }],
      by_confidence_band: [
        { key: "high", label: "high (>=0.8)", count: 0 },
        { key: "medium", label: "medium (0.5-0.79)", count: 0 },
        { key: "low", label: "low (<0.5)", count: 0 },
        { key: "unrated", label: "unrated", count: 1 },
      ],
      top_predicates: [{ key: "resolves_to", label: "resolves_to", count: 1 }],
    },
    rows: [
      {
        id: "ent-1",
        target: "entities",
        kind: "domain",
        label: "clear.example",
        sublabel: "clear.example",
        provenance: "COL",
        marking: "tlp:clear",
        confidence: null,
        degree: 1,
        created_at: "2026-01-01T00:00:00Z",
      },
    ],
  };
}

function createClient(): ApiClient {
  return {
    runVisualQuery: vi.fn(async () => resultFixture()),
    saveView: vi.fn(async () => ({
      id: "view-1",
      investigation_id: "case-1",
      name: "domains",
      query: "kind = domain ORDER BY label ASC LIMIT 100",
      created_at: "2026-01-01T00:00:00Z",
      updated_at: "2026-01-01T00:00:00Z",
    })),
  } as unknown as ApiClient;
}

describe("QueryBuilderStudio", () => {
  beforeEach(() => {
    clearQueryBuilderSession();
  });

  it("loads compiled OQL, facets, and matched rows", async () => {
    const user = userEvent.setup();
    const client = createClient();
    const onSelectEntity = vi.fn();
    const onOpenInGraph = vi.fn();
    const onOpenInOql = vi.fn();
    render(
      <QueryBuilderStudio
        client={client}
        caseId="case-1"
        caseMarking="tlp:green"
        selectedEntityId={null}
        onSelectEntity={onSelectEntity}
        onOpenInGraph={onOpenInGraph}
        onOpenInOql={onOpenInOql}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("qb-compiled-oql")).toHaveTextContent("kind = domain");
    });
    expect(screen.getByTestId("qb-kpi-matched")).toHaveTextContent("1");
    expect(screen.getByTestId("qb-facet-kind-domain")).toBeInTheDocument();
    await user.click(screen.getByTestId("qb-row-ent-1"));
    expect(onSelectEntity).toHaveBeenCalledWith("ent-1");
    await user.click(screen.getByTestId("qb-open-oql"));
    expect(onOpenInOql).toHaveBeenCalledWith("kind = domain ORDER BY label ASC LIMIT 100");
    await user.click(screen.getByTestId("qb-kind-domain"));
    await waitFor(() => {
      expect(client.runVisualQuery).toHaveBeenCalled();
    });
    await user.click(screen.getByTestId("qb-recipe-ai-claims"));
    await user.click(screen.getByTestId("qb-save-view"));
    expect(screen.getByTestId("qb-save-confirm")).toBeInTheDocument();
    await user.type(screen.getByTestId("qb-save-name"), "domains");
    await user.click(screen.getByTestId("qb-save-confirm-btn"));
    await waitFor(() => {
      expect(client.saveView).toHaveBeenCalled();
    });
  });
});
