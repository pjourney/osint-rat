import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { EgoNetworkView, Entity } from "../../api/types";
import { EgoNetworkStudio } from "./EgoNetworkStudio";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>("../../api/client");
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

function entityFixture(id: string, label: string): Entity {
  return {
    id,
    investigation_id: "case-1",
    seq: 1,
    kind: "domain",
    value: label,
    label,
    notes: "",
    provenance: "collected",
    fields: [],
    source_ids: [],
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
  };
}

function viewFixture(): EgoNetworkView {
  return {
    investigation_id: "case-1",
    case_name: "Demo",
    effective_marking: "tlp:green",
    seed_entity_id: "seed",
    hops: 2,
    direction: "both",
    entity_kinds: [],
    relation_kinds: [],
    provenances: [],
    max_nodes: 100,
    nodes: [
      {
        entity_id: "seed",
        label: "seed.example",
        kind: "domain",
        hop_distance: 0,
        provenance: "collected",
        provenance_badge: "COL",
        confidence: "high",
        in_degree: 0,
        out_degree: 1,
        is_frontier: false,
        unexplored_degree: 0,
      },
      {
        entity_id: "hop1",
        label: "hop1.example",
        kind: "domain",
        hop_distance: 1,
        provenance: "collected",
        provenance_badge: "COL",
        confidence: "high",
        in_degree: 1,
        out_degree: 1,
        is_frontier: false,
        unexplored_degree: 0,
      },
      {
        entity_id: "hop2",
        label: "hop2.example",
        kind: "domain",
        hop_distance: 2,
        provenance: "collected",
        provenance_badge: "COL",
        confidence: "medium",
        in_degree: 1,
        out_degree: 0,
        is_frontier: true,
        unexplored_degree: 1,
      },
    ],
    edges: [
      {
        relationship_id: "e1",
        from_id: "seed",
        to_id: "hop1",
        kind: "resolves_to",
        provenance: "collected",
        provenance_badge: "COL",
        confidence: "high",
      },
    ],
    ring_summary: [
      { hop: 0, node_count: 1, edge_count: 0, entity_kinds: { domain: 1 } },
      { hop: 1, node_count: 1, edge_count: 1, entity_kinds: { domain: 1 } },
      { hop: 2, node_count: 1, edge_count: 0, entity_kinds: { domain: 1 } },
    ],
    bridging_neighbors: [
      {
        entity_id: "hop1",
        label: "hop1.example",
        kind: "domain",
        reached_far_nodes: 1,
        hop_distance: 1,
      },
    ],
    kpis: {
      total_nodes: 3,
      total_edges: 1,
      ego_density: 0.167,
      clustering_coefficient: 0,
      frontier_count: 1,
      truncated: false,
      truncated_node_count: 0,
    },
    visible_entities: [
      { entity_id: "seed", label: "seed.example", kind: "domain", degree: 1 },
      { entity_id: "hop1", label: "hop1.example", kind: "domain", degree: 2 },
      { entity_id: "hop2", label: "hop2.example", kind: "domain", degree: 1 },
    ],
    available_entity_kinds: ["domain"],
    available_relation_kinds: ["resolves_to"],
    truncated: false,
    truncated_node_count: 0,
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

describe("EgoNetworkStudio", () => {
  it("extracts an ego-network, re-centers, and pivots to dossier", async () => {
    const user = userEvent.setup();
    const getEgoNetworkStudio = vi.fn().mockResolvedValue(viewFixture());
    const onOpenDossier360 = vi.fn();
    render(
      <EgoNetworkStudio
        client={{ getEgoNetworkStudio } as unknown as ApiClient}
        caseId="case-1"
        entities={[
          entityFixture("seed", "seed.example"),
          entityFixture("hop1", "hop1.example"),
          entityFixture("hop2", "hop2.example"),
        ]}
        relationships={[]}
        selectedEntityId="seed"
        onSelectEntity={vi.fn()}
        onOpenDossier360={onOpenDossier360}
        onFindPaths={vi.fn()}
        onOpenGraph={vi.fn()}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("ego-network-kpi-nodes")).toHaveTextContent("3");
    });
    expect(screen.getByTestId("ego-network-canvas")).toBeInTheDocument();
    await user.click(screen.getByTestId("ego-network-node-hop1"));
    expect(screen.getByTestId("ego-network-inspector")).toHaveTextContent("hop1.example");
    expect(getEgoNetworkStudio).not.toHaveBeenCalledWith(
      "case-1",
      "hop1",
      expect.objectContaining({ hops: 2 }),
    );
    await user.click(screen.getByTestId("ego-network-recenter-selected"));
    await waitFor(() => {
      expect(getEgoNetworkStudio).toHaveBeenCalledWith(
        "case-1",
        "hop1",
        expect.objectContaining({ hops: 2 }),
      );
    });
    await user.click(screen.getByTestId("ego-network-open-dossier"));
    expect(onOpenDossier360).toHaveBeenCalledWith("hop1");
  });

  it("keeps the seed when the parent echoes the inspected entity", async () => {
    const user = userEvent.setup();
    const getEgoNetworkStudio = vi.fn().mockResolvedValue(viewFixture());
    const props = {
      client: { getEgoNetworkStudio } as unknown as ApiClient,
      caseId: "case-1",
      entities: [
        entityFixture("seed", "seed.example"),
        entityFixture("hop1", "hop1.example"),
        entityFixture("hop2", "hop2.example"),
      ],
      relationships: [] as [],
      onSelectEntity: vi.fn(),
      onOpenDossier360: vi.fn(),
      onFindPaths: vi.fn(),
      onOpenGraph: vi.fn(),
    };
    const { rerender } = render(<EgoNetworkStudio {...props} selectedEntityId="seed" />);
    await waitFor(() => {
      expect(screen.getByTestId("ego-network-kpi-nodes")).toHaveTextContent("3");
    });
    await user.click(screen.getByTestId("ego-network-node-hop1"));
    rerender(<EgoNetworkStudio {...props} selectedEntityId="hop1" />);
    expect(screen.getByTestId("ego-network-seed-selector")).toHaveValue("seed");
    expect(getEgoNetworkStudio).not.toHaveBeenCalledWith(
      "case-1",
      "hop1",
      expect.objectContaining({ hops: 2 }),
    );
  });

  it("keeps an explicitly cleared seed empty", async () => {
    const user = userEvent.setup();
    const getEgoNetworkStudio = vi.fn().mockResolvedValue(viewFixture());
    render(
      <EgoNetworkStudio
        client={{ getEgoNetworkStudio } as unknown as ApiClient}
        caseId="case-1"
        entities={[
          entityFixture("seed", "seed.example"),
          entityFixture("hop1", "hop1.example"),
          entityFixture("hop2", "hop2.example"),
        ]}
        relationships={[]}
        selectedEntityId="seed"
        onSelectEntity={vi.fn()}
        onOpenDossier360={vi.fn()}
        onFindPaths={vi.fn()}
        onOpenGraph={vi.fn()}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("ego-network-kpi-nodes")).toHaveTextContent("3");
    });
    await user.selectOptions(screen.getByTestId("ego-network-seed-selector"), "");
    expect(await screen.findByTestId("ego-network-empty")).toHaveTextContent("Select a seed entity");
    expect(screen.getByTestId("ego-network-seed-selector")).toHaveValue("");
  });

  it("asks the analyst to pick a seed when none is selected", async () => {
    const getEgoNetworkStudio = vi.fn().mockResolvedValue(viewFixture());
    render(
      <EgoNetworkStudio
        client={{ getEgoNetworkStudio } as unknown as ApiClient}
        caseId="case-1"
        entities={[]}
        relationships={[]}
        selectedEntityId={null}
        onSelectEntity={vi.fn()}
        onOpenDossier360={vi.fn()}
        onFindPaths={vi.fn()}
        onOpenGraph={vi.fn()}
      />,
    );
    expect(await screen.findByTestId("ego-network-empty")).toHaveTextContent("Select a seed entity");
    expect(getEgoNetworkStudio).not.toHaveBeenCalled();
  });
});
