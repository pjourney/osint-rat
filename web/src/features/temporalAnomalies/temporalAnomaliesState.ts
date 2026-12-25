/** Pure helpers for Temporal Anomaly & Activity Burst Detector Studio. No network or storage. */

import { triggerBlobDownload } from "../../api/client";
import type {
  Marking,
  TemporalAnomaly,
  TemporalAnomalyBucket,
  TemporalAnomalyKind,
  TemporalAnomalyQuery,
  TemporalAnomalySeverity,
  TemporalAnomalyView,
} from "../../api/types";

export const DEFAULT_ANOMALY_BUCKET: TemporalAnomalyBucket = "day";
export const DEFAULT_ANOMALY_WINDOW = 7;
export const MIN_ANOMALY_WINDOW = 3;
export const MAX_ANOMALY_WINDOW = 30;
export const DEFAULT_ANOMALY_Z_THRESHOLD = 2;
export const MIN_ANOMALY_Z_THRESHOLD = 1.5;
export const MAX_ANOMALY_Z_THRESHOLD = 6;
export const DEFAULT_ANOMALY_MIN_EVENTS = 2;
export const MIN_ANOMALY_MIN_EVENTS = 1;
export const MAX_ANOMALY_MIN_EVENTS = 100;
export const DEFAULT_MAX_ANOMALIES = 50;
export const CHART_WIDTH = 720;
export const CHART_HEIGHT = 180;
export const CHART_PAD = 16;

export const ANOMALY_KINDS: readonly TemporalAnomalyKind[] = [
  "activity_burst",
  "dormancy_drop",
  "co_occurrence_spike",
  "relationship_surge",
];

export const ANOMALY_SEVERITIES: readonly TemporalAnomalySeverity[] = [
  "critical",
  "high",
  "medium",
  "low",
];

export type TemporalAnomaliesUiState = {
  bucket: TemporalAnomalyBucket;
  window: number;
  zThreshold: number;
  minEvents: number;
  kindFilter: TemporalAnomalyKind | "all";
  severityFilter: TemporalAnomalySeverity | "all";
  provenanceFilter: "all" | "COL" | "EXT" | "ANL" | "AI";
  entityKindFilter: string;
  markingCeiling: Marking | "";
  selectedAnomalyId: string | null;
  selectedBucketStart: string | null;
};

export type AnomalyChartBar = {
  bucketStart: string;
  x: number;
  y: number;
  width: number;
  height: number;
  totalCount: number;
  zScore: number;
  anomalyCount: number;
  selected: boolean;
};

export function clampWindow(value: number): number {
  if (!Number.isFinite(value)) {
    return DEFAULT_ANOMALY_WINDOW;
  }
  return Math.min(MAX_ANOMALY_WINDOW, Math.max(MIN_ANOMALY_WINDOW, Math.round(value)));
}

export function clampZThreshold(value: number): number {
  if (!Number.isFinite(value)) {
    return DEFAULT_ANOMALY_Z_THRESHOLD;
  }
  const rounded = Math.round(value * 10) / 10;
  return Math.min(MAX_ANOMALY_Z_THRESHOLD, Math.max(MIN_ANOMALY_Z_THRESHOLD, rounded));
}

export function clampMinEvents(value: number): number {
  if (!Number.isFinite(value)) {
    return DEFAULT_ANOMALY_MIN_EVENTS;
  }
  return Math.min(MAX_ANOMALY_MIN_EVENTS, Math.max(MIN_ANOMALY_MIN_EVENTS, Math.round(value)));
}

export function createInitialTemporalAnomaliesState(
  markingCeiling: Marking | "" = "",
): TemporalAnomaliesUiState {
  return {
    bucket: DEFAULT_ANOMALY_BUCKET,
    window: DEFAULT_ANOMALY_WINDOW,
    zThreshold: DEFAULT_ANOMALY_Z_THRESHOLD,
    minEvents: DEFAULT_ANOMALY_MIN_EVENTS,
    kindFilter: "all",
    severityFilter: "all",
    provenanceFilter: "all",
    entityKindFilter: "",
    markingCeiling,
    selectedAnomalyId: null,
    selectedBucketStart: null,
  };
}

export function patchTemporalAnomaliesState(
  current: TemporalAnomaliesUiState,
  partial: Partial<TemporalAnomaliesUiState>,
): TemporalAnomaliesUiState {
  return {
    ...current,
    ...partial,
    window: clampWindow(partial.window ?? current.window),
    zThreshold: clampZThreshold(partial.zThreshold ?? current.zThreshold),
    minEvents: clampMinEvents(partial.minEvents ?? current.minEvents),
  };
}

export function toTemporalAnomalyQuery(
  state: TemporalAnomaliesUiState,
  extras: { asOf?: string; knownAt?: string; markingCeiling?: Marking } = {},
): TemporalAnomalyQuery {
  const query: TemporalAnomalyQuery = {
    bucket: state.bucket,
    window: state.window,
    z_threshold: state.zThreshold,
    min_events: state.minEvents,
    max_anomalies: DEFAULT_MAX_ANOMALIES,
  };
  if (state.entityKindFilter) {
    query.entity_kinds = state.entityKindFilter;
  }
  if (state.provenanceFilter === "COL") {
    query.provenance = "collected";
  } else if (state.provenanceFilter === "EXT") {
    query.provenance = "external";
  } else if (state.provenanceFilter === "ANL") {
    query.provenance = "analyst";
  } else if (state.provenanceFilter === "AI") {
    query.provenance = "agent";
  }
  if (extras.asOf) {
    query.as_of = extras.asOf;
  }
  if (extras.knownAt) {
    query.known_at = extras.knownAt;
  }
  const ceiling = state.markingCeiling || extras.markingCeiling;
  if (ceiling) {
    query.marking_ceiling = ceiling;
  }
  return query;
}

export function severityRank(severity: TemporalAnomalySeverity): number {
  switch (severity) {
    case "critical":
      return 0;
    case "high":
      return 1;
    case "medium":
      return 2;
    case "low":
      return 3;
  }
}

export function sortAnomalies(anomalies: TemporalAnomaly[]): TemporalAnomaly[] {
  return [...anomalies].sort((left, right) => {
    const severityDelta = severityRank(left.severity) - severityRank(right.severity);
    if (severityDelta !== 0) {
      return severityDelta;
    }
    if (right.score !== left.score) {
      return right.score - left.score;
    }
    const kindDelta = left.kind.localeCompare(right.kind);
    if (kindDelta !== 0) {
      return kindDelta;
    }
    return left.id.localeCompare(right.id);
  });
}

export function filterAnomalies(
  anomalies: TemporalAnomaly[],
  state: Pick<
    TemporalAnomaliesUiState,
    "kindFilter" | "severityFilter" | "provenanceFilter" | "selectedBucketStart"
  >,
): TemporalAnomaly[] {
  return sortAnomalies(anomalies).filter((anomaly) => {
    if (state.kindFilter !== "all" && anomaly.kind !== state.kindFilter) {
      return false;
    }
    if (state.severityFilter !== "all" && anomaly.severity !== state.severityFilter) {
      return false;
    }
    if (
      state.provenanceFilter !== "all" &&
      !provenanceBadges(anomaly.provenance_mix).includes(state.provenanceFilter)
    ) {
      return false;
    }
    if (state.selectedBucketStart && anomaly.bucket_start !== state.selectedBucketStart) {
      return false;
    }
    return true;
  });
}

export function provenanceBadges(mix: TemporalAnomaly["provenance_mix"]): string[] {
  const badges: string[] = [];
  if (mix.collected > 0) {
    badges.push("COL");
  }
  if (mix.external > 0) {
    badges.push("EXT");
  }
  if (mix.analyst > 0 || mix.analytical > 0) {
    badges.push("ANL");
  }
  if (mix.agent > 0) {
    badges.push("AI");
  }
  return badges;
}

export function buildAnomalyChartBars(
  view: TemporalAnomalyView,
  selectedBucketStart: string | null,
): AnomalyChartBar[] {
  const buckets = view.buckets;
  if (buckets.length === 0) {
    return [];
  }
  const maxCount = Math.max(1, ...buckets.map((bucket) => bucket.total_count));
  const innerWidth = CHART_WIDTH - CHART_PAD * 2;
  const innerHeight = CHART_HEIGHT - CHART_PAD * 2;
  const gap = 2;
  const width = Math.max(2, innerWidth / buckets.length - gap);
  return buckets.map((bucket, index) => {
    const height = (bucket.total_count / maxCount) * innerHeight;
    return {
      bucketStart: bucket.bucket_start,
      x: CHART_PAD + index * (width + gap),
      y: CHART_PAD + innerHeight - height,
      width,
      height,
      totalCount: bucket.total_count,
      zScore: bucket.z_score,
      anomalyCount: bucket.anomaly_count,
      selected: selectedBucketStart === bucket.bucket_start,
    };
  });
}

export function formatTemporalAnomaliesJson(view: TemporalAnomalyView): string {
  return `${JSON.stringify(view, null, 2)}\n`;
}

export function formatTemporalAnomaliesCsv(view: TemporalAnomalyView): string {
  const header = [
    "id",
    "kind",
    "severity",
    "score",
    "z_score",
    "observed_count",
    "baseline_mean",
    "baseline_stddev",
    "bucket_start",
    "bucket_end",
    "scope",
    "entity_ids",
    "explanation",
  ];
  const rows = sortAnomalies(view.anomalies).map((anomaly) =>
    [
      anomaly.id,
      anomaly.kind,
      anomaly.severity,
      String(anomaly.score),
      String(anomaly.z_score),
      String(anomaly.observed_count),
      String(anomaly.baseline_mean),
      String(anomaly.baseline_stddev),
      anomaly.bucket_start,
      anomaly.bucket_end,
      anomaly.scope,
      anomaly.entity_ids.join("|"),
      anomaly.explanation,
    ]
      .map(csvEscape)
      .join(","),
  );
  return `${header.join(",")}\n${rows.join("\n")}\n`;
}

export function formatTemporalAnomaliesMarkdown(view: TemporalAnomalyView): string {
  const lines = [
    `# Temporal Anomaly Briefing — ${view.case_name}`,
    "",
    `- Bucket: ${view.bucket}`,
    `- Window: ${view.window}`,
    `- Z-threshold: ${view.z_threshold}`,
    `- Anomalies: ${view.summary.anomaly_count}`,
    `- Peak z-score: ${view.summary.peak_z_score}`,
    "",
    "| Severity | Kind | Score | Observed | Baseline | Window |",
    "| --- | --- | --- | --- | --- | --- |",
  ];
  for (const anomaly of sortAnomalies(view.anomalies)) {
    lines.push(
      `| ${anomaly.severity} | ${anomaly.kind} | ${anomaly.score} | ${anomaly.observed_count} | ${anomaly.baseline_mean} | ${anomaly.bucket_start} |`,
    );
  }
  lines.push("");
  return `${lines.join("\n")}\n`;
}

export function temporalAnomaliesExportFilename(
  caseId: string,
  format: "json" | "csv" | "md",
): string {
  const safe = caseId.replace(/[^a-zA-Z0-9._-]+/g, "_");
  return `temporal-anomalies-${safe}.${format}`;
}

export function downloadTemporalAnomaliesExport(
  content: string,
  filename: string,
  contentType: string,
): void {
  triggerBlobDownload({
    blob: new Blob([content], { type: contentType }),
    filename,
    contentType,
  });
}

function csvEscape(value: string): string {
  if (/[",\n]/.test(value)) {
    return `"${value.replace(/"/g, '""')}"`;
  }
  return value;
}
