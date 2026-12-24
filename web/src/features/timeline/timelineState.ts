/** Pure helpers for the Unified Case Timeline Studio. */

import { triggerBlobDownload } from "../../api/client";
import type {
  CaseTimelineEvent,
  CaseTimelineReport,
  Marking,
  TimelineAxis,
  TimelineHistogramBucket,
  TimelineOrder,
  TimelineProvenanceBadge,
  TimelineTrack,
  TimelineTrackCounts,
} from "../../api/types";

export type TimelineStudioState = {
  enabledTracks: Set<TimelineTrack>;
  enabledProvenance: Set<TimelineProvenanceBadge>;
  axis: TimelineAxis;
  order: TimelineOrder;
  maxMarking: Marking | "";
  entityFocusId: string;
  searchQuery: string;
  windowFrom: string | null;
  windowTo: string | null;
  selectedEventId: string | null;
};

export type TimelineChronologyGroup = {
  dayKey: string;
  label: string;
  events: CaseTimelineEvent[];
};

export type TimelineExportRow = {
  id: string;
  track: TimelineTrack;
  timestamp: string;
  recorded_at: string;
  valid_from: string;
  valid_to: string;
  timestamp_kind: string;
  title: string;
  summary: string;
  provenance: string;
  marking: string;
  entity_ids: string;
  source_id: string;
};

export const TIMELINE_TRACKS: readonly TimelineTrack[] = [
  "observation",
  "assertion",
  "relationship",
  "snapshot",
  "watch_trigger",
  "audit",
] as const;

export const TIMELINE_PROVENANCE_BADGES: readonly TimelineProvenanceBadge[] = [
  "COL",
  "EXT",
  "ANL",
  "AI",
] as const;

export const TIMELINE_CEILING_OPTIONS: Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];

export const TRACK_LABELS: Record<TimelineTrack, string> = {
  observation: "Observation",
  assertion: "Assertion",
  relationship: "Relationship",
  snapshot: "Snapshot",
  watch_trigger: "Watch",
  audit: "Audit",
};

const MARKING_RANK: Record<string, number> = {
  unmarked: 0,
  "tlp:clear": 1,
  "tlp:green": 2,
  "tlp:amber": 3,
  "tlp:amber+strict": 4,
  "tlp:red": 5,
};

export function createInitialTimelineState(
  caseMarking: Marking = "unmarked",
): TimelineStudioState {
  const maxMarking =
    caseMarking === "unmarked" || caseMarking === "tlp:red" ? "" : caseMarking;
  return {
    enabledTracks: new Set(),
    enabledProvenance: new Set(),
    axis: "recorded",
    order: "desc",
    maxMarking,
    entityFocusId: "",
    searchQuery: "",
    windowFrom: null,
    windowTo: null,
    selectedEventId: null,
  };
}

export function syncTimelineMarkingCeiling(
  state: TimelineStudioState,
  caseMarking: Marking,
): TimelineStudioState {
  if (caseMarking === "unmarked" || caseMarking === "tlp:red") {
    return state;
  }
  if (markingRank(state.maxMarking) > markingRank(caseMarking)) {
    return { ...state, maxMarking: caseMarking };
  }
  return state;
}

export function patchTimelineState(
  state: TimelineStudioState,
  partial: Partial<TimelineStudioState>,
): TimelineStudioState {
  return { ...state, ...partial };
}

export function toggleTimelineTrack(
  state: TimelineStudioState,
  track: TimelineTrack,
): TimelineStudioState {
  return {
    ...state,
    enabledTracks: toggleSetValue(state.enabledTracks, track, TIMELINE_TRACKS),
  };
}

export function toggleTimelineProvenance(
  state: TimelineStudioState,
  badge: TimelineProvenanceBadge,
): TimelineStudioState {
  return {
    ...state,
    enabledProvenance: toggleSetValue(
      state.enabledProvenance,
      badge,
      TIMELINE_PROVENANCE_BADGES,
    ),
  };
}

export function toggleSetValue<T extends string>(
  current: Set<T>,
  value: T,
  universe: readonly T[],
): Set<T> {
  const next = new Set(current);
  if (next.size === 0) {
    for (const item of universe) {
      if (item !== value) {
        next.add(item);
      }
    }
    return next;
  }
  if (next.has(value)) {
    next.delete(value);
    if (next.size === 0) {
      return new Set();
    }
    return next;
  }
  next.add(value);
  if (next.size === universe.length) {
    return new Set();
  }
  return next;
}

export function trackFilterActive(state: TimelineStudioState, track: TimelineTrack): boolean {
  if (state.enabledTracks.size === 0) {
    return true;
  }
  return state.enabledTracks.has(track);
}

export function provenanceFilterActive(
  state: TimelineStudioState,
  badge: TimelineProvenanceBadge,
): boolean {
  if (state.enabledProvenance.size === 0) {
    return true;
  }
  return state.enabledProvenance.has(badge);
}

export function tracksQueryParam(state: TimelineStudioState): string | undefined {
  if (state.enabledTracks.size === 0) {
    return undefined;
  }
  const ordered = TIMELINE_TRACKS.filter((track) => state.enabledTracks.has(track));
  return ordered.join(",");
}

export function provenanceQueryParam(state: TimelineStudioState): string | undefined {
  if (state.enabledProvenance.size === 0) {
    return undefined;
  }
  const ordered = TIMELINE_PROVENANCE_BADGES.filter((badge) =>
    state.enabledProvenance.has(badge),
  );
  return ordered.join(",");
}

export type CaseTimelineRequestOptions = {
  maxMarking?: Marking;
  axis: TimelineAxis;
  order: TimelineOrder;
  tracks?: string;
  provenance?: string;
  entityId?: string;
  from?: string;
  to?: string;
  limit?: number;
};

export function buildCaseTimelineRequest(
  state: TimelineStudioState,
  extras: { limit?: number } = {},
): CaseTimelineRequestOptions {
  const options: CaseTimelineRequestOptions = {
    maxMarking: state.maxMarking || undefined,
    axis: state.axis,
    order: state.order,
    limit: extras.limit ?? 500,
  };
  const tracks = tracksQueryParam(state);
  if (tracks) {
    options.tracks = tracks;
  }
  const provenance = provenanceQueryParam(state);
  if (provenance) {
    options.provenance = provenance;
  }
  const entityId = state.entityFocusId.trim();
  if (entityId) {
    options.entityId = entityId;
  }
  if (state.windowFrom) {
    options.from = state.windowFrom;
  }
  if (state.windowTo) {
    options.to = state.windowTo;
  }
  return options;
}

export function windowFromBucket(bucket: TimelineHistogramBucket): {
  from: string;
  to: string;
} {
  return { from: bucket.start, to: bucket.end };
}

export function clearTimeWindow(state: TimelineStudioState): TimelineStudioState {
  return { ...state, windowFrom: null, windowTo: null };
}

export function markingRank(marking: string): number {
  return MARKING_RANK[marking] ?? 0;
}

export function markingAtOrBelow(marking: string, ceiling: Marking | ""): boolean {
  if (!ceiling) {
    return true;
  }
  return markingRank(marking) <= markingRank(ceiling);
}

export function filterTimelineEventsClient(
  events: readonly CaseTimelineEvent[],
  state: TimelineStudioState,
): CaseTimelineEvent[] {
  const query = state.searchQuery.trim().toLowerCase();
  if (!query) {
    return [...events];
  }
  return events.filter((event) => timelineEventMatchesSearch(event, query));
}

export function timelineEventMatchesSearch(
  event: CaseTimelineEvent,
  queryLower: string,
): boolean {
  if (event.title.toLowerCase().includes(queryLower)) {
    return true;
  }
  if (event.summary.toLowerCase().includes(queryLower)) {
    return true;
  }
  if (event.id.toLowerCase().includes(queryLower)) {
    return true;
  }
  for (const entityId of event.entity_ids) {
    if (entityId.toLowerCase().includes(queryLower)) {
      return true;
    }
  }
  for (const value of Object.values(event.metadata)) {
    if (value.toLowerCase().includes(queryLower)) {
      return true;
    }
  }
  return false;
}

export function groupTimelineChronologically(
  events: readonly CaseTimelineEvent[],
  order: TimelineOrder,
): TimelineChronologyGroup[] {
  const sorted = [...events].sort((left, right) => {
    const delta = Date.parse(left.timestamp) - Date.parse(right.timestamp);
    if (delta !== 0) {
      return order === "asc" ? delta : -delta;
    }
    return left.id.localeCompare(right.id);
  });
  const groups: TimelineChronologyGroup[] = [];
  let current: TimelineChronologyGroup | null = null;
  for (const event of sorted) {
    const dayKey = utcDayKey(event.timestamp);
    if (!current || current.dayKey !== dayKey) {
      current = {
        dayKey,
        label: formatChronologyDayLabel(event.timestamp),
        events: [event],
      };
      groups.push(current);
      continue;
    }
    current.events.push(event);
  }
  return groups;
}

export function utcDayKey(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) {
    return iso.slice(0, 10);
  }
  return date.toISOString().slice(0, 10);
}

export function formatChronologyDayLabel(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) {
    return iso;
  }
  return date.toLocaleDateString("en-US", {
    weekday: "short",
    year: "numeric",
    month: "short",
    day: "numeric",
    timeZone: "UTC",
  });
}

export function trackCountFor(
  counts: TimelineTrackCounts,
  track: TimelineTrack,
): number {
  return counts[track];
}

export function histogramBucketSelected(
  bucket: TimelineHistogramBucket,
  windowFrom: string | null,
  windowTo: string | null,
): boolean {
  if (!windowFrom || !windowTo) {
    return false;
  }
  return bucket.start >= windowFrom && bucket.end <= windowTo;
}

export function stackSegmentsForBucket(
  bucket: TimelineHistogramBucket,
): Array<{ track: TimelineTrack; count: number }> {
  const segments: Array<{ track: TimelineTrack; count: number }> = [];
  for (const track of TIMELINE_TRACKS) {
    const count = trackCountFor(bucket.track_counts, track);
    if (count > 0) {
      segments.push({ track, count });
    }
  }
  return segments;
}

export function buildTimelineExportRows(
  events: readonly CaseTimelineEvent[],
): TimelineExportRow[] {
  return events.map((event) => ({
    id: event.id,
    track: event.track,
    timestamp: event.timestamp,
    recorded_at: event.recorded_at,
    valid_from: event.valid_from ?? "",
    valid_to: event.valid_to ?? "",
    timestamp_kind: event.timestamp_kind,
    title: event.title,
    summary: event.summary,
    provenance: event.provenance ?? "",
    marking: event.marking,
    entity_ids: event.entity_ids.join(";"),
    source_id: event.source_id ?? "",
  }));
}

/** RFC 4180 CSV field escaping (quotes, commas, CR/LF). */
export function escapeCsvField(value: string | number): string {
  const text = String(value);
  if (/[",\r\n]/.test(text)) {
    return `"${text.replace(/"/g, '""')}"`;
  }
  return text;
}

export function formatTimelineEventsCsv(rows: readonly TimelineExportRow[]): string {
  const headers = [
    "id",
    "track",
    "timestamp",
    "recorded_at",
    "valid_from",
    "valid_to",
    "timestamp_kind",
    "title",
    "summary",
    "provenance",
    "marking",
    "entity_ids",
    "source_id",
  ];
  const lines = [headers.join(",")];
  for (const row of rows) {
    lines.push(
      [
        row.id,
        row.track,
        row.timestamp,
        row.recorded_at,
        row.valid_from,
        row.valid_to,
        row.timestamp_kind,
        row.title,
        row.summary,
        row.provenance,
        row.marking,
        row.entity_ids,
        row.source_id,
      ]
        .map(escapeCsvField)
        .join(","),
    );
  }
  return `${lines.join("\r\n")}\r\n`;
}

export function formatTimelineEventsJson(rows: readonly TimelineExportRow[]): string {
  return `${JSON.stringify(rows, null, 2)}\n`;
}

export function downloadTimelineExport(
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

export function timelineExportFilename(caseId: string, format: "csv" | "json"): string {
  const safe =
    caseId
      .trim()
      .replace(/[^a-zA-Z0-9._-]+/g, "-")
      .replace(/^-+|-+$/g, "")
      .slice(0, 48) || "case";
  return `case-timeline-${safe}.${format}`;
}

export function findTimelineEvent(
  report: CaseTimelineReport | null,
  eventId: string | null,
): CaseTimelineEvent | null {
  if (!report || !eventId) {
    return null;
  }
  return report.events.find((event) => event.id === eventId) ?? null;
}

export function normalizedProvenanceBadge(
  raw: string | null | undefined,
): TimelineProvenanceBadge | null {
  if (!raw) {
    return null;
  }
  const upper = raw.trim().toUpperCase();
  if (
    upper === "COL" ||
    upper === "EXT" ||
    upper === "ANL" ||
    upper === "AI"
  ) {
    return upper;
  }
  return null;
}