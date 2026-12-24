import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { CaseEvent, Finding, Source } from "../../api/types";
import { TimelineView } from "./TimelineView";

const events: CaseEvent[] = [
  {
    id: "e1",
    investigation_id: "c1",
    seq: 1,
    title: "Kickoff",
    started_at: "2024-02-01T10:00:00Z",
    provenance: "external",
    created_at: "2024-02-01T10:00:00Z",
  },
];

const findings: Finding[] = [
  {
    id: "f1",
    investigation_id: "c1",
    seq: 1,
    title: "Lead",
    details: "body",
    confidence: "high",
    provenance: "analyst",
    source_ids: [],
    marking: "unmarked",
    created_at: "2024-02-02T10:00:00Z",
    updated_at: "2024-02-02T10:00:00Z",
  },
];

const sources: Source[] = [
  {
    id: "s1",
    investigation_id: "c1",
    seq: 1,
    kind: "http",
    title: "Fetch",
    provenance: "collected",
    created_at: "2024-02-01T12:00:00Z",
  },
];

describe("TimelineView", () => {
  it("renders stream and hands as-of to graph callback", () => {
    const onInspect = vi.fn();
    const onSelect = vi.fn();
    render(
      <TimelineView
        events={events}
        findings={findings}
        sources={sources}
        entities={[
          {
            id: "ent1",
            investigation_id: "c1",
            seq: 1,
            kind: "domain",
            value: "example.com",
            label: "",
            notes: "",
            provenance: "collected",
            fields: [],
            source_ids: [],
            created_at: "2024-02-01T00:00:00Z",
            updated_at: "2024-02-01T00:00:00Z",
          },
        ]}
        onSelectEntity={onSelect}
        onInspectGraphAsOf={onInspect}
      />,
    );
    expect(screen.getByTestId("timeline-view")).toBeInTheDocument();
    expect(screen.getByTestId("timeline-histogram")).toBeInTheDocument();
    fireEvent.click(screen.getAllByTestId("timeline-inspect-asof")[0]!);
    expect(onInspect).toHaveBeenCalledWith("2024-02-01T10:00:00Z");
    fireEvent.click(screen.getByTestId("filter-type-finding"));
    expect(screen.getAllByTestId("timeline-item-finding")).toHaveLength(1);
  });
});
