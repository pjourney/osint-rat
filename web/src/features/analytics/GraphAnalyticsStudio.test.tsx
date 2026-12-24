import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type {
  BridgesReport,
  CentralityReport,
  CommunityReport,
  CyclesReport,
  Entity,
  MotifsReport,
  ShortestPathsReport,
} from "../../api/types";
import { GraphAnalyticsStudio } from "./GraphAnalyticsStudio";

const entities: Entity[] = [
  {
    id: "e1",
    investigation_id: "c1",
    seq: 1,
    kind: "person",
    value: "Alice",
    label: "Alice",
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
    kind: "domain",
    value: "example.com",
    label: "Example",
    notes: "",
    provenance: "analyst",
    fields: [],
    source_ids: [],
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
  },
];

const centrality: CentralityReport = {
  entities: [
    {
      entity_id: "e1",
      reference: "E-1",
      kind: "person",
      value: "Alice",
      label: "Alice",
      degree: 4,
      pagerank: 0.42,
      betweenness: 0.2,
      core_number: 2,
    },
    {
      entity_id: "e2",
      reference: "E-2",
      kind: "domain",
      value: "example.com",
      label: "Example",
      degree: 2,
      pagerank: 0.18,
      betweenness: 0.05,
      core_number: 1,
    },
  ],
  entity_count: 2,
  edge_count: 3,
  max_core: 2,
  iterations: 8,
  converged: true,
};

const communities: CommunityReport = {
  communities: [
    {
      id: 0,
      members: [
        {
          entity_id: "e1",
          reference: "E-1",
          kind: "person",
          value: "Alice",
          label: "Alice",
        },
        {
          entity_id: "e2",
          reference: "E-2",
          kind: "domain",
          value: "example.com",
          label: "Example",
        },
      ],
      internal_edges: 1,
      external_edges: 0,
      conductance: 0,
    },
  ],
  modularity: 0.25,
  entity_count: 2,
  edge_count: 3,
  converged: true,
};

const bridges: BridgesReport = {
  bridges: [
    {
      relationship_id: "r1",
      from_id: "e1",
      to_id: "e2",
      relationship_kind: "associated_with",
      split_sizes: [1, 1],
    },
  ],
  articulation_points: [
    {
      entity_id: "e1",
      kind: "person",
      value: "Alice",
      degree: 4,
      components_created: 2,
    },
  ],
};

const motifs: MotifsReport = {
  triangles: [
    {
      entity_ids: ["e1", "e2", "e9"],
      entities: [],
      relationship_ids: ["r1", "r2", "r3"],
      relationship_kinds: ["associated_with", "mentions", "resolves_to"],
    },
  ],
  stars: [],
  shared_pivots: [],
  truncated: false,
  max_motifs: 25,
  min_star_degree: 3,
  min_shared_pivots: 2,
};

const cycles: CyclesReport = {
  cycles: [
    {
      entity_ids: ["e1", "e2"],
      entities: [],
      relationship_ids: ["r1", "r2"],
      length: 2,
      directed: false,
    },
  ],
  truncated: false,
  directed: true,
  max_cycle_len: 5,
  max_cycles: 25,
};

const pathReport: ShortestPathsReport = {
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
          relationship_kind: "associated_with",
          confidence: "high",
          provenance: "collected",
          reversed: false,
        },
      ],
    },
  ],
};

function createClient(overrides: Partial<ApiClient> = {}): ApiClient {
  return {
    graphCentrality: vi.fn(async () => centrality),
    graphCommunities: vi.fn(async () => communities),
    graphBridges: vi.fn(async () => bridges),
    graphMotifs: vi.fn(async () => motifs),
    graphCycles: vi.fn(async () => cycles),
    graphPath: vi.fn(async () => pathReport),
    ...overrides,
  } as unknown as ApiClient;
}

describe("GraphAnalyticsStudio", () => {
  it("loads telemetry and key-player leaderboard under the TLP ceiling", async () => {
    const client = createClient();
    const onSelectEntity = vi.fn();
    const onOpenInGraph = vi.fn();
    render(
      <GraphAnalyticsStudio
        client={client}
        caseId="c1"
        entities={entities}
        caseMarking="tlp:green"
        onSelectEntity={onSelectEntity}
        onOpenInGraph={onOpenInGraph}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId("analytics-telemetry-nodes")).toHaveTextContent("2");
    });
    expect(screen.getByTestId("analytics-telemetry-top")).toHaveTextContent("Alice");
    expect(screen.getByTestId("analytics-telemetry-bridges")).toHaveTextContent("1 / 1");
    expect(screen.getByTestId("analytics-telemetry-motifs")).toHaveTextContent("2");
    expect(client.graphCentrality).toHaveBeenCalledWith(
      "c1",
      expect.objectContaining({ maxMarking: "tlp:green", top: 50 }),
    );
    expect(screen.getByTestId("analytics-articulation-badge-e1")).toBeInTheDocument();

    await userEvent.click(screen.getByTestId("analytics-inspect-e1"));
    expect(onSelectEntity).toHaveBeenCalledWith("e1");
    await userEvent.click(screen.getByTestId("analytics-graph-e1"));
    expect(onOpenInGraph).toHaveBeenCalledWith("e1");
  });

  it("runs shortest-path search and highlights path entities", async () => {
    const client = createClient();
    const onHighlightInGraph = vi.fn();
    render(
      <GraphAnalyticsStudio
        client={client}
        caseId="c1"
        entities={entities}
        onSelectEntity={vi.fn()}
        onHighlightInGraph={onHighlightInGraph}
      />,
    );

    await waitFor(() => expect(screen.getByTestId("analytics-panel-paths")).toBeInTheDocument());
    await userEvent.click(screen.getByTestId("analytics-panel-paths"));
    await userEvent.selectOptions(screen.getByTestId("analytics-path-from"), "e1");
    await userEvent.selectOptions(screen.getByTestId("analytics-path-to"), "e2");
    await userEvent.click(screen.getByTestId("analytics-path-run"));

    await waitFor(() => expect(screen.getByTestId("analytics-path-result")).toBeInTheDocument());
    expect(client.graphPath).toHaveBeenCalledWith(
      "c1",
      "e1",
      "e2",
      expect.objectContaining({ maxMarking: "tlp:clear", directed: false }),
    );
    await userEvent.click(screen.getByTestId("analytics-highlight-path"));
    expect(onHighlightInGraph).toHaveBeenCalledWith(["e1", "e2"]);

    await userEvent.click(screen.getByTestId("analytics-highlight-bridge-r1"));
    expect(onHighlightInGraph).toHaveBeenCalledWith(["e1", "e2"]);
  });

  it("highlights communities and motif subgraphs", async () => {
    const client = createClient();
    const onHighlightInGraph = vi.fn();
    render(
      <GraphAnalyticsStudio
        client={client}
        caseId="c1"
        entities={entities}
        onSelectEntity={vi.fn()}
        onHighlightInGraph={onHighlightInGraph}
      />,
    );

    await waitFor(() => expect(screen.getByTestId("graph-analytics-studio")).toBeInTheDocument());
    await userEvent.click(screen.getByTestId("analytics-panel-communities"));
    await waitFor(() =>
      expect(screen.getByTestId("analytics-highlight-community-0")).toBeInTheDocument(),
    );
    await userEvent.click(screen.getByTestId("analytics-highlight-community-0"));
    expect(onHighlightInGraph).toHaveBeenCalledWith(["e1", "e2"]);

    const motifButton = screen.getByTestId(
      "analytics-highlight-motif-triangle-0-e1-e2-e9",
    );
    await userEvent.click(motifButton);
    expect(onHighlightInGraph).toHaveBeenCalledWith(["e1", "e2", "e9"]);
  });

  it("surfaces load errors", async () => {
    const client = createClient({
      graphCentrality: vi.fn(async () => {
        throw new Error("centrality unavailable");
      }),
    });
    render(
      <GraphAnalyticsStudio
        client={client}
        caseId="c1"
        entities={entities}
        onSelectEntity={vi.fn()}
      />,
    );
    await waitFor(() => expect(screen.getByTestId("analytics-error")).toBeInTheDocument());
    expect(screen.getByTestId("analytics-error")).toHaveTextContent("centrality unavailable");
  });
});
