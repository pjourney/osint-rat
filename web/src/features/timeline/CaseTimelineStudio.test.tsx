import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { CaseTimelineReport, Entity } from "../../api/types";
import { CaseTimelineStudio } from "./CaseTimelineStudio";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>("../../api/client");
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

const ENTITIES: Entity[] = [
  {
    id: "ent-1",
    investigation_id: "case-1",
    seq: 1,
    kind: "domain",
    value: "example.com",
    label: "example.com",
    notes: "",
    provenance: "collected",
    fields: [],
    source_ids: [],
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
  },
];

const REPORT: CaseTimelineReport = {
  events: [
    {
      id: "observation:event:1",
      track: "observation",
      timestamp: "2024-02-01T10:00:00Z",
      recorded_at: "2024-02-01T12:00:00Z",
      valid_from: "2024-02-01T10:00:00Z",
      valid_to: null,
      timestamp_kind: "recorded",
      title: "Kickoff",
      summary: "Case start",
      provenance: "EXT",
      marking: "tlp:green",
      entity_ids: ["ent-1"],
      source_id: null,
      metadata: { kind: "observed" },
    },
    {
      id: "audit:2",
      track: "audit",
      timestamp: "2024-02-02T10:00:00Z",
      recorded_at: "2024-02-02T10:00:00Z",
      valid_from: "2024-02-02T10:00:00Z",
      timestamp_kind: "recorded",
      title: "marking",
      summary: "Marking changed",
      provenance: null,
      marking: "tlp:green",
      entity_ids: [],
      metadata: { kind: "marking_changed" },
    },
  ],
  total_matching: 2,
  truncated: false,
  limit: 500,
  axis: "recorded",
  order: "desc",
  track_counts: {
    observation: 1,
    assertion: 0,
    relationship: 0,
    snapshot: 0,
    watch_trigger: 0,
    audit: 1,
  },
  buckets: [
    {
      start: "2024-02-01T00:00:00Z",
      end: "2024-02-02T00:00:00Z",
      label: "2024-02-01T00:00:00Z",
      count: 1,
      track_counts: {
        observation: 1,
        assertion: 0,
        relationship: 0,
        snapshot: 0,
        watch_trigger: 0,
        audit: 0,
      },
    },
    {
      start: "2024-02-02T00:00:00Z",
      end: "2024-02-03T00:00:00Z",
      label: "2024-02-02T00:00:00Z",
      count: 1,
      track_counts: {
        observation: 0,
        assertion: 0,
        relationship: 0,
        snapshot: 0,
        watch_trigger: 0,
        audit: 1,
      },
    },
  ],
};

function mockClient(report: CaseTimelineReport = REPORT): ApiClient {
  return {
    getCaseTimeline: vi.fn().mockResolvedValue(report),
  } as unknown as ApiClient;
}

describe("CaseTimelineStudio", () => {
  it("loads the timeline, opens forensics, and deep-links into graph", async () => {
    const client = mockClient();
    const onSelectEntity = vi.fn();
    const onHighlightInGraph = vi.fn();
    render(
      <CaseTimelineStudio
        client={client}
        caseId="case-1"
        caseMarking="tlp:green"
        entities={ENTITIES}
        onSelectEntity={onSelectEntity}
        onHighlightInGraph={onHighlightInGraph}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId("case-timeline-studio")).toBeInTheDocument();
    });
    expect(client.getCaseTimeline).toHaveBeenCalled();
    expect(screen.getByTestId("timeline-histogram")).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("timeline-event-observation:event:1"));
    expect(screen.getByTestId("timeline-forensics")).toBeInTheDocument();
    fireEvent.click(screen.getByTestId("timeline-inspect-ent-1"));
    expect(onSelectEntity).toHaveBeenCalledWith("ent-1");
    fireEvent.click(screen.getByTestId("timeline-open-graph"));
    expect(onHighlightInGraph).toHaveBeenCalledWith(["ent-1"]);
  });

  it("zooms via histogram bucket and resets the window", async () => {
    const client = mockClient();
    render(
      <CaseTimelineStudio
        client={client}
        caseId="case-1"
        entities={ENTITIES}
        onSelectEntity={vi.fn()}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("histogram-bucket-0")).toBeInTheDocument();
    });
    fireEvent.click(screen.getByTestId("histogram-bucket-0"));
    await waitFor(() => {
      expect(screen.getByTestId("timeline-reset-window")).toBeInTheDocument();
    });
    fireEvent.click(screen.getByTestId("timeline-reset-window"));
    await waitFor(() => {
      expect(screen.queryByTestId("timeline-reset-window")).not.toBeInTheDocument();
    });
  });

  it("focuses the shared selected entity", async () => {
    const client = mockClient();
    render(
      <CaseTimelineStudio
        client={client}
        caseId="case-1"
        entities={ENTITIES}
        selectedEntityId="ent-1"
        onSelectEntity={vi.fn()}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("timeline-entity-focus")).toHaveValue("ent-1");
    });
  });

  it("filters by text search client-side", async () => {
    const client = mockClient();
    render(
      <CaseTimelineStudio
        client={client}
        caseId="case-1"
        entities={ENTITIES}
        onSelectEntity={vi.fn()}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("timeline-event-audit:2")).toBeInTheDocument();
    });
    fireEvent.change(screen.getByTestId("timeline-search"), {
      target: { value: "Kickoff" },
    });
    expect(screen.getByTestId("timeline-event-observation:event:1")).toBeInTheDocument();
    expect(screen.queryByTestId("timeline-event-audit:2")).not.toBeInTheDocument();
  });
});
