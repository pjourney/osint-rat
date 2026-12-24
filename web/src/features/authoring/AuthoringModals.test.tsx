import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import { AuthoringModals } from "./AuthoringModals";

describe("AuthoringModals", () => {
  it("creates a case through the audited API client", async () => {
    const createInvestigation = vi.fn().mockResolvedValue({
      investigation: {
        id: "new-case",
        name: "Ops Case",
        description: "summary",
        tags: [],
        marking: "tlp:green",
        created_at: "2024-01-01T00:00:00Z",
        updated_at: "2024-01-01T00:00:00Z",
      },
    });
    const onCreatedCase = vi.fn();
    const client = { createInvestigation } as unknown as ApiClient;

    render(
      <AuthoringModals
        client={client}
        caseId={null}
        entities={[]}
        kind="case"
        onClose={vi.fn()}
        onCreatedCase={onCreatedCase}
        onRefreshCase={vi.fn()}
      />,
    );

    fireEvent.change(screen.getByTestId("case-title"), {
      target: { value: "Ops Case" },
    });
    fireEvent.change(screen.getByTestId("case-summary"), {
      target: { value: "summary" },
    });
    fireEvent.change(screen.getByTestId("case-marking"), {
      target: { value: "tlp:green" },
    });
    fireEvent.click(screen.getByTestId("authoring-submit"));

    await waitFor(() =>
      expect(createInvestigation).toHaveBeenCalledWith({
        title: "Ops Case",
        summary: "summary",
        marking: "tlp:green",
      }),
    );
    expect(onCreatedCase).toHaveBeenCalledWith("new-case");
  });

  it("adds an entity with analyst provenance", async () => {
    const createEntity = vi.fn().mockResolvedValue({
      id: "ent1",
      investigation_id: "c1",
      seq: 1,
      kind: "domain",
      value: "authored.example",
      label: "Authored",
      notes: "",
      provenance: "analyst",
      fields: [],
      source_ids: [],
      created_at: "2024-01-01T00:00:00Z",
      updated_at: "2024-01-01T00:00:00Z",
    });
    const onRefreshCase = vi.fn();
    const client = { createEntity } as unknown as ApiClient;

    render(
      <AuthoringModals
        client={client}
        caseId="c1"
        entities={[]}
        kind="entity"
        onClose={vi.fn()}
        onCreatedCase={vi.fn()}
        onRefreshCase={onRefreshCase}
      />,
    );

    fireEvent.change(screen.getByTestId("entity-value"), {
      target: { value: "authored.example" },
    });
    fireEvent.change(screen.getByTestId("entity-label"), {
      target: { value: "Authored" },
    });
    fireEvent.click(screen.getByTestId("authoring-submit"));

    await waitFor(() =>
      expect(createEntity).toHaveBeenCalledWith("c1", {
        kind: "domain",
        canonical_value: "authored.example",
        label: "Authored",
        marking: "unmarked",
        provenance: "analyst",
      }),
    );
    expect(onRefreshCase).toHaveBeenCalled();
  });

  it("closes on Escape", () => {
    const onClose = vi.fn();
    render(
      <AuthoringModals
        client={{} as ApiClient}
        caseId="c1"
        entities={[]}
        kind="finding"
        onClose={onClose}
        onCreatedCase={vi.fn()}
        onRefreshCase={vi.fn()}
      />,
    );
    fireEvent.keyDown(window, { key: "Escape" });
    expect(onClose).toHaveBeenCalled();
  });

  it("prefills relationship endpoints and ANL provenance without submitting", () => {
    const createRelationship = vi.fn();
    render(
      <AuthoringModals
        client={{ createRelationship } as unknown as ApiClient}
        caseId="c1"
        entities={[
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
          {
            id: "e3",
            investigation_id: "c1",
            seq: 3,
            kind: "email",
            value: "ops@example.com",
            label: "",
            notes: "",
            provenance: "external",
            fields: [],
            source_ids: [],
            created_at: "2024-01-01T00:00:00Z",
            updated_at: "2024-01-01T00:00:00Z",
          },
        ]}
        kind="relationship"
        relationshipPrefill={{
          fromId: "e2",
          toId: "e3",
          provenance: "analytical",
        }}
        onClose={vi.fn()}
        onCreatedCase={vi.fn()}
        onRefreshCase={vi.fn()}
      />,
    );
    expect(screen.getByTestId("rel-from")).toHaveValue("e2");
    expect(screen.getByTestId("rel-to")).toHaveValue("e3");
    expect(screen.getByTestId("rel-provenance")).toHaveValue("analytical");
    expect(createRelationship).not.toHaveBeenCalled();
  });
});
