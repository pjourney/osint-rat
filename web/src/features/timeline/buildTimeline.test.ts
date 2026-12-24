import { describe, expect, it } from "vitest";
import type { CaseEvent, Finding, Source } from "../../api/types";
import {
  buildHistogramBuckets,
  buildTimelineItems,
  filterTimelineItems,
  toggleFilterValue,
} from "./buildTimeline";

const events: CaseEvent[] = [
  {
    id: "e1",
    investigation_id: "c1",
    seq: 1,
    title: "Domain registered",
    description: "WHOIS",
    started_at: "2024-01-10T12:00:00Z",
    provenance: "collected",
    created_at: "2024-01-11T00:00:00Z",
  },
];

const findings: Finding[] = [
  {
    id: "f1",
    investigation_id: "c1",
    seq: 1,
    title: "Suspicious infra",
    details: "Analyst note",
    confidence: "medium",
    provenance: "analyst",
    source_ids: [],
    marking: "unmarked",
    created_at: "2024-01-12T08:00:00Z",
    updated_at: "2024-01-12T08:00:00Z",
  },
];

const sources: Source[] = [
  {
    id: "s1",
    investigation_id: "c1",
    seq: 1,
    kind: "dns",
    title: "DNS lookup",
    provenance: "agent",
    created_at: "2024-01-11T18:00:00Z",
  },
];

describe("buildTimelineItems", () => {
  it("merges and sorts by timestamp", () => {
    const items = buildTimelineItems({ events, findings, sources });
    expect(items.map((item) => item.recordType)).toEqual([
      "event",
      "source",
      "finding",
    ]);
    expect(items[0]?.timestamp).toBe("2024-01-10T12:00:00Z");
  });
});

describe("filterTimelineItems", () => {
  it("filters by record type and provenance badge", () => {
    const items = buildTimelineItems({ events, findings, sources });
    const filtered = filterTimelineItems(items, {
      recordTypes: new Set(["finding"]),
      provenances: new Set(["ANL"]),
      start: null,
      end: null,
    });
    expect(filtered).toHaveLength(1);
    expect(filtered[0]?.title).toBe("Suspicious infra");
  });

  it("filters by start/end window for as-of handoff prep", () => {
    const items = buildTimelineItems({ events, findings, sources });
    const filtered = filterTimelineItems(items, {
      recordTypes: new Set(),
      provenances: new Set(),
      start: "2024-01-11T00:00:00Z",
      end: "2024-01-11T23:59:59Z",
    });
    expect(filtered.map((item) => item.recordType)).toEqual(["source"]);
  });
});

describe("buildHistogramBuckets", () => {
  it("buckets density across the range", () => {
    const items = buildTimelineItems({ events, findings, sources });
    const buckets = buildHistogramBuckets(items, 4);
    expect(buckets).toHaveLength(4);
    expect(buckets.reduce((sum, bucket) => sum + bucket.count, 0)).toBe(3);
  });
});

describe("toggleFilterValue", () => {
  it("adds and removes values", () => {
    const first = toggleFilterValue(new Set<string>(), "event");
    expect(first.has("event")).toBe(true);
    const second = toggleFilterValue(first, "event");
    expect(second.has("event")).toBe(false);
  });
});
