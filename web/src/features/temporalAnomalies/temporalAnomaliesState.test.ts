import { describe, expect, it, vi } from "vitest";
import type { TemporalAnomaly, TemporalAnomalyView } from "../../api/types";
import {
  buildAnomalyChartBars,
  createInitialTemporalAnomaliesState,
  filterAnomalies,
  formatTemporalAnomaliesCsv,
  formatTemporalAnomaliesJson,
  formatTemporalAnomaliesMarkdown,
  sortAnomalies,
  temporalAnomaliesExportFilename,
  toTemporalAnomalyQuery,
} from "./temporalAnomaliesState";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>("../../api/client");
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

function anomalyFixture(partial: Partial<TemporalAnomaly> & Pick<TemporalAnomaly, "id" | "severity" | "score">): TemporalAnomaly {
  return {
    kind: "activity_burst",
    explanation: "burst",
    bucket_start: "2024-01-08T00:00:00Z",
    bucket_end: "2024-01-09T00:00:00Z",
    baseline_mean: 1,
    baseline_stddev: 0,
    observed_count: 8,
    z_score: partial.score,
    provenance_mix: { collected: 1, external: 0, analyst: 0, analytical: 0, agent: 2 },
    entity_ids: ["alpha"],
    event_ids: ["e1"],
    relationship_ids: [],
    evidence_ids: [],
    scope: "global",
    ...partial,
  };
}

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
        bucket_start: "2024-01-01T00:00:00Z",
        bucket_end: "2024-01-02T00:00:00Z",
        event_count: 1,
        relationship_count: 0,
        evidence_count: 0,
        total_count: 1,
        baseline_mean: 0,
        z_score: 0,
        anomaly_count: 0,
      },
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
      anomalyFixture({ id: "low", severity: "low", score: 2.1 }),
      anomalyFixture({
        id: "crit",
        severity: "critical",
        score: 6,
        kind: "co_occurrence_spike",
        bucket_start: "2024-01-08T00:00:00Z",
      }),
    ],
    summary: {
      anomaly_count: 2,
      critical_count: 1,
      high_count: 0,
      medium_count: 0,
      low_count: 1,
      activity_burst_count: 1,
      dormancy_drop_count: 0,
      co_occurrence_spike_count: 1,
      relationship_surge_count: 0,
      bucket_count: 2,
      event_count: 9,
      relationship_count: 1,
      evidence_count: 1,
      total_count: 11,
      peak_z_score: 6,
    },
    available_entity_kinds: ["domain"],
    truncated: false,
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

describe("temporalAnomaliesState", () => {
  it("sorts by severity then score then id", () => {
    const sorted = sortAnomalies(viewFixture().anomalies);
    expect(sorted.map((row) => row.id)).toEqual(["crit", "low"]);
  });

  it("filters by kind, severity, provenance, and selected bucket", () => {
    const state = createInitialTemporalAnomaliesState("tlp:green");
    const filtered = filterAnomalies(viewFixture().anomalies, {
      ...state,
      kindFilter: "co_occurrence_spike",
      selectedBucketStart: "2024-01-08T00:00:00Z",
    });
    expect(filtered).toHaveLength(1);
    expect(filtered[0]?.id).toBe("crit");
    const provenanceFiltered = filterAnomalies(
      [
        anomalyFixture({
          id: "col-only",
          severity: "high",
          score: 3.2,
          provenance_mix: { collected: 2, external: 0, analyst: 0, analytical: 0, agent: 0 },
        }),
        anomalyFixture({
          id: "ai-only",
          severity: "high",
          score: 3.1,
          provenance_mix: { collected: 0, external: 0, analyst: 0, analytical: 0, agent: 1 },
        }),
      ],
      { ...state, provenanceFilter: "AI" },
    );
    expect(provenanceFiltered.map((row) => row.id)).toEqual(["ai-only"]);
  });

  it("exports deterministic JSON, CSV, and Markdown briefings", () => {
    const view = viewFixture();
    expect(formatTemporalAnomaliesJson(view)).toContain("\"case_name\": \"Demo\"");
    expect(formatTemporalAnomaliesCsv(view).split("\n")[0]).toContain("severity");
    expect(formatTemporalAnomaliesMarkdown(view)).toContain("Temporal Anomaly Briefing");
    expect(temporalAnomaliesExportFilename("case-1", "md")).toBe("temporal-anomalies-case-1.md");
  });

  it("builds chart bars and query params from UI state", () => {
    const view = viewFixture();
    const bars = buildAnomalyChartBars(view, "2024-01-08T00:00:00Z");
    expect(bars).toHaveLength(2);
    expect(bars[1]?.selected).toBe(true);
    const query = toTemporalAnomalyQuery(createInitialTemporalAnomaliesState("tlp:green"), {
      asOf: "2024-01-09T00:00:00Z",
    });
    expect(query.bucket).toBe("day");
    expect(query.marking_ceiling).toBe("tlp:green");
    expect(query.as_of).toBe("2024-01-09T00:00:00Z");
    const provenanceQuery = toTemporalAnomalyQuery(
      { ...createInitialTemporalAnomaliesState("tlp:green"), provenanceFilter: "AI" },
      {},
    );
    expect(provenanceQuery.provenance).toBe("agent");
  });
});
