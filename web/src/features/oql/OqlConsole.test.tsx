import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { Entity, OqlMatch, SavedView } from "../../api/types";
import { OqlConsole } from "./OqlConsole";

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
    fields: [["marking", "tlp:green"]],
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

describe("OqlConsole", () => {
  it("runs queries, shows provenance, and manages saved views", async () => {
    const user = userEvent.setup();
    const onSelectEntity = vi.fn();
    const evaluateOql = vi.fn(async () => ({ matches }));
    const saveView = vi.fn(async () => views[0]!);
    const deleteView = vi.fn(async () => views[0]!);
    const client = createClient({ evaluateOql, saveView, deleteView });

    render(
      <OqlConsole
        client={client}
        caseId="c1"
        entities={entities}
        onSelectEntity={onSelectEntity}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId("oql-view-domains")).toBeInTheDocument();
    });

    await user.click(screen.getByTestId("oql-run"));
    await waitFor(() => {
      expect(screen.getByTestId("oql-match-e1")).toBeInTheDocument();
    });
    expect(evaluateOql).toHaveBeenCalled();
    expect(screen.getByTestId("provenance-badge")).toHaveAttribute("data-badge", "COL");
    expect(screen.getByTestId("marking-pill")).toHaveTextContent("TLP:GREEN");

    await user.click(screen.getByText("Example"));
    expect(onSelectEntity).toHaveBeenCalledWith("e1");

    await user.type(screen.getByTestId("oql-view-name"), "fresh");
    await user.click(screen.getByTestId("oql-save-view"));
    await waitFor(() => {
      expect(saveView).toHaveBeenCalledWith("c1", {
        name: "fresh",
        query: expect.any(String),
      });
    });

    await user.click(screen.getByTestId("oql-delete-view-domains"));
    await waitFor(() => {
      expect(deleteView).toHaveBeenCalledWith("c1", "domains");
    });
  });

  it("surfaces OQL parse errors inline", async () => {
    const user = userEvent.setup();
    const evaluateOql = vi.fn(async () => {
      throw new Error("unexpected token near LIMIT");
    });
    render(
      <OqlConsole
        client={createClient({ evaluateOql })}
        caseId="c1"
        entities={entities}
        onSelectEntity={vi.fn()}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("oql-editor")).toBeInTheDocument();
    });
    await user.click(screen.getByTestId("oql-run"));
    await waitFor(() => {
      expect(screen.getByTestId("oql-error")).toHaveTextContent("unexpected token");
    });
  });
});
