import { describe, expect, it, vi } from "vitest";
import type {
  CaseTimelineEvent,
  CaseTimelineReport,
  TimelineHistogramBucket,
  TimelineTrackCounts,
} from "../../api/types";
import {
  buildCaseTimelineRequest,
  buildTimelineExportRows,
  clearTimeWindow,
  createInitialTimelineState,
  escapeCsvField,
  filterTimelineEventsClient,
  findTimelineEvent,
  formatTimelineEventsCsv,
  formatTimelineEventsJson,
  groupTimelineChronologically,
  histogramBucketSelected,
  patchTimelineState,
  syncTimelineMarkingCeiling,
  timelineExportFilename,
  toggleTimelineProvenance,
  toggleTimelineTrack,
  trackCountFor,
  windowFromBucket,
} from "./timelineState";

vi.mock("../../api/client", () => ({
  triggerBlobDownload: vi.fn(),
}));

const EMPTY_COUNTS: TimelineTrackCounts = {
  observation: 0,
  assertion: 0,
  relationship: 0,
  snapshot: 0,
  watch_trigger: 0,
  audit: 0,
};

function event(
  partial: Partial<CaseTimelineEvent> & Pick<CaseTimelineEvent, "id" | "timestamp">,
): CaseTimelineEvent {
  return {
    track: "observation",
    recorded_at: partial.timestamp,
    timestamp_kind: "recorded",
    title: "Title",
    summary: "Summary",
    provenance: "COL",
    marking: "tlp:green",
    entity_ids: [],
    metadata: {},
    ...partial,
  };
}

describe("timelineState", () => {
  it("creates initial state synced to case marking ceiling", () => {
    const clear = createInitialTimelineState("tlp:clear");
    expect(clear.maxMarking).toBe("tlp:clear");
    expect(clear.axis).toBe("recorded");
    expect(clear.order).toBe("desc");
    expect(clear.enabledTracks.size).toBe(0);

    const unmarked = createInitialTimelineState("unmarked");
    expect(unmarked.maxMarking).toBe("");
  });

  it("syncs marking ceiling downward when case marking tightens", () => {
    const state = createInitialTimelineState("tlp:amber");
    const synced = syncTimelineMarkingCeiling(
      { ...state, maxMarking: "tlp:red" },
      "tlp:green",
    );
    expect(synced.maxMarking).toBe("tlp:green");
  });

  it("toggles tracks and provenance with empty-set meaning all", () => {
    let state = createInitialTimelineState();
    state = toggleTimelineTrack(state, "audit");
    expect(state.enabledTracks.has("audit")).toBe(false);
    expect(state.enabledTracks.has("observation")).toBe(true);
    state = toggleTimelineTrack(state, "observation");
    expect(state.enabledTracks.has("observation")).toBe(false);

    state = createInitialTimelineState();
    state = toggleTimelineProvenance(state, "AI");
    expect(state.enabledProvenance.has("AI")).toBe(false);
    expect(state.enabledProvenance.has("COL")).toBe(true);
  });

  it("builds API request options from studio state", () => {
    let state = createInitialTimelineState("tlp:green");
    state = patchTimelineState(state, {
      axis: "valid",
      order: "asc",
      entityFocusId: "E-1",
      windowFrom: "2024-01-01T00:00:00Z",
      windowTo: "2024-02-01T00:00:00Z",
    });
    state = toggleTimelineTrack(state, "audit");
    state = toggleTimelineProvenance(state, "AI");
    const request = buildCaseTimelineRequest(state);
    expect(request.axis).toBe("valid");
    expect(request.order).toBe("asc");
    expect(request.entityId).toBe("E-1");
    expect(request.from).toBe("2024-01-01T00:00:00Z");
    expect(request.to).toBe("2024-02-01T00:00:00Z");
    expect(request.tracks).toContain("observation");
    expect(request.tracks).not.toContain("audit");
    expect(request.provenance).toContain("COL");
    expect(request.provenance).not.toContain("AI");
    expect(request.maxMarking).toBe("tlp:green");
  });

  it("filters by text search across title, summary, and metadata", () => {
    const state = patchTimelineState(createInitialTimelineState(), {
      searchQuery: "dns",
    });
    const filtered = filterTimelineEventsClient(
      [
        event({
          id: "1",
          timestamp: "2024-01-01T00:00:00Z",
          title: "HTTP fetch",
          summary: "page",
        }),
        event({
          id: "2",
          timestamp: "2024-01-02T00:00:00Z",
          title: "Collector",
          summary: "dns run",
          metadata: { collector: "dns" },
        }),
      ],
      state,
    );
    expect(filtered.map((item) => item.id)).toEqual(["2"]);
  });

  it("groups chronologically and respects order", () => {
    const events = [
      event({ id: "a", timestamp: "2024-01-02T12:00:00Z", title: "later" }),
      event({ id: "b", timestamp: "2024-01-01T12:00:00Z", title: "earlier" }),
      event({ id: "c", timestamp: "2024-01-01T18:00:00Z", title: "same day" }),
    ];
    const desc = groupTimelineChronologically(events, "desc");
    expect(desc[0]?.dayKey).toBe("2024-01-02");
    expect(desc[1]?.events.map((item) => item.id)).toEqual(["c", "b"]);

    const asc = groupTimelineChronologically(events, "asc");
    expect(asc[0]?.dayKey).toBe("2024-01-01");
    expect(asc[0]?.events.map((item) => item.id)).toEqual(["b", "c"]);
  });

  it("maps histogram bucket selection and reset", () => {
    const bucket: TimelineHistogramBucket = {
      start: "2024-01-01T00:00:00Z",
      end: "2024-01-02T00:00:00Z",
      label: "2024-01-01",
      count: 3,
      track_counts: { ...EMPTY_COUNTS, observation: 3 },
    };
    expect(windowFromBucket(bucket)).toEqual({
      from: "2024-01-01T00:00:00Z",
      to: "2024-01-02T00:00:00Z",
    });
    expect(
      histogramBucketSelected(bucket, "2024-01-01T00:00:00Z", "2024-01-02T00:00:00Z"),
    ).toBe(true);
    const cleared = clearTimeWindow(
      patchTimelineState(createInitialTimelineState(), {
        windowFrom: bucket.start,
        windowTo: bucket.end,
      }),
    );
    expect(cleared.windowFrom).toBeNull();
    expect(cleared.windowTo).toBeNull();
  });

  it("formats RFC 4180 CSV and JSON export rows", () => {
    expect(escapeCsvField('say "hi", please')).toBe('"say ""hi"", please"');
    const rows = buildTimelineExportRows([
      event({
        id: "observation:1",
        timestamp: "2024-01-01T00:00:00Z",
        title: 'Title, with "quotes"',
        summary: "line\nbreak",
        entity_ids: ["e1", "e2"],
        provenance: null,
      }),
    ]);
    const csv = formatTimelineEventsCsv(rows);
    expect(csv).toContain('"Title, with ""quotes"""');
    expect(csv).toContain('"line\nbreak"');
    expect(csv.endsWith("\r\n")).toBe(true);
    const json = formatTimelineEventsJson(rows);
    expect(JSON.parse(json)).toHaveLength(1);
    expect(timelineExportFilename("case/../x", "csv")).toBe(
      "case-timeline-case-..-x.csv",
    );
    expect(timelineExportFilename("Acme Corp!", "json")).toBe(
      "case-timeline-Acme-Corp.json",
    );
  });

  it("finds selected events and reads track counts", () => {
    const report: CaseTimelineReport = {
      events: [event({ id: "hit", timestamp: "2024-01-01T00:00:00Z" })],
      total_matching: 1,
      truncated: false,
      limit: 250,
      axis: "recorded",
      order: "desc",
      track_counts: { ...EMPTY_COUNTS, observation: 4, audit: 2 },
      buckets: [],
    };
    expect(findTimelineEvent(report, "hit")?.id).toBe("hit");
    expect(findTimelineEvent(report, "missing")).toBeNull();
    expect(trackCountFor(report.track_counts, "audit")).toBe(2);
  });
});
