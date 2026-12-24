import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type {
  CoOccurrenceReport,
  Entity,
  PatternOfLifeReport,
} from "../../api/types";
import { PatternOfLifeStudio } from "./PatternOfLifeStudio";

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
    {
      bucket_start: "2024-01-06T00:00:00Z",
      bucket_end: "2024-01-07T00:00:00Z",
      count: 5,
      baseline_mean: 1.2,
      z_score: 2.6,
      entity_ids: ["e2"],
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
      sample_timestamps: ["2024-01-01T00:00:00Z", "2024-01-02T12:00:00Z"],
    },
  ],
  analytical_lead_only: true,
  never_auto_link: true,
  never_writes_store: true,
};

function createClient(overrides: Partial<ApiClient> = {}): ApiClient {
  return {
    patternOfLife: vi.fn(async () => pol),
    coOccurrence: vi.fn(async () => cooccur),
    ...overrides,
  } as unknown as ApiClient;
}

describe("PatternOfLifeStudio", () => {
  it("loads telemetry, heatmap, bursts, and co-occurrence explorer", async () => {
    const user = userEvent.setup();
    const onSelectEntity = vi.fn();
    const onOpenInGraph = vi.fn();
    const client = createClient();
    render(
      <PatternOfLifeStudio
        client={client}
        caseId="c1"
        entities={entities}
        onSelectEntity={onSelectEntity}
        onOpenInGraph={onOpenInGraph}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId("pol-heatmap")).toBeInTheDocument();
    });
    expect(screen.getByTestId("pol-studio")).toBeInTheDocument();
    expect(screen.getByTestId("pol-kpi-Total Timed Events")).toHaveTextContent("12");
    expect(screen.getByTestId("pol-kpi-Peak Cadence Slot")).toHaveTextContent("Mon 14:00");
    expect(screen.getByTestId("pol-kpi-Anomalous Bursts Detected")).toHaveTextContent("2");
    expect(screen.getByTestId("pol-kpi-Co-Occurring Entity Pairs")).toHaveTextContent("1");
    expect(screen.getByTestId("pol-cell-0-14")).toHaveAttribute("data-intensity", "4");
    expect(screen.getByTestId("pol-bursts")).toHaveTextContent("Extreme");
    expect(screen.getByTestId("pol-bursts")).toHaveTextContent("High");
    expect(screen.getByTestId("cooccur-pair-e1-e2")).toBeInTheDocument();
    expect(screen.getByTestId("cooccur-strength-e1-e2")).toHaveAttribute(
      "aria-label",
      "Strength 100 percent",
    );

    await user.click(screen.getByTestId("pol-cell-0-14"));
    expect(screen.getByTestId("pol-cell-detail")).toHaveTextContent("Mon 14:00");
    expect(screen.getByTestId("pol-cell-detail")).toHaveTextContent("count=4");

    await user.click(screen.getByTestId("cooccur-inspect-a-e1"));
    expect(onSelectEntity).toHaveBeenCalledWith("e1");
    await user.click(screen.getByTestId("cooccur-graph-e1"));
    expect(onOpenInGraph).toHaveBeenCalledWith("e1");
  });

  it("passes analytical controls into API reloads", async () => {
    const user = userEvent.setup();
    const patternOfLife = vi.fn(async () => pol);
    const coOccurrence = vi.fn(async () => cooccur);
    render(
      <PatternOfLifeStudio
        client={createClient({ patternOfLife, coOccurrence })}
        caseId="c1"
        entities={entities}
        onSelectEntity={vi.fn()}
      />,
    );
    await waitFor(() => {
      expect(patternOfLife).toHaveBeenCalled();
    });

    await user.selectOptions(screen.getByTestId("pol-entity-filter"), "e1");
    await user.selectOptions(screen.getByTestId("pol-tz-offset"), "-300");
    await user.selectOptions(screen.getByTestId("pol-bucket-size"), "3600");
    await user.selectOptions(screen.getByTestId("pol-z-threshold"), "2.5");
    await user.selectOptions(screen.getByTestId("pol-cooccur-window"), "900");
    await user.selectOptions(screen.getByTestId("pol-min-cooccur"), "3");

    await waitFor(() => {
      expect(patternOfLife).toHaveBeenCalledWith(
        "c1",
        expect.objectContaining({
          entityId: "e1",
          tzOffsetMinutes: -300,
          bucketSecs: 3600,
          zThreshold: 2.5,
        }),
      );
    });
    await waitFor(() => {
      expect(coOccurrence).toHaveBeenCalledWith(
        "c1",
        expect.objectContaining({
          windowSecs: 900,
          minCount: 3,
          limit: 50,
        }),
      );
    });
  });

  it("surfaces load errors without crashing", async () => {
    render(
      <PatternOfLifeStudio
        client={createClient({
          patternOfLife: vi.fn(async () => {
            throw new Error("pol unavailable");
          }),
        })}
        caseId="c1"
        entities={entities}
        onSelectEntity={vi.fn()}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("pol-error")).toHaveTextContent("pol unavailable");
    });
  });
});
