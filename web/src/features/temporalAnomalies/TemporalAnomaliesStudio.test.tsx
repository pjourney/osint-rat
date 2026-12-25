import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { TemporalAnomalyView } from "../../api/types";
import { TemporalAnomaliesStudio } from "./TemporalAnomaliesStudio";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>("../../api/client");
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

function viewFixture(): TemporalAnomalyView {
  return {
    investigation_id: "case-1",
    case_name: "Demo",
    effective_marking: "tlp:green",
    bucket: "day",
    window: 7,
    z_threshold: 2,
    min_events: 2,
    max_anomalies: 50,
    entity_kinds: [],
    provenances: [],
    window_start: "2024-01-01T00:00:00Z",
    window_end: "2024-01-09T00:00:00Z",
    buckets: [
      {
        bucket_start: "2024-01-08T00:00:00Z",
        bucket_end: "2024-01-09T00:00:00Z",
        event_count: 8,
        relationship_count: 1,
        evidence_count: 1,
        total_count: 10,
        baseline_mean: 1,
        z_score: 6,
        anomaly_count: 1,
      },
    ],
    anomalies: [
      {
        id: "activity_burst:global:2024-01-08T00:00:00+00:00",
        kind: "activity_burst",
        severity: "critical",
        score: 6,
        explanation: "Global activity burst",
        bucket_start: "2024-01-08T00:00:00Z",
        bucket_end: "2024-01-09T00:00:00Z",
        baseline_mean: 1,
        baseline_stddev: 0,
        observed_count: 10,
        z_score: 6,
        provenance_mix: { collected: 2, external: 0, analyst: 0, analytical: 0, agent: 1 },
        entity_ids: ["alpha"],
        event_ids: ["e1"],
        relationship_ids: ["r1"],
        evidence_ids: ["s1"],
        scope: "global",
      },
    ],
    summary: {
      anomaly_count: 1,
      critical_count: 1,
      high_count: 0,
      medium_count: 0,
      low_count: 0,
      activity_burst_count: 1,
      dormancy_drop_count: 0,
      co_occurrence_spike_count: 0,
      relationship_surge_count: 0,
      bucket_count: 1,
      event_count: 8,
      relationship_count: 1,
      evidence_count: 1,
      total_count: 10,
      peak_z_score: 6,
    },
    available_entity_kinds: ["domain"],
    truncated: false,
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

describe("TemporalAnomaliesStudio", () => {
  it("renders the ranked feed, chart, inspector, and pivots", async () => {
    const user = userEvent.setup();
    const getTemporalAnomaliesStudio = vi.fn().mockResolvedValue(viewFixture());
    const onOpenDossier360 = vi.fn();
    const onOpenEgoNetwork = vi.fn();
    const onOpenTimeline = vi.fn();
    const onOpenTemporalReplay = vi.fn();
    render(
      <TemporalAnomaliesStudio
        client={{ getTemporalAnomaliesStudio } as unknown as ApiClient}
        caseId="case-1"
        caseMarking="tlp:green"
        selectedEntityId="alpha"
        onSelectEntity={vi.fn()}
        onOpenDossier360={onOpenDossier360}
        onOpenEgoNetwork={onOpenEgoNetwork}
        onOpenTimeline={onOpenTimeline}
        onOpenTemporalReplay={onOpenTemporalReplay}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("temporal-anomalies-kpis")).toHaveTextContent("1 anomalies");
    });
    expect(screen.getByTestId("temporal-anomalies-chart")).toBeInTheDocument();
    expect(screen.getByTestId("temporal-anomalies-inspector")).toHaveTextContent("Observed 10");
    expect(screen.getByTestId("temporal-anomalies-provenance")).toHaveTextContent("COL");
    expect(screen.getByTestId("temporal-anomalies-provenance")).toHaveTextContent("AI");
    await user.click(screen.getByTestId("temporal-anomalies-open-dossier"));
    expect(onOpenDossier360).toHaveBeenCalledWith("alpha");
    await user.click(screen.getByTestId("temporal-anomalies-open-ego"));
    expect(onOpenEgoNetwork).toHaveBeenCalledWith("alpha");
    await user.click(screen.getByTestId("temporal-anomalies-open-timeline"));
    expect(onOpenTimeline).toHaveBeenCalled();
    await user.click(screen.getByTestId("temporal-anomalies-open-replay"));
    expect(onOpenTemporalReplay).toHaveBeenCalled();
    await user.click(screen.getByTestId("temporal-anomalies-bucket-week"));
    await waitFor(() => {
      expect(getTemporalAnomaliesStudio).toHaveBeenCalledWith(
        "case-1",
        expect.objectContaining({ bucket: "week" }),
      );
    });
  });
});
