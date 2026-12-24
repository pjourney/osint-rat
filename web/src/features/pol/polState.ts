/** Pure helpers for the Pattern-of-Life & Temporal Co-Occurrence Visual Studio. */

import type {
  BurstWindow,
  CoOccurrencePair,
  CoOccurrenceReport,
  PatternOfLifeReport,
  QuietGap,
} from "../../api/types";

export type IntensityBucket = 0 | 1 | 2 | 3 | 4;

export type BurstSeverity = "Elevated" | "High" | "Extreme";

export type BucketSizeOption = 3600 | 21600 | 86400;
export type ZThresholdOption = 1.5 | 2.0 | 2.5 | 3.0;
export type CoOccurWindowOption = 900 | 3600 | 21600 | 86400;
export type MinCoOccurOption = 2 | 3 | 5;

export type TzOffsetOption = {
  minutes: number;
  label: string;
};

export type CadenceCell = {
  day: number;
  hour: number;
  count: number;
  intensity: IntensityBucket;
  dayLabel: string;
  hourLabel: string;
};

export type CadenceMatrix = {
  cells: CadenceCell[][];
  maxCount: number;
  peak: CadenceCell | null;
  quietWindows: QuietWindow[];
};

export type QuietWindow = {
  day: number;
  startHour: number;
  endHour: number;
  lengthHours: number;
  dayLabel: string;
};

export type ClassifiedBurst = {
  burst: BurstWindow;
  severity: BurstSeverity;
};

export type RankedCoOccurrence = {
  pair: CoOccurrencePair;
  strengthPercent: number;
};

export type PolUiState = {
  entityId: string;
  tzOffsetMinutes: number;
  bucketSecs: BucketSizeOption;
  zThreshold: ZThresholdOption;
  windowSecs: CoOccurWindowOption;
  minCoOccurrences: MinCoOccurOption;
  selectedCell: { day: number; hour: number } | null;
};

export type PolTelemetry = {
  totalTimedEvents: number;
  peakCadenceSlot: string;
  anomalousBursts: number;
  coOccurringPairs: number;
};

export const DAY_LABELS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] as const;

export const BUCKET_SIZE_OPTIONS: Array<{ value: BucketSizeOption; label: string }> = [
  { value: 3600, label: "1h" },
  { value: 21600, label: "6h" },
  { value: 86400, label: "24h" },
];

export const Z_THRESHOLD_OPTIONS: Array<{ value: ZThresholdOption; label: string }> = [
  { value: 1.5, label: "1.5" },
  { value: 2.0, label: "2.0" },
  { value: 2.5, label: "2.5" },
  { value: 3.0, label: "3.0" },
];

export const CO_OCCUR_WINDOW_OPTIONS: Array<{ value: CoOccurWindowOption; label: string }> = [
  { value: 900, label: "15m" },
  { value: 3600, label: "1h" },
  { value: 21600, label: "6h" },
  { value: 86400, label: "24h" },
];

export const MIN_CO_OCCUR_OPTIONS: Array<{ value: MinCoOccurOption; label: string }> = [
  { value: 2, label: "2" },
  { value: 3, label: "3" },
  { value: 5, label: "5" },
];

export const TZ_OFFSET_OPTIONS: TzOffsetOption[] = [
  { minutes: 0, label: "UTC" },
  { minutes: -300, label: "UTC-5 (EST)" },
  { minutes: -420, label: "UTC-7 (MST)" },
  { minutes: -480, label: "UTC-8 (PST)" },
  { minutes: 60, label: "UTC+1" },
  { minutes: 120, label: "UTC+2" },
  { minutes: 330, label: "UTC+5:30" },
  { minutes: 480, label: "UTC+8" },
  { minutes: 540, label: "UTC+9" },
];

const NAMED_TZ_OFFSETS: Record<number, string> = {
  0: "UTC",
  [-300]: "UTC-5 (EST)",
  [-420]: "UTC-7 (MST)",
  [-480]: "UTC-8 (PST)",
};

export function createInitialPolUiState(): PolUiState {
  return {
    entityId: "",
    tzOffsetMinutes: 0,
    bucketSecs: 86400,
    zThreshold: 2.0,
    windowSecs: 3600,
    minCoOccurrences: 2,
    selectedCell: null,
  };
}

export function setPolEntityId(state: PolUiState, entityId: string): PolUiState {
  return { ...state, entityId, selectedCell: null };
}

export function setPolTzOffset(state: PolUiState, tzOffsetMinutes: number): PolUiState {
  return { ...state, tzOffsetMinutes, selectedCell: null };
}

export function setPolBucketSecs(state: PolUiState, bucketSecs: BucketSizeOption): PolUiState {
  return { ...state, bucketSecs };
}

export function setPolZThreshold(state: PolUiState, zThreshold: ZThresholdOption): PolUiState {
  return { ...state, zThreshold };
}

export function setPolWindowSecs(state: PolUiState, windowSecs: CoOccurWindowOption): PolUiState {
  return { ...state, windowSecs };
}

export function setPolMinCoOccurrences(
  state: PolUiState,
  minCoOccurrences: MinCoOccurOption,
): PolUiState {
  return { ...state, minCoOccurrences };
}

export function selectCadenceCell(
  state: PolUiState,
  day: number,
  hour: number,
): PolUiState {
  if (
    state.selectedCell &&
    state.selectedCell.day === day &&
    state.selectedCell.hour === hour
  ) {
    return { ...state, selectedCell: null };
  }
  return { ...state, selectedCell: { day, hour } };
}

export function clearCadenceCell(state: PolUiState): PolUiState {
  return { ...state, selectedCell: null };
}

/** Format a timezone offset in minutes for display. */
export function formatTimezoneOffset(minutes: number): string {
  const named = NAMED_TZ_OFFSETS[minutes];
  if (named) {
    return named;
  }
  if (minutes === 0) {
    return "UTC";
  }
  const sign = minutes < 0 ? "-" : "+";
  const absolute = Math.abs(minutes);
  const hours = Math.floor(absolute / 60);
  const mins = absolute % 60;
  if (mins === 0) {
    return `UTC${sign}${hours}`;
  }
  return `UTC${sign}${hours}:${String(mins).padStart(2, "0")}`;
}

/** Normalize hour_of_week into a 7×24 grid of non-negative counts. */
export function normalizeHourOfWeek(hourOfWeek: number[][] | undefined): number[][] {
  const rows: number[][] = [];
  for (let day = 0; day < 7; day += 1) {
    const source = hourOfWeek?.[day] ?? [];
    const row: number[] = [];
    for (let hour = 0; hour < 24; hour += 1) {
      const raw = Number(source[hour] ?? 0);
      row.push(Number.isFinite(raw) && raw > 0 ? Math.floor(raw) : 0);
    }
    rows.push(row);
  }
  return rows;
}

/**
 * Map a count into intensity bucket 0..4 relative to the matrix maximum.
 * Empty cells stay 0; any positive count relative to max fills 1..4.
 */
export function intensityBucket(count: number, maxCount: number): IntensityBucket {
  if (count <= 0 || maxCount <= 0) {
    return 0;
  }
  const ratio = count / maxCount;
  if (ratio <= 0.25) {
    return 1;
  }
  if (ratio <= 0.5) {
    return 2;
  }
  if (ratio <= 0.75) {
    return 3;
  }
  return 4;
}

/** Build the normalized 7×24 cadence matrix with peak and quiet-window detection. */
export function buildCadenceMatrix(report: PatternOfLifeReport | null): CadenceMatrix {
  const grid = normalizeHourOfWeek(report?.hour_of_week);
  let maxCount = 0;
  for (const row of grid) {
    for (const count of row) {
      if (count > maxCount) {
        maxCount = count;
      }
    }
  }
  const cells: CadenceCell[][] = [];
  let peak: CadenceCell | null = null;
  for (let day = 0; day < 7; day += 1) {
    const row: CadenceCell[] = [];
    for (let hour = 0; hour < 24; hour += 1) {
      const count = grid[day]?.[hour] ?? 0;
      const cell: CadenceCell = {
        day,
        hour,
        count,
        intensity: intensityBucket(count, maxCount),
        dayLabel: DAY_LABELS[day] ?? `D${day}`,
        hourLabel: `${String(hour).padStart(2, "0")}:00`,
      };
      row.push(cell);
      if (
        peak === null ||
        cell.count > peak.count ||
        (cell.count === peak.count &&
          (cell.day < peak.day || (cell.day === peak.day && cell.hour < peak.hour)))
      ) {
        if (cell.count > 0) {
          peak = cell;
        }
      }
    }
    cells.push(row);
  }
  return {
    cells,
    maxCount,
    peak,
    quietWindows: detectQuietWindows(cells),
  };
}

/** Detect contiguous zero-count hour runs (≥3h) per day, sorted day→hour. */
export function detectQuietWindows(cells: CadenceCell[][]): QuietWindow[] {
  const windows: QuietWindow[] = [];
  for (let day = 0; day < cells.length; day += 1) {
    const row = cells[day] ?? [];
    let start: number | null = null;
    for (let hour = 0; hour <= 24; hour += 1) {
      const count = hour < 24 ? (row[hour]?.count ?? 0) : 1;
      if (count === 0) {
        if (start === null) {
          start = hour;
        }
      } else if (start !== null) {
        const lengthHours = hour - start;
        if (lengthHours >= 3) {
          windows.push({
            day,
            startHour: start,
            endHour: hour - 1,
            lengthHours,
            dayLabel: DAY_LABELS[day] ?? `D${day}`,
          });
        }
        start = null;
      }
    }
  }
  windows.sort((left, right) => {
    if (left.day !== right.day) {
      return left.day - right.day;
    }
    if (left.startHour !== right.startHour) {
      return left.startHour - right.startHour;
    }
    return right.lengthHours - left.lengthHours;
  });
  return windows;
}

/** Classify a burst z-score into Elevated / High / Extreme. */
export function classifyBurstSeverity(zScore: number): BurstSeverity {
  if (!Number.isFinite(zScore)) {
    return "Elevated";
  }
  if (zScore >= 3) {
    return "Extreme";
  }
  if (zScore >= 2.5) {
    return "High";
  }
  return "Elevated";
}

/**
 * Rank bursts by severity (Extreme→High→Elevated), then z-score desc,
 * then bucket_start ascending for stability.
 */
export function classifyAndSortBursts(bursts: BurstWindow[]): ClassifiedBurst[] {
  const ranked = bursts.map((burst) => ({
    burst,
    severity: classifyBurstSeverity(burst.z_score),
  }));
  const severityRank: Record<BurstSeverity, number> = {
    Extreme: 0,
    High: 1,
    Elevated: 2,
  };
  ranked.sort((left, right) => {
    const severityDelta = severityRank[left.severity] - severityRank[right.severity];
    if (severityDelta !== 0) {
      return severityDelta;
    }
    if (right.burst.z_score !== left.burst.z_score) {
      return right.burst.z_score - left.burst.z_score;
    }
    if (left.burst.bucket_start < right.burst.bucket_start) {
      return -1;
    }
    if (left.burst.bucket_start > right.burst.bucket_start) {
      return 1;
    }
    return 0;
  });
  return ranked;
}

/**
 * Filter pairs at/above minCount, sort by co_occurrence_count desc then pair IDs,
 * and attach a normalized strength bar percentage (0..100).
 */
export function rankCoOccurrencePairs(
  report: CoOccurrenceReport | null,
  minCount = 0,
): RankedCoOccurrence[] {
  const pairs = (report?.pairs ?? []).filter(
    (pair) => pair.co_occurrence_count >= minCount,
  );
  const sorted = [...pairs].sort((left, right) => {
    if (right.co_occurrence_count !== left.co_occurrence_count) {
      return right.co_occurrence_count - left.co_occurrence_count;
    }
    if (left.entity_a < right.entity_a) {
      return -1;
    }
    if (left.entity_a > right.entity_a) {
      return 1;
    }
    if (left.entity_b < right.entity_b) {
      return -1;
    }
    if (left.entity_b > right.entity_b) {
      return 1;
    }
    return 0;
  });
  const maxCount = sorted.reduce(
    (max, pair) => (pair.co_occurrence_count > max ? pair.co_occurrence_count : max),
    0,
  );
  return sorted.map((pair) => ({
    pair,
    strengthPercent:
      maxCount <= 0 ? 0 : Math.round((pair.co_occurrence_count / maxCount) * 100),
  }));
}

export function computePolTelemetry(
  pol: PatternOfLifeReport | null,
  cooccur: CoOccurrenceReport | null,
  matrix: CadenceMatrix,
): PolTelemetry {
  const peak = matrix.peak;
  return {
    totalTimedEvents: pol?.observation_count ?? 0,
    peakCadenceSlot: peak
      ? `${peak.dayLabel} ${peak.hourLabel}`
      : "—",
    anomalousBursts: pol?.bursts.length ?? 0,
    coOccurringPairs: cooccur?.pair_count ?? cooccur?.pairs.length ?? 0,
  };
}

export function findCadenceCell(
  matrix: CadenceMatrix,
  day: number,
  hour: number,
): CadenceCell | null {
  return matrix.cells[day]?.[hour] ?? null;
}

export function cadenceCellAriaLabel(cell: CadenceCell): string {
  return `${cell.dayLabel} ${cell.hourLabel}, ${cell.count} timed events, intensity ${cell.intensity} of 4`;
}

export function intensityFill(intensity: IntensityBucket): string {
  switch (intensity) {
    case 0:
      return "rgba(36, 47, 61, 0.55)";
    case 1:
      return "rgba(45, 114, 210, 0.22)";
    case 2:
      return "rgba(45, 114, 210, 0.42)";
    case 3:
      return "rgba(45, 114, 210, 0.66)";
    case 4:
      return "rgba(45, 114, 210, 0.92)";
  }
}

export function severityTone(severity: BurstSeverity): string {
  switch (severity) {
    case "Extreme":
      return "var(--danger)";
    case "High":
      return "var(--warn)";
    case "Elevated":
      return "var(--accent)";
  }
}

export function formatQuietGap(gap: QuietGap): string {
  return `${gap.start} → ${gap.end} (${gap.duration_secs}s)`;
}
