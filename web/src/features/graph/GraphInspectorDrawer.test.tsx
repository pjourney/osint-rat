import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { Entity } from "../../api/types";
import { GraphInspectorDrawer } from "./GraphInspectorDrawer";

const entity: Entity = {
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
};

describe("GraphInspectorDrawer", () => {
  it("refuses analyst links until the confirm box is checked", async () => {
    const user = userEvent.setup();
    const createRelationship = vi.fn();
    render(
      <GraphInspectorDrawer
        client={{ createRelationship } as unknown as ApiClient}
        caseId="c1"
        entity={entity}
        relationship={null}
        entities={[
          entity,
          { ...entity, id: "e2", seq: 2, value: "192.0.2.1", label: "" },
        ]}
        admiralty="B2"
        marking="tlp:green"
        onClose={() => undefined}
        onSearchAround={() => undefined}
      />,
    );

    expect(screen.getByText("Admiralty B2")).toBeInTheDocument();
    await user.selectOptions(screen.getByTestId("graph-analyst-link-target"), "e2");
    expect(screen.getByTestId("graph-analyst-link-submit")).toBeDisabled();
    await user.click(screen.getByTestId("graph-analyst-link-submit"));
    expect(createRelationship).not.toHaveBeenCalled();
  });
});
