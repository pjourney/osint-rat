import { describe, expect, it } from "vitest";
import type {
  BurstWindow,
  CoOccurrenceReport,
  PatternOfLifeReport,
} from "../../api/types";
import {
  buildCadenceMatrix,
  cadenceCellAriaLabel,
  classifyAndSortBursts,
  classifyBurstSeverity,
  computePolTelemetry,
  createInitialPolUiState,
  detectQuietWindows,
  formatTimezoneOffset,
  intensityBucket,
  normalizeHourOfWeek,
  rankCoOccurrencePairs,
  selectCadenceCell,
  setPolEntityId,
} from "./polState";

function emptyHourOfWeek(): number[][] {
  return Array.from({ length: 7 }, () => Array.from({ length: 24 }, () => 0));
}

function samplePol(overrides: Partial<PatternOfLifeReport> = {}): PatternOfLifeReport {
  const hourOfWeek = emptyHourOfWeek();
  hourOfWeek[0]![14] = 8;
  hourOfWeek[0]![15] = 4;
  hourOfWeek[2]![10] = 2;
  return {
    entity_id: null,
    tz_offset_minutes: 0,
    observation_count: 14,
    hour_of_day: Array.from({ length: 24 }, (_, hour) => (hour === 14 ? 8 : 0)),
    day_of_week: [12, 0, 2, 0, 0, 0, 0],
    hour_of_week: hourOfWeek,
    peak_hours: [14],
    peak_days: [0],
    active_span: {
      first: "2024-01-01T00:00:00Z",
      last: "2024-01-10T00:00:00Z",
      total_observations: 14,
      active_days: 3,
    },
    cadence_entropy_bits: 1.1,
    quiet_gaps: [],
    bursts: [],
    analytical_lead_only: true,
    ...overrides,
  };
}

describe("formatTimezoneOffset", () => {
  it("formats named and custom offsets", () => {
    expect(formatTimezoneOffset(0)).toBe("UTC");
    expect(formatTimezoneOffset(-300)).toBe("UTC-5 (EST)");
    expect(formatTimezoneOffset(-420)).toBe("UTC-7 (MST)");
    expect(formatTimezoneOffset(-480)).toBe("UTC-8 (PST)");
    expect(formatTimezoneOffset(60)).toBe("UTC+1");
    expect(formatTimezoneOffset(330)).toBe("UTC+5:30");
    expect(formatTimezoneOffset(-90)).toBe("UTC-1:30");
  });
});

describe("normalizeHourOfWeek / intensityBucket", () => {
  it("pads malformed grids and clamps negatives", () => {
    const actual = normalizeHourOfWeek([[1, -3], []]);
    expect(actual).toHaveLength(7);
    expect(actual[0]).toHaveLength(24);
    expect(actual[0]![0]).toBe(1);
    expect(actual[0]![1]).toBe(0);
    expect(actual[1]![0]).toBe(0);
  });

  it("maps counts into deterministic 0..4 buckets", () => {
    expect(intensityBucket(0, 10)).toBe(0);
    expect(intensityBucket(1, 10)).toBe(1);
    expect(intensityBucket(3, 10)).toBe(2);
    expect(intensityBucket(6, 10)).toBe(3);
    expect(intensityBucket(10, 10)).toBe(4);
    expect(intensityBucket(5, 0)).toBe(0);
  });
});

describe("buildCadenceMatrix", () => {
  it("builds 7×24 cells, peak slot, and quiet windows", () => {
    const matrix = buildCadenceMatrix(samplePol());
    expect(matrix.cells).toHaveLength(7);
    expect(matrix.cells[0]).toHaveLength(24);
    expect(matrix.maxCount).toBe(8);
    expect(matrix.peak).toMatchObject({ day: 0, hour: 14, count: 8, intensity: 4 });
    expect(matrix.cells[0]![15]?.intensity).toBe(2);
    expect(matrix.cells[2]![10]?.intensity).toBe(1);
    expect(matrix.quietWindows.length).toBeGreaterThan(0);
    expect(matrix.quietWindows[0]?.lengthHours).toBeGreaterThanOrEqual(3);
    const aria = cadenceCellAriaLabel(matrix.peak!);
    expect(aria).toContain("Mon");
    expect(aria).toContain("14:00");
    expect(aria).toContain("intensity 4 of 4");
  });

  it("handles null report", () => {
    const matrix = buildCadenceMatrix(null);
    expect(matrix.maxCount).toBe(0);
    expect(matrix.peak).toBeNull();
    expect(matrix.quietWindows.every((window) => window.lengthHours >= 3)).toBe(true);
  });

  it("tie-breaks peak by earliest day then hour", () => {
    const hourOfWeek = emptyHourOfWeek();
    hourOfWeek[3]![5] = 5;
    hourOfWeek[1]![20] = 5;
    const matrix = buildCadenceMatrix(samplePol({ hour_of_week: hourOfWeek }));
    expect(matrix.peak).toMatchObject({ day: 1, hour: 20, count: 5 });
  });
});

describe("detectQuietWindows", () => {
  it("requires at least three consecutive quiet hours", () => {
    const matrix = buildCadenceMatrix(samplePol());
    const short = detectQuietWindows(
      matrix.cells.map((row, day) =>
        row.map((cell, hour) => ({
          ...cell,
          count: day === 0 && hour >= 0 && hour < 2 ? 0 : 1,
        })),
      ),
    );
    expect(short.some((window) => window.day === 0 && window.lengthHours === 2)).toBe(
      false,
    );
  });
});

describe("classifyAndSortBursts", () => {
  it("classifies severity bands and sorts Extreme → High → Elevated", () => {
    expect(classifyBurstSeverity(3.1)).toBe("Extreme");
    expect(classifyBurstSeverity(2.7)).toBe("High");
    expect(classifyBurstSeverity(1.8)).toBe("Elevated");
    expect(classifyBurstSeverity(Number.NaN)).toBe("Elevated");

    const bursts: BurstWindow[] = [
      {
        bucket_start: "2024-01-03T00:00:00Z",
        bucket_end: "2024-01-04T00:00:00Z",
        count: 4,
        baseline_mean: 1,
        z_score: 1.9,
        entity_ids: ["a"],
      },
      {
        bucket_start: "2024-01-01T00:00:00Z",
        bucket_end: "2024-01-02T00:00:00Z",
        count: 9,
        baseline_mean: 1,
        z_score: 3.5,
        entity_ids: ["b"],
      },
      {
        bucket_start: "2024-01-02T00:00:00Z",
        bucket_end: "2024-01-03T00:00:00Z",
        count: 6,
        baseline_mean: 1,
        z_score: 2.6,
        entity_ids: ["c"],
      },
      {
        bucket_start: "2024-01-05T00:00:00Z",
        bucket_end: "2024-01-06T00:00:00Z",
        count: 8,
        baseline_mean: 1,
        z_score: 3.5,
        entity_ids: ["d"],
      },
    ];
    const ranked = classifyAndSortBursts(bursts);
    expect(ranked.map((row) => row.severity)).toEqual([
      "Extreme",
      "Extreme",
      "High",
      "Elevated",
    ]);
    expect(ranked[0]?.burst.bucket_start).toBe("2024-01-01T00:00:00Z");
    expect(ranked[1]?.burst.bucket_start).toBe("2024-01-05T00:00:00Z");
  });
});

describe("rankCoOccurrencePairs", () => {
  it("filters, sorts by count then pair ids, and normalizes strength", () => {
    const report: CoOccurrenceReport = {
      window_secs: 3600,
      min_co_occurrences: 2,
      pair_count: 3,
      pairs: [
        {
          entity_a: "e2",
          entity_b: "e3",
          co_occurrence_count: 2,
          entity_a_count: 3,
          entity_b_count: 3,
          jaccard: 0.4,
          first_co_occurrence: "2024-01-01T00:00:00Z",
          last_co_occurrence: "2024-01-02T00:00:00Z",
          min_delta_secs: 10,
          sample_timestamps: ["2024-01-01T00:00:00Z"],
        },
        {
          entity_a: "e1",
          entity_b: "e9",
          co_occurrence_count: 5,
          entity_a_count: 6,
          entity_b_count: 5,
          jaccard: 0.7,
          first_co_occurrence: "2024-01-01T00:00:00Z",
          last_co_occurrence: "2024-01-03T00:00:00Z",
          min_delta_secs: 5,
          sample_timestamps: ["2024-01-01T00:00:00Z", "2024-01-02T00:00:00Z"],
        },
        {
          entity_a: "e1",
          entity_b: "e2",
          co_occurrence_count: 5,
          entity_a_count: 6,
          entity_b_count: 4,
          jaccard: 0.6,
          first_co_occurrence: "2024-01-01T00:00:00Z",
          last_co_occurrence: "2024-01-02T00:00:00Z",
          min_delta_secs: 8,
          sample_timestamps: ["2024-01-01T00:00:00Z"],
        },
      ],
      analytical_lead_only: true,
      never_auto_link: true,
      never_writes_store: true,
    };
    const ranked = rankCoOccurrencePairs(report, 3);
    expect(ranked).toHaveLength(2);
    expect(ranked[0]?.pair.entity_a).toBe("e1");
    expect(ranked[0]?.pair.entity_b).toBe("e2");
    expect(ranked[1]?.pair.entity_b).toBe("e9");
    expect(ranked[0]?.strengthPercent).toBe(100);
    expect(ranked[1]?.strengthPercent).toBe(100);
    expect(rankCoOccurrencePairs(null)).toEqual([]);
  });
});

describe("computePolTelemetry / ui state", () => {
  it("computes telemetry strip values", () => {
    const pol = samplePol({
      bursts: [
        {
          bucket_start: "2024-01-01T00:00:00Z",
          bucket_end: "2024-01-02T00:00:00Z",
          count: 8,
          baseline_mean: 1,
          z_score: 3,
          entity_ids: [],
        },
      ],
    });
    const matrix = buildCadenceMatrix(pol);
    const telemetry = computePolTelemetry(
      pol,
      {
        window_secs: 3600,
        min_co_occurrences: 2,
        pair_count: 4,
        pairs: [],
        analytical_lead_only: true,
        never_auto_link: true,
        never_writes_store: true,
      },
      matrix,
    );
    expect(telemetry).toEqual({
      totalTimedEvents: 14,
      peakCadenceSlot: "Mon 14:00",
      anomalousBursts: 1,
      coOccurringPairs: 4,
    });
  });

  it("toggles selected cadence cell", () => {
    let state = createInitialPolUiState();
    state = setPolEntityId(state, "e1");
    expect(state.entityId).toBe("e1");
    state = selectCadenceCell(state, 0, 14);
    expect(state.selectedCell).toEqual({ day: 0, hour: 14 });
    state = selectCadenceCell(state, 0, 14);
    expect(state.selectedCell).toBeNull();
  });
});
