import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../api/client";
import type { Entity, ObjectExplorerView, SearchAroundView } from "../api/types";
import { EntityInspector } from "./EntityInspector";

afterEach(() => {
  cleanup();
});

const entity: Entity = {
  id: "e1",
  investigation_id: "c1",
  seq: 1,
  kind: "domain",
  value: "example.com",
  label: "Example Corp",
  notes: "",
  provenance: "collected",
  fields: [["marking", "tlp:green"]],
  source_ids: ["s1"],
  created_at: "2024-01-01T00:00:00Z",
  updated_at: "2024-01-01T00:00:00Z",
};

const explorer: ObjectExplorerView = {
  object_type: "domain",
  object_label: "Domain",
  title: "Example Corp",
  short_ref: "E-1",
  groups: [],
  links: [],
  sources: [{ reference: "S-1", title: "Wire", provenance: "collected" }],
  findings: [{ reference: "F-1", title: "Finding", provenance: "analyst" }],
  constituents: [],
  entity_id: "e1",
  property_assertions: [
    {
      key: "owner",
      has_conflict: true,
      assertions: [
        {
          id: "a2",
          key: "owner",
          value: "Bob",
          provenance: "EXT",
          provenance_key: "external",
          asserted_at: "2024-02-01T00:00:00Z",
          is_active: true,
        },
        {
          id: "a1",
          key: "owner",
          value: "Alice",
          provenance: "COL",
          provenance_key: "collected",
          asserted_at: "2024-01-01T00:00:00Z",
          is_active: true,
        },
      ],
    },
  ],
  conflicts: [
    {
      key: "owner",
      assertions: [
        {
          assertion_id: "a1",
          entity_id: "e1",
          value: "Alice",
          provenance: "collected",
          confidence: "medium",
          asserted_at: "2024-01-01T00:00:00Z",
        },
        {
          assertion_id: "a2",
          entity_id: "e1",
          value: "Bob",
          provenance: "external",
          confidence: "medium",
          asserted_at: "2024-02-01T00:00:00Z",
        },
      ],
    },
  ],
  admiralty: {
    sources: [{ source_id: "s1", reference: "S-1", title: "Wire", grade: "B2" }],
    strongest: "B2",
  },
  corroboration: {
    corroborated: 0,
    single_origin_echo: 0,
    uncorroborated: 1,
    circular_warning_count: 0,
    claims: [],
  },
  pivot: {
    value: "example.com",
    kind: "domain",
    case_count: 2,
    other_case_count: 1,
    other_match_count: 1,
    has_cross_case_matches: true,
  },
  events: [
    {
      id: "ev1",
      reference: "V-1",
      title: "First sighting",
      started_at: "2024-01-01T00:00:00Z",
      provenance: "collected",
    },
  ],
};

const neighborhood: SearchAroundView = {
  hops_used: 1,
  truncated: false,
  uncapped_node_count: 2,
  uncapped_edge_count: 1,
  nodes: [
    {
      hop: 0,
      id: "e1",
      reference: "E-1",
      kind: "domain",
      value: "example.com",
      label: "Example Corp",
      provenance: "collected",
    },
    {
      hop: 1,
      id: "e2",
      reference: "E-2",
      kind: "ip",
      value: "192.0.2.1",
      label: "",
      provenance: "external",
    },
  ],
  edges: [],
};

describe("EntityInspector", () => {
  it("renders tabs, conflict badge, and author-link handoff", async () => {
    const graphPredict = vi.fn(async () => ({
      predictions: [
        {
          from_id: "e1",
          to_id: "e9",
          from_label: "Example Corp",
          to_label: "Predicted Host",
          from_kind: "domain",
          to_kind: "hostname",
          adamic_adar: 0.91,
          jaccard: 0.4,
          common_neighbors: 2,
          preferential_attachment: 6,
          shared_neighbor_ids: ["e2"],
          shared_neighbor_labels: ["192.0.2.1"],
          provenance: "ANL" as const,
          rationale: "shared neighbors",
        },
      ],
      entity_id: "e1",
      min_common_neighbors: 1,
      limit: 8,
      rank_by: "adamic_adar" as const,
      candidate_count: 1,
      analytical_lead_only: true as const,
      never_auto_link: true as const,
      never_writes_store: true as const,
    }));
    const onAuthorLink = vi.fn();
    render(
      <EntityInspector
        open
        client={{ graphPredict } as unknown as ApiClient}
        caseId="c1"
        entity={entity}
        explorer={explorer}
        neighborhood={neighborhood}
        findings={[]}
        sources={[]}
        events={[]}
        onClose={vi.fn()}
        onSelectNeighbor={vi.fn()}
        onSearchAround={vi.fn()}
        onPredictInGraph={vi.fn()}
        onAuthorLink={onAuthorLink}
        onOpenPivot={vi.fn()}
      />,
    );

    expect(screen.getByTestId("entity-inspector")).toBeInTheDocument();
    expect(screen.getByTestId("conflict-badge-owner")).toHaveTextContent("Conflict");
    expect(screen.getByTestId("inspector-tab-properties")).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("inspector-author-link"));
    expect(onAuthorLink).toHaveBeenCalledWith("e1");

    fireEvent.click(screen.getByTestId("inspector-predict-links"));
    await waitFor(() => {
      expect(graphPredict).toHaveBeenCalledWith("c1", expect.objectContaining({ entityId: "e1" }));
    });
    expect(await screen.findByTestId("predicted-leads")).toBeInTheDocument();
    fireEvent.click(screen.getByTestId("author-predicted-e9"));
    expect(onAuthorLink).toHaveBeenCalledWith("e1", "e9");

    fireEvent.click(screen.getByTestId("inspector-tab-evidence"));
    expect(screen.getByTestId("pivot-summary")).toHaveTextContent("other accessible case");
  });

  it("aborts in-flight predict when the entity switches", async () => {
    let resolvePredict: ((value: unknown) => void) | undefined;
    const graphPredict = vi.fn(
      (_caseId: string, options: { signal?: AbortSignal }) =>
        new Promise((resolve, reject) => {
          resolvePredict = resolve as (value: unknown) => void;
          options.signal?.addEventListener("abort", () => {
            reject(new DOMException("aborted", "AbortError"));
          });
        }),
    );
    const { rerender } = render(
      <EntityInspector
        open
        client={{ graphPredict } as unknown as ApiClient}
        caseId="c1"
        entity={entity}
        explorer={explorer}
        neighborhood={neighborhood}
        findings={[]}
        sources={[]}
        events={[]}
        onClose={vi.fn()}
        onSelectNeighbor={vi.fn()}
        onSearchAround={vi.fn()}
        onPredictInGraph={vi.fn()}
        onAuthorLink={vi.fn()}
        onOpenPivot={vi.fn()}
      />,
    );
    fireEvent.click(screen.getByTestId("inspector-predict-links"));
    await waitFor(() => expect(graphPredict).toHaveBeenCalledTimes(1));

    const nextEntity = { ...entity, id: "e2", seq: 2, value: "other.example" };
    rerender(
      <EntityInspector
        open
        client={{ graphPredict } as unknown as ApiClient}
        caseId="c1"
        entity={nextEntity}
        explorer={{ ...explorer, entity_id: "e2", short_ref: "E-2", title: "Other" }}
        neighborhood={neighborhood}
        findings={[]}
        sources={[]}
        events={[]}
        onClose={vi.fn()}
        onSelectNeighbor={vi.fn()}
        onSearchAround={vi.fn()}
        onPredictInGraph={vi.fn()}
        onAuthorLink={vi.fn()}
        onOpenPivot={vi.fn()}
      />,
    );

    expect(screen.queryByTestId("predicted-leads")).not.toBeInTheDocument();
    if (resolvePredict) {
      resolvePredict({
        predictions: [],
        entity_id: "e1",
        min_common_neighbors: 1,
        limit: 8,
        rank_by: "adamic_adar",
        candidate_count: 0,
        analytical_lead_only: true,
        never_auto_link: true,
        never_writes_store: true,
      });
    }
    await waitFor(() => {
      expect(screen.queryByTestId("predicted-leads")).not.toBeInTheDocument();
    });
  });
});
