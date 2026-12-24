import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../api/client";
import type { Entity } from "../api/types";
import { OntologyView } from "./OntologyView";

const entities: Entity[] = [
  {
    id: "e1",
    investigation_id: "c1",
    seq: 1,
    kind: "domain",
    value: "example.com",
    label: "",
    notes: "",
    provenance: "collected",
    fields: [["registrar", "Example"]],
    source_ids: [],
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
  },
  {
    id: "e2",
    investigation_id: "c1",
    seq: 2,
    kind: "ip",
    value: "192.0.2.1",
    label: "",
    notes: "",
    provenance: "analyst",
    fields: [],
    source_ids: [],
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
  },
];

describe("OntologyView", () => {
  it("renders entity table and selects a row", async () => {
    const user = userEvent.setup();
    const onSelectEntity = vi.fn();
    const client = {
      search: vi.fn(async () => ({ query: "", match_query: "", hits: [], next_cursor: null })),
    } as unknown as ApiClient;

    render(
      <OntologyView
        client={client}
        caseId="c1"
        entities={entities}
        relationships={[]}
        sources={[]}
        findings={[]}
        events={[]}
        selectedEntityId={null}
        onSelectEntity={onSelectEntity}
      />,
    );

    expect(screen.getByTestId("entity-table")).toBeInTheDocument();
    expect(screen.getByText("example.com")).toBeInTheDocument();
    await user.click(screen.getByTestId("entity-row-1"));
    expect(onSelectEntity).toHaveBeenCalledWith("e1");
  });
});
