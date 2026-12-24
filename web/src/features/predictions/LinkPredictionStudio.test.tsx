import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { Entity, LinkPredictionReport, PredictedLink } from "../../api/types";
import { LinkPredictionStudio } from "./LinkPredictionStudio";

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
    label: "Edge IP",
    notes: "",
    provenance: "analyst",
    fields: [],
    source_ids: [],
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
  },
];

const strongLead: PredictedLink = {
  from_id: "e1",
  to_id: "e2",
  from_label: "Example",
  to_label: "Edge IP",
  from_kind: "domain",
  to_kind: "ip",
  adamic_adar: 2.1,
  jaccard: 0.66,
  common_neighbors: 3,
  preferential_attachment: 12,
  shared_neighbor_ids: ["e9", "e8"],
  shared_neighbor_labels: ["Pivot Nine", "Pivot Eight"],
  provenance: "ANL",
  rationale: "3 shared neighbors: Pivot Nine, Pivot Eight",
};

const predictReport: LinkPredictionReport = {
  predictions: [strongLead],
  entity_id: null,
  min_common_neighbors: 1,
  limit: 20,
  rank_by: "adamic_adar",
  candidate_count: 1,
  analytical_lead_only: true,
  never_auto_link: true,
  never_writes_store: true,
};

function createClient(overrides: Partial<ApiClient> = {}): ApiClient {
  return {
    graphPredict: vi.fn(async () => predictReport),
    createHypothesis: vi.fn(async () => ({
      id: "h1",
      investigation_id: "c1",
      seq: 7,
      title: "Missing link",
      statement: "statement",
      status: "open",
      marking: "tlp:clear",
      provenance: "analyst",
      created_at: "2024-01-01T00:00:00Z",
      updated_at: "2024-01-01T00:00:00Z",
    })),
    ...overrides,
  } as unknown as ApiClient;
}

describe("LinkPredictionStudio", () => {
  it("renders telemetry, ranked lead, and invariant badge", async () => {
    const graphPredict = vi.fn(async () => predictReport);
    render(
      <LinkPredictionStudio
        client={createClient({ graphPredict })}
        caseId="c1"
        entities={entities}
        onSelectEntity={vi.fn()}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId("link-prediction-studio")).toBeInTheDocument();
    });
    expect(screen.getByTestId("predict-anl-badge")).toHaveTextContent("ANL · Lead Only · No Auto-Link");
    expect(screen.getByTestId("predict-telemetry")).toHaveTextContent("Candidates");
    expect(screen.getByTestId("predict-telemetry")).toHaveTextContent("1");
    expect(screen.getByTestId("predict-card-e1:e2")).toBeInTheDocument();
    expect(screen.getByTestId("predict-tier-e1:e2")).toHaveTextContent("Strong");
    expect(screen.getByTestId("predict-metrics-e1:e2")).toHaveTextContent("Adamic–Adar");
    expect(screen.getByTestId("predict-metrics-e1:e2")).toHaveTextContent("Preferential attachment");
    expect(screen.getByTestId("predict-invariants")).toHaveTextContent("never_writes_store=true");
    expect(graphPredict).toHaveBeenCalledWith(
      "c1",
      expect.objectContaining({
        minCommon: 1,
        limit: 20,
        maxMarking: "tlp:clear",
      }),
    );
  });

  it("inspects shared neighbors, highlights pair, and drafts ACH hypothesis", async () => {
    const user = userEvent.setup();
    const onSelectEntity = vi.fn();
    const onHighlightInGraph = vi.fn();
    const onOpenHypotheses = vi.fn();
    const createHypothesis = vi.fn(async () => ({
      id: "h1",
      investigation_id: "c1",
      seq: 7,
      title: "Missing link: Example ↔ Edge IP",
      statement: "statement",
      status: "open" as const,
      marking: "tlp:clear" as const,
      provenance: "analyst" as const,
      created_at: "2024-01-01T00:00:00Z",
      updated_at: "2024-01-01T00:00:00Z",
    }));

    render(
      <LinkPredictionStudio
        client={createClient({ createHypothesis })}
        caseId="c1"
        entities={entities}
        onSelectEntity={onSelectEntity}
        onHighlightInGraph={onHighlightInGraph}
        onOpenHypotheses={onOpenHypotheses}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId("predict-card-e1:e2")).toBeInTheDocument();
    });

    await user.click(screen.getByTestId("predict-neighbor-e9"));
    expect(onSelectEntity).toHaveBeenCalledWith("e9");

    await user.click(screen.getByTestId("predict-inspect-a-e1:e2"));
    expect(onSelectEntity).toHaveBeenCalledWith("e1");

    await user.click(screen.getByTestId("predict-highlight-e1:e2"));
    expect(onHighlightInGraph).toHaveBeenCalledWith(["e1", "e2", "e9", "e8"]);

    await user.click(screen.getByTestId("predict-draft-e1:e2"));
    expect(screen.getByTestId("predict-ach-drawer")).toBeInTheDocument();
    expect(screen.getByTestId("predict-ach-title-input")).toHaveValue(
      "Missing link: Example ↔ Edge IP",
    );
    expect(
      (screen.getByTestId("predict-ach-statement-input") as HTMLTextAreaElement).value,
    ).toContain("Pivot Nine, Pivot Eight");

    await user.click(screen.getByTestId("predict-ach-submit"));
    await waitFor(() => {
      expect(createHypothesis).toHaveBeenCalledWith(
        "c1",
        expect.objectContaining({
          title: "Missing link: Example ↔ Edge IP",
        }),
      );
    });
    expect(screen.getByTestId("predict-ach-success")).toHaveTextContent("H-7");
    await user.click(screen.getByTestId("predict-ach-open-hypotheses"));
    expect(onOpenHypotheses).toHaveBeenCalled();
  });

  it("passes marking ceiling and limit to graphPredict on refresh", async () => {
    const user = userEvent.setup();
    const graphPredict = vi.fn(async () => predictReport);
    render(
      <LinkPredictionStudio
        client={createClient({ graphPredict })}
        caseId="c1"
        entities={entities}
        caseMarking="tlp:green"
        onSelectEntity={vi.fn()}
      />,
    );

    await waitFor(() => {
      expect(graphPredict).toHaveBeenCalled();
    });
    await user.selectOptions(screen.getByTestId("predict-ceiling"), "tlp:amber");
    await user.selectOptions(screen.getByTestId("predict-limit"), "50");
    await user.click(screen.getByTestId("predict-refresh"));
    await waitFor(() => {
      expect(graphPredict).toHaveBeenCalledWith(
        "c1",
        expect.objectContaining({
          maxMarking: "tlp:amber",
          limit: 50,
        }),
      );
    });
  });
});
