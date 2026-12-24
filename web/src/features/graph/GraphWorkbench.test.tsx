import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { Entity, Relationship } from "../../api/types";
import { GraphWorkbench } from "./GraphWorkbench";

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
    fields: [],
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
];

const relationships: Relationship[] = [
  {
    id: "r1",
    investigation_id: "c1",
    seq: 1,
    from_id: "e1",
    to_id: "e2",
    kind: "resolves_to",
    provenance: "collected",
    confidence: "high",
    notes: "",
    source_ids: [],
    created_at: "2024-01-01T00:00:00Z",
  },
  {
    id: "r2",
    investigation_id: "c1",
    seq: 2,
    from_id: "e1",
    to_id: "e3",
    kind: "contact_for",
    provenance: "analyst",
    confidence: "medium",
    notes: "",
    source_ids: [],
    created_at: "2024-01-01T00:00:00Z",
  },
];

function createClient(overrides: Partial<ApiClient> = {}): ApiClient {
  return {
    searchAround: vi.fn(async () => ({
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
          label: "Example",
          provenance: "collected",
        },
        {
          hop: 1,
          id: "e2",
          reference: "E-2",
          kind: "ip",
          value: "192.0.2.1",
          label: "",
          provenance: "analyst",
        },
      ],
      edges: [
        {
          id: "r1",
          kind: "resolves_to",
          from_id: "e1",
          to_id: "e2",
          from_ref: "E-1",
          to_ref: "E-2",
          discovered_at_hop: 1,
        },
      ],
    })),
    graphPath: vi.fn(async () => ({
      from_id: "e1",
      to_id: "e2",
      direction: "undirected",
      max_hops: 8,
      paths: [
        {
          hops: 1,
          entity_ids: ["e1", "e2"],
          steps: [
            {
              from_id: "e1",
              to_id: "e2",
              relationship_id: "r1",
              relationship_kind: "resolves_to",
              confidence: "high",
              provenance: "collected",
              reversed: false,
            },
          ],
        },
      ],
    })),
    graphCentrality: vi.fn(async () => ({
      entities: [
        {
          entity_id: "e1",
          reference: "E-1",
          kind: "domain",
          value: "example.com",
          label: "Example",
          degree: 2,
          pagerank: 0.42,
          betweenness: 0.1,
          core_number: 2,
        },
      ],
      entity_count: 3,
      edge_count: 2,
      max_core: 2,
      iterations: 12,
      converged: true,
    })),
    graphCommunities: vi.fn(async () => ({
      communities: [
        {
          id: 0,
          members: [
            {
              entity_id: "e1",
              reference: "E-1",
              kind: "domain",
              value: "example.com",
              label: "Example",
            },
            {
              entity_id: "e2",
              reference: "E-2",
              kind: "ip",
              value: "192.0.2.1",
              label: "",
            },
          ],
          internal_edges: 1,
          external_edges: 1,
          conductance: 0.3,
        },
      ],
      modularity: 0.12,
      entity_count: 3,
      edge_count: 2,
      converged: true,
    })),
    graphBridges: vi.fn(async () => ({
      bridges: [
        {
          relationship_id: "r1",
          from_id: "e1",
          to_id: "e2",
          relationship_kind: "resolves_to",
          split_sizes: [1, 2],
        },
      ],
      articulation_points: [
        {
          entity_id: "e1",
          kind: "domain",
          value: "example.com",
          degree: 2,
          components_created: 2,
        },
      ],
    })),
    graphMotifs: vi.fn(async () => ({
      triangles: [],
      stars: [
        {
          hub: {
            entity_id: "e1",
            reference: "E-1",
            kind: "domain",
            value: "example.com",
            label: "Example",
          },
          degree: 2,
          spoke_ids: ["e2", "e3"],
          spokes: [],
          spoke_kind_counts: { ip: 1, email: 1 },
        },
      ],
      shared_pivots: [],
      truncated: false,
      max_motifs: 25,
      min_star_degree: 3,
      min_shared_pivots: 2,
    })),
    graphCycles: vi.fn(async () => ({
      cycles: [],
      truncated: false,
      directed: true,
      max_cycle_len: 5,
      max_cycles: 25,
    })),
    graphEgoDiff: vi.fn(async () => ({
      seed: {
        entity_id: "e1",
        reference: "E-1",
        kind: "domain",
        value: "example.com",
        label: "Example",
      },
      depth: 2,
      axis: "valid_time",
      from: "2024-01-01T00:00:00Z",
      to: "2024-12-01T00:00:00Z",
      added_entities: [
        {
          entity_id: "e2",
          reference: "E-2",
          kind: "ip",
          value: "192.0.2.1",
          label: "",
        },
      ],
      removed_entities: [],
      retained_entity_count: 1,
      added_relationships: ["r1"],
      removed_relationships: [],
      retained_relationship_count: 0,
      changed_assertions: [],
      counts: {
        added_entities: 1,
        removed_entities: 0,
        retained_entities: 1,
        added_relationships: 1,
        removed_relationships: 0,
        retained_relationships: 0,
        changed_assertions: 0,
      },
    })),
    graphPredict: vi.fn(async () => ({
      predictions: [
        {
          from_id: "e2",
          to_id: "e3",
          from_label: "192.0.2.1",
          to_label: "ops@example.com",
          from_kind: "ip",
          to_kind: "email",
          adamic_adar: 1.442695,
          jaccard: 0.5,
          common_neighbors: 1,
          preferential_attachment: 4,
          shared_neighbor_ids: ["e1"],
          shared_neighbor_labels: ["Example"],
          provenance: "ANL" as const,
          rationale: "1 shared neighbors: Example",
        },
      ],
      entity_id: null,
      min_common_neighbors: 1,
      limit: 20,
      rank_by: "adamic_adar" as const,
      candidate_count: 1,
      analytical_lead_only: true as const,
      never_auto_link: true as const,
      never_writes_store: true as const,
    })),
    graphAsOf: vi.fn(async () => ({
      valid_at: "2024-01-01T00:00:00Z",
      entities: [entities[0]!, entities[1]!],
      relationships: [relationships[0]!],
      entity_count: 2,
      relationship_count: 1,
    })),
    graphDiff: vi.fn(async () => ({
      from: "2024-01-01T00:00:00Z",
      to: "2024-12-01T00:00:00Z",
      axis: "valid_time" as const,
      added_entities: ["e3"],
      removed_entities: [],
      added_relationships: ["r2"],
      removed_relationships: [],
      unchanged_entities: 2,
      unchanged_relationships: 1,
      added_assertions: [],
      removed_assertions: [],
      changed_properties: [],
      from_snapshot: {
        entities: [entities[0]!, entities[1]!],
        relationships: [relationships[0]!],
      },
      to_snapshot: {
        entities,
        relationships,
      },
    })),
    listViews: vi.fn(async () => ({ views: [] })),
    saveView: vi.fn(async (id: string, body: { name: string; query: string; description?: string }) => ({
      id: "view-1",
      investigation_id: id,
      name: body.name,
      description: body.description ?? "",
      query: body.query,
      created_at: "2024-01-01T00:00:00Z",
      updated_at: "2024-01-01T00:00:00Z",
    })),
    deleteView: vi.fn(async () => ({
      id: "view-1",
      investigation_id: "c1",
      name: "lens",
      query: "degree >= 0",
      created_at: "2024-01-01T00:00:00Z",
      updated_at: "2024-01-01T00:00:00Z",
    })),
    ...overrides,
  } as unknown as ApiClient;
}

const noop = () => undefined;

describe("GraphWorkbench", () => {
  it("renders canvas nodes and layout controls", () => {
    render(
      <GraphWorkbench
        client={createClient()}
        caseId="c1"
        entities={entities}
        relationships={relationships}
        selectedEntityId={null}
        onSelectEntity={noop}
        pathSourceId={null}
        pathTargetId={null}
        onPathSource={noop}
        onPathTarget={noop}
        egoDiffRequest={null}
        onEgoDiffRequestConsumed={noop}
        searchAroundRequest={null}
        onSearchAroundRequestConsumed={noop}
        externalOverlayToggle={null}
        onExternalOverlayToggleConsumed={noop}
        fitRequestToken={0}
      />,
    );

    expect(screen.getByTestId("graph-workbench")).toBeInTheDocument();
    expect(screen.getByTestId("graph-canvas")).toBeInTheDocument();
    expect(screen.getByTestId("graph-node-1")).toBeInTheDocument();
    expect(screen.getByTestId("graph-layout-select")).toBeInTheDocument();
    expect(screen.getByTestId("graph-count-readout").textContent).toContain("3n");
  });

  it("runs Search Around against the live API contract", async () => {
    const user = userEvent.setup();
    const client = createClient();
    render(
      <GraphWorkbench
        client={client}
        caseId="c1"
        entities={entities}
        relationships={relationships}
        selectedEntityId="e1"
        onSelectEntity={noop}
        pathSourceId={null}
        pathTargetId={null}
        onPathSource={noop}
        onPathTarget={noop}
        egoDiffRequest={null}
        onEgoDiffRequestConsumed={noop}
        searchAroundRequest={null}
        onSearchAroundRequestConsumed={noop}
        externalOverlayToggle={null}
        onExternalOverlayToggleConsumed={noop}
        fitRequestToken={0}
      />,
    );

    await user.selectOptions(screen.getByTestId("search-around-anchor"), "e1");
    await user.selectOptions(screen.getByTestId("search-around-hops"), "2");
    await user.click(screen.getByTestId("search-around-run"));

    await waitFor(() => {
      expect(client.searchAround).toHaveBeenCalledWith("c1", "E-1", 2, {
        asOf: undefined,
      });
    });
    expect(screen.getByTestId("graph-count-readout").textContent).toContain("2n");
  });

  it("finds a shortest path and shows the predicate chain", async () => {
    const user = userEvent.setup();
    const client = createClient();
    const onPathSource = vi.fn();
    const onPathTarget = vi.fn();
    render(
      <GraphWorkbench
        client={client}
        caseId="c1"
        entities={entities}
        relationships={relationships}
        selectedEntityId={null}
        onSelectEntity={noop}
        pathSourceId="e1"
        pathTargetId="e2"
        onPathSource={onPathSource}
        onPathTarget={onPathTarget}
        egoDiffRequest={null}
        onEgoDiffRequestConsumed={noop}
        searchAroundRequest={null}
        onSearchAroundRequestConsumed={noop}
        externalOverlayToggle={null}
        onExternalOverlayToggleConsumed={noop}
        fitRequestToken={0}
      />,
    );

    await user.click(screen.getByTestId("path-run"));
    await waitFor(() => {
      expect(client.graphPath).toHaveBeenCalledWith("c1", "E-1", "E-2", {
        asOf: undefined,
      });
    });
    expect(await screen.findByTestId("path-banner")).toHaveTextContent("resolves_to");
  });

  it("loads centrality overlay into the rank rail", async () => {
    const user = userEvent.setup();
    const client = createClient();
    render(
      <GraphWorkbench
        client={client}
        caseId="c1"
        entities={entities}
        relationships={relationships}
        selectedEntityId={null}
        onSelectEntity={noop}
        pathSourceId={null}
        pathTargetId={null}
        onPathSource={noop}
        onPathTarget={noop}
        egoDiffRequest={null}
        onEgoDiffRequestConsumed={noop}
        searchAroundRequest={null}
        onSearchAroundRequestConsumed={noop}
        externalOverlayToggle={null}
        onExternalOverlayToggleConsumed={noop}
        fitRequestToken={0}
      />,
    );

    await user.click(screen.getByTestId("overlay-centrality"));
    await user.click(screen.getByTestId("rail-tab-centrality"));
    await waitFor(() => {
      expect(client.graphCentrality).toHaveBeenCalled();
    });
    const table = await screen.findByTestId("centrality-table");
    expect(within(table).getByText("0.4200")).toBeInTheDocument();
  });

  it("runs ego-diff and shows added/removed/unchanged counts", async () => {
    const user = userEvent.setup();
    const client = createClient();
    render(
      <GraphWorkbench
        client={client}
        caseId="c1"
        entities={entities}
        relationships={relationships}
        selectedEntityId="e1"
        onSelectEntity={noop}
        pathSourceId={null}
        pathTargetId={null}
        onPathSource={noop}
        onPathTarget={noop}
        egoDiffRequest={null}
        onEgoDiffRequestConsumed={noop}
        searchAroundRequest={null}
        onSearchAroundRequestConsumed={noop}
        externalOverlayToggle={null}
        onExternalOverlayToggleConsumed={noop}
        fitRequestToken={0}
      />,
    );

    await user.click(screen.getByTestId("rail-tab-ego"));
    await user.selectOptions(screen.getByTestId("ego-anchor"), "e1");
    await user.type(screen.getByTestId("ego-from"), "2024-01-01T00:00:00Z");
    await user.type(screen.getByTestId("ego-to"), "2024-12-01T00:00:00Z");
    await user.click(screen.getByTestId("ego-run"));

    await waitFor(() => {
      expect(client.graphEgoDiff).toHaveBeenCalledWith(
        "c1",
        "E-1",
        "2024-01-01T00:00:00Z",
        "2024-12-01T00:00:00Z",
        { depth: 2 },
      );
    });
    expect(await screen.findByTestId("ego-counts")).toHaveTextContent("+2");
  });

  it("toggles Suggested Links overlay, renders leads, and hands off Author Link", async () => {
    const user = userEvent.setup();
    const client = createClient();
    const onAuthorSuggestedLink = vi.fn();
    render(
      <GraphWorkbench
        client={client}
        caseId="c1"
        entities={entities}
        relationships={relationships}
        selectedEntityId={null}
        onSelectEntity={noop}
        pathSourceId={null}
        pathTargetId={null}
        onPathSource={noop}
        onPathTarget={noop}
        egoDiffRequest={null}
        onEgoDiffRequestConsumed={noop}
        searchAroundRequest={null}
        onSearchAroundRequestConsumed={noop}
        externalOverlayToggle={null}
        onExternalOverlayToggleConsumed={noop}
        fitRequestToken={0}
        onAuthorSuggestedLink={onAuthorSuggestedLink}
      />,
    );

    expect(screen.queryByTestId("suggested-links-list")).not.toBeInTheDocument();
    await user.click(screen.getByTestId("overlay-suggested-links"));
    await waitFor(() => {
      expect(client.graphPredict).toHaveBeenCalledWith("c1", { limit: 20 });
    });
    expect(await screen.findByTestId("suggested-links-panel")).toBeInTheDocument();
    expect(screen.getByTestId("suggested-links-list")).toBeInTheDocument();
    expect(screen.getByTestId("suggested-edge-e2:e3")).toBeInTheDocument();
    await user.click(screen.getByTestId("author-suggested-e2:e3"));
    expect(onAuthorSuggestedLink).toHaveBeenCalledWith({
      fromId: "e2",
      toId: "e3",
      provenance: "analytical",
    });
    expect(client.createRelationship).toBeUndefined();
  });

  it("shows an empty-state banner when path search is disconnected", async () => {
    const user = userEvent.setup();
    const client = createClient({
      graphPath: vi.fn(async () => ({
        from_id: "e1",
        to_id: "e3",
        direction: "undirected" as const,
        max_hops: 8,
        paths: [],
      })),
    });
    render(
      <GraphWorkbench
        client={client}
        caseId="c1"
        entities={entities}
        relationships={relationships}
        selectedEntityId={null}
        onSelectEntity={noop}
        pathSourceId="e1"
        pathTargetId="e3"
        onPathSource={noop}
        onPathTarget={noop}
        egoDiffRequest={null}
        onEgoDiffRequestConsumed={noop}
        searchAroundRequest={null}
        onSearchAroundRequestConsumed={noop}
        externalOverlayToggle={null}
        onExternalOverlayToggleConsumed={noop}
        fitRequestToken={0}
      />,
    );

    await user.click(screen.getByTestId("path-run"));
    expect(await screen.findByTestId("graph-banner")).toHaveTextContent("disconnected");
  });

  it("toggles Time Travel strip, loads as-of snapshot, and resets to live", async () => {
    const user = userEvent.setup();
    const client = createClient();
    render(
      <GraphWorkbench
        client={client}
        caseId="c1"
        entities={entities}
        relationships={relationships}
        selectedEntityId={null}
        onSelectEntity={noop}
        pathSourceId={null}
        pathTargetId={null}
        onPathSource={noop}
        onPathTarget={noop}
        egoDiffRequest={null}
        onEgoDiffRequestConsumed={noop}
        searchAroundRequest={null}
        onSearchAroundRequestConsumed={noop}
        externalOverlayToggle={null}
        onExternalOverlayToggleConsumed={noop}
        fitRequestToken={0}
      />,
    );

    expect(screen.queryByTestId("time-travel-strip")).not.toBeInTheDocument();
    await user.click(screen.getByTestId("time-travel-toggle"));
    expect(await screen.findByTestId("time-travel-strip")).toBeInTheDocument();
    expect(screen.getByTestId("time-travel-scrubber")).toBeInTheDocument();
    await waitFor(() => {
      expect(client.graphAsOf).toHaveBeenCalled();
    });
    expect(screen.getByTestId("graph-node-1")).toHaveAttribute("data-temporal-status", "unchanged");
    await user.click(screen.getByTestId("time-travel-reset"));
    await waitFor(() => {
      expect(screen.queryByTestId("time-travel-strip")).not.toBeInTheDocument();
    });
    expect(screen.getByTestId("graph-count-readout").textContent).toContain("3n");
  });

  it("renders as-of diff delta pill and legend", async () => {
    const user = userEvent.setup();
    const client = createClient();
    render(
      <GraphWorkbench
        client={client}
        caseId="c1"
        entities={entities}
        relationships={relationships}
        selectedEntityId={null}
        onSelectEntity={noop}
        pathSourceId={null}
        pathTargetId={null}
        onPathSource={noop}
        onPathTarget={noop}
        egoDiffRequest={null}
        onEgoDiffRequestConsumed={noop}
        searchAroundRequest={null}
        onSearchAroundRequestConsumed={noop}
        externalOverlayToggle={null}
        onExternalOverlayToggleConsumed={noop}
        fitRequestToken={0}
      />,
    );

    await user.click(screen.getByTestId("time-travel-toggle"));
    await user.click(await screen.findByTestId("time-travel-mode-diff"));
    await waitFor(() => {
      expect(client.graphDiff).toHaveBeenCalledWith(
        "c1",
        expect.any(String),
        expect.any(String),
        expect.objectContaining({ axis: "valid" }),
      );
    });
    expect(await screen.findByTestId("time-travel-delta-pill")).toHaveTextContent(
      "+1 / −0 nodes · +1 / −0 edges",
    );
    expect(screen.getByTestId("time-travel-legend")).toBeInTheDocument();
    expect(screen.getByTestId("graph-node-3")).toHaveAttribute("data-temporal-status", "added");
  });

  it("exposes Graph Canvas 2.0 toolbar, hierarchy layout, and subgraph export", async () => {
    const user = userEvent.setup();
    render(
      <GraphWorkbench
        client={createClient()}
        caseId="c1"
        entities={entities}
        relationships={relationships}
        selectedEntityId={null}
        onSelectEntity={noop}
        pathSourceId={null}
        pathTargetId={null}
        onPathSource={noop}
        onPathTarget={noop}
        egoDiffRequest={null}
        onEgoDiffRequestConsumed={noop}
        searchAroundRequest={null}
        onSearchAroundRequestConsumed={noop}
        externalOverlayToggle={null}
        onExternalOverlayToggleConsumed={noop}
        fitRequestToken={0}
      />,
    );

    expect(screen.getByTestId("graph-search-around-toolbar")).toBeInTheDocument();
    expect(screen.getByTestId("graph-tlp-banner").textContent).toContain("zero writeback");
    expect(screen.getByTestId("graph-layout-select")).toHaveTextContent("Hierarchy");
    await user.selectOptions(screen.getByTestId("graph-layout-select"), "hierarchy");
    expect(screen.getByTestId("graph-layout-select")).toHaveValue("hierarchy");
    expect(screen.getByTestId("graph-export-json")).toBeInTheDocument();
    expect(screen.getByTestId("graph-export-csv")).toBeInTheDocument();
    expect(screen.getByTestId("graph-fit-selection")).toBeInTheDocument();
  });

  it("opens the inspector drawer from a node and gates analyst link writes", async () => {
    const user = userEvent.setup();
    const createRelationship = vi.fn(async () => {
      const created = relationships[0];
      if (!created) {
        throw new Error("missing fixture relationship");
      }
      return created;
    });
    render(
      <GraphWorkbench
        client={createClient({ createRelationship })}
        caseId="c1"
        entities={entities}
        relationships={relationships}
        selectedEntityId="e1"
        onSelectEntity={noop}
        pathSourceId={null}
        pathTargetId={null}
        onPathSource={noop}
        onPathTarget={noop}
        egoDiffRequest={null}
        onEgoDiffRequestConsumed={noop}
        searchAroundRequest={null}
        onSearchAroundRequestConsumed={noop}
        externalOverlayToggle={null}
        onExternalOverlayToggleConsumed={noop}
        fitRequestToken={0}
      />,
    );

    expect(await screen.findByTestId("graph-inspector-drawer")).toBeInTheDocument();
    fireEvent.pointerDown(screen.getByTestId("graph-node-1"));
    await user.selectOptions(screen.getByTestId("graph-analyst-link-target"), "e2");
    expect(screen.getByTestId("graph-analyst-link-submit")).toBeDisabled();
    await user.click(screen.getByTestId("graph-analyst-link-confirm"));
    await user.click(screen.getByTestId("graph-analyst-link-submit"));
    await waitFor(() => {
      expect(createRelationship).toHaveBeenCalledWith(
        "c1",
        expect.objectContaining({
          from_id: "e1",
          to_id: "e2",
          provenance: "analyst",
        }),
      );
    });
  });

  it("loads the composed workbench overlay when the API is available", async () => {
    const graphWorkbench = vi.fn(async () => ({
      nodes: [
        {
          id: "e1",
          reference: "E-1",
          kind: "domain",
          value: "example.com",
          label: "Example",
          provenance: "collected" as const,
          marking: "tlp:green" as const,
          community_id: 0,
          centrality_score: 1,
          pagerank: 0.42,
          degree: 2,
          is_articulation_point: true,
        },
      ],
      edges: [],
      node_count: 1,
      edge_count: 0,
      truncated: false,
      provenance: { collected: 1, external: 0, analyst: 0, analytical: 0, agent: 0 },
      provenance_badges: { COL: 1, EXT: 0, ANL: 0, AI: 0 },
      redaction: { entities: 0, relationships: 0, total_redacted: 0 },
      communities: [{ id: 0, member_ids: ["e1"], size: 1 }],
      articulation_ids: ["e1"],
      bridge_ids: [],
      passive_only: true,
      zero_writeback: true,
    }));
    const user = userEvent.setup();
    const client = createClient({ graphWorkbench });
    render(
      <GraphWorkbench
        client={client}
        caseId="c1"
        entities={entities}
        relationships={relationships}
        selectedEntityId={null}
        onSelectEntity={noop}
        pathSourceId={null}
        pathTargetId={null}
        onPathSource={noop}
        onPathTarget={noop}
        egoDiffRequest={null}
        onEgoDiffRequestConsumed={noop}
        searchAroundRequest={null}
        onSearchAroundRequestConsumed={noop}
        externalOverlayToggle={null}
        onExternalOverlayToggleConsumed={noop}
        fitRequestToken={0}
      />,
    );

    await waitFor(() => {
      expect(graphWorkbench).toHaveBeenCalled();
    });
    await user.click(screen.getByTestId("overlay-centrality"));
    await user.click(screen.getByTestId("rail-tab-centrality"));
    const table = await screen.findByTestId("centrality-table");
    expect(within(table).getByText("0.4200")).toBeInTheDocument();
    expect(client.graphCentrality).not.toHaveBeenCalled();
  });
});
