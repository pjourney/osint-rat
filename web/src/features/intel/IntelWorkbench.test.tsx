import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type {
  CoOccurrenceReport,
  Entity,
  PatternOfLifeReport,
  PivotReport,
} from "../../api/types";
import { ActivityHeatmap } from "./Heatmap";
import { IntelWorkbench } from "./IntelWorkbench";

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
];

const pol: PatternOfLifeReport = {
  entity_id: null,
  tz_offset_minutes: 0,
  observation_count: 12,
  hour_of_day: Array.from({ length: 24 }, (_, i) => (i === 14 ? 5 : 0)),
  day_of_week: [1, 2, 3, 1, 0, 0, 5],
  hour_of_week: Array.from({ length: 7 }, (_, day) =>
    Array.from({ length: 24 }, (__, hour) => (day === 0 && hour === 14 ? 4 : 0)),
  ),
  peak_hours: [14],
  peak_days: [0],
  active_span: {
    first: "2024-01-01T00:00:00Z",
    last: "2024-01-10T00:00:00Z",
    total_observations: 12,
    active_days: 4,
  },
  cadence_entropy_bits: 1.25,
  quiet_gaps: [
    {
      start: "2024-01-02T00:00:00Z",
      end: "2024-01-05T00:00:00Z",
      duration_secs: 259200,
    },
  ],
  bursts: [
    {
      bucket_start: "2024-01-08T00:00:00Z",
      bucket_end: "2024-01-09T00:00:00Z",
      count: 8,
      baseline_mean: 1.2,
      z_score: 3.4,
      entity_ids: ["e1"],
    },
  ],
  analytical_lead_only: true,
};

const cooccur: CoOccurrenceReport = {
  window_secs: 3600,
  min_co_occurrences: 2,
  pair_count: 1,
  pairs: [
    {
      entity_a: "e1",
      entity_b: "e2",
      co_occurrence_count: 4,
      entity_a_count: 6,
      entity_b_count: 5,
      jaccard: 0.5,
      first_co_occurrence: "2024-01-01T00:00:00Z",
      last_co_occurrence: "2024-01-03T00:00:00Z",
      min_delta_secs: 120,
      sample_timestamps: ["2024-01-01T00:00:00Z"],
    },
  ],
  analytical_lead_only: true,
  never_auto_link: true,
  never_writes_store: true,
};

const pivot: PivotReport = {
  min_cases: 2,
  shared_keys: 1,
  clusters: [
    {
      kind: "domain",
      normalized_value: "example.com",
      case_count: 2,
      occurrences: [
        {
          investigation_id: "c1",
          investigation_name: "Local",
          entity_id: "e1",
          entity_seq: 1,
          entity_value: "example.com",
          entity_label: "Example",
        },
        {
          investigation_id: "c2",
          investigation_name: "Other",
          entity_id: "e9",
          entity_seq: 3,
          entity_value: "example.com",
          entity_label: "",
        },
      ],
    },
  ],
};

function createClient(overrides: Partial<ApiClient> = {}): ApiClient {
  return {
    patternOfLife: vi.fn(async () => pol),
    coOccurrence: vi.fn(async () => cooccur),
    pivotOverlaps: vi.fn(async () => pivot),
    pivotMatrix: vi.fn(async () => ({ cases: [], pairs: [], bridges: [] })),
    graphPredict: vi.fn(async () => ({
      predictions: [],
      entity_id: null,
      min_common_neighbors: 1,
      limit: 20,
      rank_by: "adamic_adar" as const,
      candidate_count: 0,
      analytical_lead_only: true as const,
      never_auto_link: true as const,
      never_writes_store: true as const,
    })),
    graphCentrality: vi.fn(async () => ({
      entities: [],
      entity_count: 0,
      edge_count: 0,
      max_core: 0,
      iterations: 0,
      converged: true,
    })),
    graphCommunities: vi.fn(async () => ({
      communities: [],
      modularity: 0,
      entity_count: 0,
      edge_count: 0,
      converged: true,
    })),
    graphBridges: vi.fn(async () => ({ bridges: [], articulation_points: [] })),
    graphMotifs: vi.fn(async () => ({
      triangles: [],
      stars: [],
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
    graphPath: vi.fn(async () => ({
      from_id: "e1",
      to_id: "e2",
      direction: "undirected" as const,
      max_hops: 8,
      paths: [],
    })),
    createHypothesis: vi.fn(async () => {
      throw new Error("unexpected createHypothesis");
    }),
    ...overrides,
  } as unknown as ApiClient;
}

describe("ActivityHeatmap", () => {
  it("renders 7×24 cells with counts", () => {
    render(<ActivityHeatmap hourOfWeek={pol.hour_of_week} />);
    expect(screen.getByTestId("pol-heatmap")).toBeInTheDocument();
    expect(screen.getByTestId("pol-cell-0-14")).toHaveAttribute("data-count", "4");
    expect(screen.getByTestId("pol-cell-1-0")).toHaveAttribute("data-count", "0");
  });
});

describe("IntelWorkbench", () => {
  it("hosts PatternOfLifeStudio for PoL and co-occurrence tabs", async () => {
    const user = userEvent.setup();
    const onSelectEntity = vi.fn();
    render(
      <IntelWorkbench
        client={createClient()}
        caseId="c1"
        entities={entities}
        onSelectEntity={onSelectEntity}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId("pol-studio")).toBeInTheDocument();
    });
    expect(screen.getByTestId("intel-pattern-pane")).toBeInTheDocument();
    expect(screen.getByTestId("pol-bursts")).toHaveTextContent("Extreme");
    expect(screen.getByTestId("cooccur-pair-e1-e2")).toBeInTheDocument();

    await user.click(screen.getByTestId("intel-tab-cooccur"));
    expect(screen.getByTestId("intel-cooccur-pane")).toBeInTheDocument();
    expect(screen.getByTestId("pol-studio")).toBeInTheDocument();

    await user.click(screen.getByTestId("cooccur-inspect-a-e1"));
    expect(onSelectEntity).toHaveBeenCalledWith("e1");
  });

  it("applies marking ceiling on cross-case pivot", async () => {
    const user = userEvent.setup();
    const pivotOverlaps = vi.fn(async () => pivot);
    const onSelectEntity = vi.fn();
    render(
      <IntelWorkbench
        client={createClient({ pivotOverlaps })}
        caseId="c1"
        entities={entities}
        caseMarking="tlp:green"
        onSelectEntity={onSelectEntity}
      />,
    );

    await user.click(screen.getByTestId("intel-tab-pivot"));
    await waitFor(() => {
      expect(screen.getByTestId("pivot-cluster-example.com")).toBeInTheDocument();
    });
    expect(pivotOverlaps).toHaveBeenCalledWith(
      expect.objectContaining({
        caseId: "c1",
        maxMarking: "tlp:green",
      }),
    );

    await user.selectOptions(screen.getByTestId("pivot-ceiling"), "tlp:amber");
    await user.click(screen.getByTestId("pivot-refresh"));
    await waitFor(() => {
      expect(pivotOverlaps).toHaveBeenCalledWith(
        expect.objectContaining({ maxMarking: "tlp:amber" }),
      );
    });

    await user.click(screen.getByTestId("pivot-local-e1"));
    expect(onSelectEntity).toHaveBeenCalledWith("e1");
  });

  it("hosts Graph Structural Analytics studio on Network Analytics tab", async () => {
    const user = userEvent.setup();
    const graphCentrality = vi.fn(async () => ({
      entities: [
        {
          entity_id: "e1",
          reference: "E-1",
          kind: "domain",
          value: "example.com",
          label: "Example",
          degree: 3,
          pagerank: 0.5,
          betweenness: 0.2,
          core_number: 2,
        },
      ],
      entity_count: 1,
      edge_count: 2,
      max_core: 2,
      iterations: 4,
      converged: true,
    }));
    const onHighlightInGraph = vi.fn();
    render(
      <IntelWorkbench
        client={createClient({ graphCentrality })}
        caseId="c1"
        entities={entities}
        caseMarking="tlp:amber"
        onSelectEntity={vi.fn()}
        onHighlightInGraph={onHighlightInGraph}
      />,
    );

    await user.click(screen.getByTestId("intel-tab-structure"));
    await waitFor(() => {
      expect(screen.getByTestId("intel-structure-pane")).toBeInTheDocument();
    });
    expect(screen.getByTestId("graph-analytics-studio")).toBeInTheDocument();
    await waitFor(() => {
      expect(graphCentrality).toHaveBeenCalledWith(
        "c1",
        expect.objectContaining({ maxMarking: "tlp:amber" }),
      );
    });
    expect(screen.getByTestId("analytics-telemetry-nodes")).toHaveTextContent("1");
  });

  it("hosts Link Prediction studio on Link Discovery tab", async () => {
    const user = userEvent.setup();
    const graphPredict = vi.fn(async () => ({
      predictions: [
        {
          from_id: "e1",
          to_id: "e2",
          from_label: "Example",
          to_label: "192.0.2.1",
          from_kind: "domain",
          to_kind: "ip",
          adamic_adar: 1.8,
          jaccard: 0.5,
          common_neighbors: 2,
          preferential_attachment: 6,
          shared_neighbor_ids: ["e9"],
          shared_neighbor_labels: ["Pivot"],
          provenance: "ANL" as const,
          rationale: "2 shared neighbors: Pivot",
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
    }));
    const onHighlightInGraph = vi.fn();
    render(
      <IntelWorkbench
        client={createClient({ graphPredict })}
        caseId="c1"
        entities={entities}
        onSelectEntity={vi.fn()}
        onHighlightInGraph={onHighlightInGraph}
      />,
    );

    await user.click(screen.getByTestId("intel-tab-predict"));
    await waitFor(() => {
      expect(screen.getByTestId("intel-predict-pane")).toBeInTheDocument();
    });
    expect(screen.getByTestId("link-prediction-studio")).toBeInTheDocument();
    await waitFor(() => {
      expect(screen.getByTestId("predict-card-e1:e2")).toBeInTheDocument();
    });
    await user.click(screen.getByTestId("predict-highlight-e1:e2"));
    expect(onHighlightInGraph).toHaveBeenCalledWith(["e1", "e2", "e9"]);
  });

  it("opens bridge matrix tab and forwards occurrence jumps", async () => {
    const user = userEvent.setup();
    const pivotMatrix = vi.fn(async () => ({
      cases: [
        {
          id: "c1",
          name: "Local",
          marking: "tlp:clear" as const,
          entity_count: 1,
          bridge_count: 1,
        },
        {
          id: "c2",
          name: "Other",
          marking: "tlp:green" as const,
          entity_count: 1,
          bridge_count: 1,
        },
      ],
      pairs: [
        {
          case_a_id: "c1",
          case_b_id: "c2",
          shared_count: 1,
          sample_keys: ["example.com"],
        },
      ],
      bridges: [
        {
          kind: "domain",
          canonical_key: "example.com",
          display_label: "example.com",
          case_count: 2,
          highest_marking: "tlp:green" as const,
          occurrences: [
            {
              investigation_id: "c2",
              investigation_name: "Other",
              investigation_marking: "tlp:green" as const,
              entity_id: "e9",
              short_ref: "E-3",
              entity_marking: "tlp:green" as const,
              provenance: "collected" as const,
            },
          ],
        },
      ],
    }));
    const onJumpToEntity = vi.fn();
    render(
      <IntelWorkbench
        client={createClient({ pivotMatrix })}
        caseId="c1"
        entities={entities}
        onSelectEntity={vi.fn()}
        onJumpToEntity={onJumpToEntity}
      />,
    );

    await user.click(screen.getByTestId("intel-tab-matrix"));
    await waitFor(() => {
      expect(screen.getByTestId("bridge-matrix-panel")).toBeInTheDocument();
    });
    await waitFor(() => {
      expect(screen.getByTestId("matrix-bridge-example.com")).toBeInTheDocument();
    });
    await user.click(screen.getByTestId("matrix-occ-e9"));
    expect(onJumpToEntity).toHaveBeenCalledWith({
      investigationId: "c2",
      entityId: "e9",
    });
  });
});
