import type {
  CaseEvent,
  Finding,
  Provenance,
  ProvenanceBadgeCode,
  Source,
  TimelineItem,
  TimelineRecordType,
} from "../../api/types";
import { provenanceBadge } from "../../api/client";

export type TimelineFilters = {
  recordTypes: Set<TimelineRecordType>;
  provenances: Set<ProvenanceBadgeCode>;
  start: string | null;
  end: string | null;
};

export type HistogramBucket = {
  startMs: number;
  endMs: number;
  label: string;
  count: number;
};

function itemTimestamp(raw: string | null | undefined, fallback: string): string {
  const value = (raw ?? "").trim() || fallback;
  return value;
}

export function buildTimelineItems(input: {
  events: CaseEvent[];
  findings: Finding[];
  sources: Source[];
}): TimelineItem[] {
  const items: TimelineItem[] = [];
  for (const event of input.events) {
    items.push({
      id: `event:${event.id}`,
      recordType: "event",
      timestamp: itemTimestamp(event.started_at, event.created_at),
      title: event.title,
      summary: event.description?.trim() || "Case event",
      provenance: event.provenance,
      entityIds: [],
      eventId: event.id,
    });
  }
  for (const finding of input.findings) {
    items.push({
      id: `finding:${finding.id}`,
      recordType: "finding",
      timestamp: finding.created_at,
      title: finding.title,
      summary: finding.details?.trim() || "Finding",
      provenance: finding.provenance,
      entityIds: [],
      findingId: finding.id,
    });
  }
  for (const source of input.sources) {
    items.push({
      id: `source:${source.id}`,
      recordType: "source",
      timestamp: source.created_at,
      title: source.title,
      summary: source.kind || "Source observation",
      provenance: source.provenance,
      entityIds: [],
      sourceId: source.id,
    });
  }
  return items.sort((left, right) => {
    const delta = Date.parse(left.timestamp) - Date.parse(right.timestamp);
    if (delta !== 0) {
      return delta;
    }
    return left.id.localeCompare(right.id);
  });
}

export function filterTimelineItems(
  items: TimelineItem[],
  filters: TimelineFilters,
): TimelineItem[] {
  const startMs = filters.start ? Date.parse(filters.start) : Number.NaN;
  const endMs = filters.end ? Date.parse(filters.end) : Number.NaN;
  return items.filter((item) => {
    if (filters.recordTypes.size > 0 && !filters.recordTypes.has(item.recordType)) {
      return false;
    }
    const badge = provenanceBadge(item.provenance);
    if (filters.provenances.size > 0 && !filters.provenances.has(badge)) {
      return false;
    }
    const ts = Date.parse(item.timestamp);
    if (Number.isFinite(startMs) && ts < startMs) {
      return false;
    }
    if (Number.isFinite(endMs) && ts > endMs) {
      return false;
    }
    return true;
  });
}

export function buildHistogramBuckets(
  items: TimelineItem[],
  bucketCount = 24,
): HistogramBucket[] {
  if (items.length === 0 || bucketCount < 1) {
    return [];
  }
  const times = items
    .map((item) => Date.parse(item.timestamp))
    .filter((value) => Number.isFinite(value))
    .sort((a, b) => a - b);
  if (times.length === 0) {
    return [];
  }
  const min = times[0]!;
  const max = times[times.length - 1]!;
  const span = Math.max(max - min, 1);
  const width = span / bucketCount;
  const buckets: HistogramBucket[] = [];
  for (let index = 0; index < bucketCount; index += 1) {
    const startMs = min + index * width;
    const endMs = index === bucketCount - 1 ? max + 1 : min + (index + 1) * width;
    buckets.push({
      startMs,
      endMs,
      label: new Date(startMs).toISOString().slice(0, 10),
      count: 0,
    });
  }
  for (const time of times) {
    let index = Math.floor((time - min) / width);
    if (index >= bucketCount) {
      index = bucketCount - 1;
    }
    if (index < 0) {
      index = 0;
    }
    buckets[index]!.count += 1;
  }
  return buckets;
}

export function toggleFilterValue<T>(set: Set<T>, value: T): Set<T> {
  const next = new Set(set);
  if (next.has(value)) {
    next.delete(value);
  } else {
    next.add(value);
  }
  return next;
}

export function provenanceOf(value: Provenance): ProvenanceBadgeCode {
  return provenanceBadge(value);
}
