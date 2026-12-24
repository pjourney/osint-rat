import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { Entity, OqlMatch, SavedView } from "../../api/types";
import {
  GRAPH_LENS_OQL_PLACEHOLDER,
  createEmptyGraphLensSnapshot,
  encodeLensDescription,
} from "../graph/lensState";
import { OqlStudio } from "./OqlStudio";

const entities: Entity[] = [
  {
    id: "e1",
    investigation_id: "c1",
    seq: 1,
    kind: "domain",
    value: "example.com",
    label: "Example",
    notes: "",
    provenance: "collected",
    fields: [
      ["marking", "tlp:green"],
      ["admiralty", "B2"],
    ],
    source_ids: [],
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
  },
];

const matches: OqlMatch[] = [
  {
    entity_id: "e1",
    kind: "domain",
    value: "example.com",
    label: "Example",
    degree: 3,
    created_at: "2024-01-01T00:00:00Z",
  },
];

const views: SavedView[] = [
  {
    id: "v1",
    investigation_id: "c1",
    name: "domains",
    query: "kind = domain LIMIT 25",
    description: "Domain sweep",
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
  },
  {
    id: "v2",
    investigation_id: "c1",
    name: "graph-lens",
    query: GRAPH_LENS_OQL_PLACEHOLDER,
    description: encodeLensDescription(createEmptyGraphLensSnapshot()),
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
  },
];

function createClient(overrides: Partial<ApiClient> = {}): ApiClient {
  return {
    listViews: vi.fn(async () => ({ views })),
    evaluateOql: vi.fn(async () => ({ matches })),
    saveView: vi.fn(async () => views[0]!),
    runView: vi.fn(async () => ({ view: views[0]!, matches })),
    deleteView: vi.fn(async () => views[0]!),
    ...overrides,
  } as unknown as ApiClient;
}

describe("OqlStudio", () => {
  it("runs queries, shows provenance/TLP/admiralty, and manages analyst saved views", async () => {
    const user = userEvent.setup();
    const onSelectEntity = vi.fn();
    const onHighlightInGraph = vi.fn();
    const evaluateOql = vi.fn(async () => ({ matches }));
    const saveView = vi.fn(async () => views[0]!);
    const deleteView = vi.fn(async () => views[0]!);
    const client = createClient({ evaluateOql, saveView, deleteView });

    render(
      <OqlStudio
        client={client}
        caseId="c1"
        entities={entities}
        onSelectEntity={onSelectEntity}
        onHighlightInGraph={onHighlightInGraph}
        onOpenInGraph={vi.fn()}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId("oql-view-domains")).toBeInTheDocument();
    });
    expect(screen.queryByTestId("oql-view-graph-lens")).not.toBeInTheDocument();
    expect(screen.getByTestId("oql-telemetry-views")).toHaveTextContent("1");

    await user.click(screen.getByTestId("oql-run"));
    await waitFor(() => {
      expect(screen.getByTestId("oql-match-e1")).toBeInTheDocument();
    });
    expect(evaluateOql).toHaveBeenCalledWith(
      "c1",
      expect.objectContaining({ query: expect.any(String) }),
    );
    expect(screen.getByTestId("provenance-badge")).toHaveAttribute("data-badge", "COL");
    expect(screen.getByTestId("marking-pill")).toHaveTextContent("TLP:GREEN");
    expect(screen.getByTestId("admiralty-badge")).toHaveAttribute("data-grade", "B2");
    expect(screen.getByTestId("oql-telemetry-matches")).toHaveTextContent("1");

    await user.click(screen.getByTestId("oql-inspect-e1"));
    expect(onSelectEntity).toHaveBeenCalledWith("e1");

    await user.click(screen.getByTestId("oql-highlight-all"));
    expect(onHighlightInGraph).toHaveBeenCalledWith(["e1"]);

    await user.type(screen.getByTestId("oql-view-name"), "fresh");
    await user.type(screen.getByTestId("oql-view-description"), "Fresh sweep");
    await user.click(screen.getByTestId("oql-save-view"));
    await waitFor(() => {
      expect(saveView).toHaveBeenCalledWith(
        "c1",
        expect.objectContaining({
          name: "fresh",
          description: "Fresh sweep",
          query: expect.any(String),
        }),
      );
    });

    await user.click(screen.getByTestId("oql-delete-view-domains"));
    await waitFor(() => {
      expect(deleteView).toHaveBeenCalledWith("c1", "domains");
    });
  });

  it("surfaces OQL parse errors inline and inserts token chips", async () => {
    const user = userEvent.setup();
    const evaluateOql = vi.fn(async () => {
      throw new Error("unexpected token near LIMIT");
    });
    render(
      <OqlStudio
        client={createClient({ evaluateOql })}
        caseId="c1"
        entities={entities}
        onSelectEntity={vi.fn()}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("oql-editor")).toBeInTheDocument();
    });
    await user.click(screen.getByTestId("oql-chip-op-and"));
    expect((screen.getByTestId("oql-editor") as HTMLTextAreaElement).value).toContain(" AND ");
    await user.click(screen.getByTestId("oql-run"));
    await waitFor(() => {
      expect(screen.getByTestId("oql-error")).toHaveTextContent("unexpected token");
    });
  });

  it("passes max_marking and as_of on evaluate", async () => {
    const user = userEvent.setup();
    const evaluateOql = vi.fn(async () => ({ matches }));
    render(
      <OqlStudio
        client={createClient({ evaluateOql })}
        caseId="c1"
        entities={entities}
        onSelectEntity={vi.fn()}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("oql-max-marking")).toBeInTheDocument();
    });
    await user.selectOptions(screen.getByTestId("oql-max-marking"), "tlp:green");
    await user.clear(screen.getByTestId("oql-as-of"));
    await user.type(screen.getByTestId("oql-as-of"), "2024-09-15T14:00:00Z");
    await user.click(screen.getByTestId("oql-run"));
    await waitFor(() => {
      expect(evaluateOql).toHaveBeenCalledWith(
        "c1",
        expect.objectContaining({
          max_marking: "tlp:green",
          as_of: "2024-09-15T14:00:00Z",
        }),
      );
    });
    expect(screen.getByTestId("oql-as-of-badge")).toHaveTextContent("2024-09-15T14:00:00Z");
    expect(screen.getByTestId("oql-telemetry-ceiling")).toHaveTextContent("TLP:GREEN");
  });
});
