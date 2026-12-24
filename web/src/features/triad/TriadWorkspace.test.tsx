import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type {
  CaseEvent,
  Entity,
  Finding,
  GeoView,
  Relationship,
  Source,
} from "../../api/types";
import { TriadWorkspace } from "./TriadWorkspace";

const ENTITIES: Entity[] = [
  {
    id: "ent-a",
    investigation_id: "case-1",
    seq: 1,
    kind: "ip",
    value: "1.1.1.1",
    label: "NYC edge",
    notes: "",
    provenance: "collected",
    fields: [],
    source_ids: ["src-1"],
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
  },
  {
    id: "ent-b",
    investigation_id: "case-1",
    seq: 2,
    kind: "ip",
    value: "2.2.2.2",
    label: "London edge",
    notes: "",
    provenance: "external",
    fields: [],
    source_ids: ["src-2"],
    created_at: "2024-02-01T00:00:00Z",
    updated_at: "2024-02-01T00:00:00Z",
  },
  {
    id: "ent-c",
    investigation_id: "case-1",
    seq: 3,
    kind: "domain",
    value: "example.com",
    label: "Example",
    notes: "",
    provenance: "analyst",
    fields: [],
    source_ids: [],
    created_at: "2024-03-01T00:00:00Z",
    updated_at: "2024-03-01T00:00:00Z",
  },
];

const RELATIONSHIPS: Relationship[] = [
  {
    id: "rel-ab",
    investigation_id: "case-1",
    seq: 1,
    from_id: "ent-a",
    to_id: "ent-b",
    kind: "resolves_to",
    provenance: "collected",
    confidence: "high",
    notes: "",
    source_ids: [],
    created_at: "2024-02-01T00:00:00Z",
  },
];

const EVENTS: CaseEvent[] = [
  {
    id: "evt-1",
    investigation_id: "case-1",
    seq: 1,
    title: "Kickoff",
    started_at: "2024-01-01T00:00:00Z",
    provenance: "collected",
    created_at: "2024-01-01T00:00:00Z",
  },
  {
    id: "evt-2",
    investigation_id: "case-1",
    seq: 2,
    title: "Follow-up",
    started_at: "2024-02-01T00:00:00Z",
    provenance: "external",
    created_at: "2024-02-01T00:00:00Z",
  },
  {
    id: "evt-3",
    investigation_id: "case-1",
    seq: 3,
    title: "Close",
    started_at: "2024-03-01T00:00:00Z",
    provenance: "analyst",
    created_at: "2024-03-01T00:00:00Z",
  },
];

const FINDINGS: Finding[] = [
  {
    id: "f-1",
    investigation_id: "case-1",
    seq: 1,
    title: "Lead",
    details: "body",
    confidence: "high",
    provenance: "collected",
    source_ids: ["src-1"],
    marking: "unmarked",
    created_at: "2024-01-15T00:00:00Z",
    updated_at: "2024-01-15T00:00:00Z",
  },
];

const SOURCES: Source[] = [
  {
    id: "src-1",
    investigation_id: "case-1",
    seq: 1,
    kind: "http",
    title: "Fetch A",
    provenance: "collected",
    created_at: "2024-01-01T12:00:00Z",
  },
  {
    id: "src-2",
    investigation_id: "case-1",
    seq: 2,
    kind: "http",
    title: "Fetch B",
    provenance: "external",
    created_at: "2024-02-01T12:00:00Z",
  },
];

const GEO: GeoView = {
  points: [
    {
      id: "ent-a",
      record_kind: "entity",
      entity_kind: "ip",
      label: "NYC edge",
      short_ref: "E-1",
      lat: 40.7128,
      lon: -74.006,
      provenance: "collected",
      timestamp: "2024-01-01T00:00:00Z",
      source_count: 1,
    },
    {
      id: "ent-b",
      record_kind: "entity",
      entity_kind: "ip",
      label: "London edge",
      short_ref: "E-2",
      lat: 51.5074,
      lon: -0.1278,
      provenance: "external",
      timestamp: "2024-02-01T00:00:00Z",
      source_count: 1,
    },
    {
      id: "ent-c",
      record_kind: "entity",
      entity_kind: "domain",
      label: "Example",
      short_ref: "E-3",
      lat: 48.8566,
      lon: 2.3522,
      provenance: "analyst",
      timestamp: "2024-03-01T00:00:00Z",
      source_count: 1,
    },
  ],
  arcs: [
    {
      relationship_id: "rel-ab",
      kind: "resolves_to",
      from_id: "ent-a",
      to_id: "ent-b",
      from_lat: 40.7128,
      from_lon: -74.006,
      to_lat: 51.5074,
      to_lon: -0.1278,
      distance_km: 5570.2,
      provenance: "collected",
    },
  ],
  geolocated_entities: 3,
  geolocated_events: 0,
  geolocated_arcs: 1,
  total_entities: 3,
  bounds: {
    min_lat: 40.7128,
    max_lat: 51.5074,
    min_lon: -74.006,
    max_lon: 2.3522,
  },
};

function mockClient(view: GeoView = GEO): ApiClient {
  return {
    getGeo: vi.fn(async () => view),
    listViews: vi.fn(async () => ({ views: [] })),
    saveView: vi.fn(async () => ({
      id: "view-1",
      investigation_id: "case-1",
      name: "lens",
      query: "degree >= 0",
      description: "",
      created_at: "2024-01-01T00:00:00Z",
      updated_at: "2024-01-01T00:00:00Z",
    })),
    deleteView: vi.fn(async () => ({
      id: "view-1",
      investigation_id: "case-1",
      name: "lens",
      query: "degree >= 0",
      created_at: "2024-01-01T00:00:00Z",
      updated_at: "2024-01-01T00:00:00Z",
    })),
  } as unknown as ApiClient;
}

function renderTriad(onSelectEntity = vi.fn(), onExpandView = vi.fn()) {
  return render(
    <TriadWorkspace
      client={mockClient()}
      caseId="case-1"
      entities={ENTITIES}
      relationships={RELATIONSHIPS}
      events={EVENTS}
      findings={FINDINGS}
      sources={SOURCES}
      onSelectEntity={onSelectEntity}
      onExpandView={onExpandView}
    />,
  );
}

describe("TriadWorkspace", () => {
  it("renders all three synchronized panes and switches layouts", async () => {
    renderTriad();
    await waitFor(() => {
      expect(screen.getByTestId("triad-map-marker-ent-a")).toBeInTheDocument();
    });
    expect(screen.getByTestId("triad-graph-pane")).toBeInTheDocument();
    expect(screen.getByTestId("triad-map-pane")).toBeInTheDocument();
    expect(screen.getByTestId("triad-timeline-pane")).toBeInTheDocument();
    expect(screen.getByTestId("triad-layout-triad")).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("triad-layout-btn-graph-map"));
    expect(screen.getByTestId("triad-layout-graph-map")).toBeInTheDocument();
    expect(screen.queryByTestId("triad-timeline-pane")).not.toBeInTheDocument();
    expect(screen.getByTestId("triad-graph-pane")).toBeInTheDocument();
    expect(screen.getByTestId("triad-map-pane")).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("triad-layout-btn-graph-timeline"));
    expect(screen.getByTestId("triad-layout-graph-timeline")).toBeInTheDocument();
    expect(screen.queryByTestId("triad-map-pane")).not.toBeInTheDocument();
    expect(screen.getByTestId("triad-timeline-pane")).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("triad-layout-btn-map-timeline"));
    expect(screen.getByTestId("triad-layout-map-timeline")).toBeInTheDocument();
    expect(screen.queryByTestId("triad-graph-pane")).not.toBeInTheDocument();
    expect(screen.getByTestId("triad-map-pane")).toBeInTheDocument();
    expect(screen.getByTestId("triad-timeline-pane")).toBeInTheDocument();
  });

  it("cross-brushes graph selection into map, timeline, and inspector callback", async () => {
    const onSelectEntity = vi.fn();
    renderTriad(onSelectEntity);
    await waitFor(() => {
      expect(screen.getByTestId("triad-graph-node-ent-a")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId("triad-graph-node-ent-a"));
    expect(onSelectEntity).toHaveBeenCalledWith("ent-a");
    expect(screen.getByTestId("triad-clear-selection")).toBeInTheDocument();

    const marker = screen.getByTestId("triad-map-marker-ent-a");
    expect(marker.querySelector("circle")?.getAttribute("r")).toBe("5.5");

    const relatedFinding = screen.getByTestId("triad-timeline-item-finding:f-1");
    expect(relatedFinding).toHaveStyle({ opacity: "1" });
  });

  it("narrows map and graph counts when a timeline histogram bucket is clicked", async () => {
    renderTriad();
    await waitFor(() => {
      expect(screen.getByTestId("triad-counts")).toHaveTextContent("Graph: 3 nodes");
    });
    expect(screen.getByTestId("triad-counts")).toHaveTextContent("Map: 3 pts");

    const histogram = screen.getByTestId("timeline-histogram");
    const buckets = within(histogram).getAllByTestId(/histogram-bucket-/);
    expect(buckets.length).toBeGreaterThan(0);
    fireEvent.click(buckets[0]!);

    await waitFor(() => {
      const counts = screen.getByTestId("triad-counts").textContent ?? "";
      expect(counts.includes("Graph: 3 nodes")).toBe(false);
    });
    expect(screen.getByTestId("triad-clear-time")).toBeInTheDocument();
  });

  it("saves and reapplies an analytical lens", async () => {
    const onSelectEntity = vi.fn();
    renderTriad(onSelectEntity);
    await waitFor(() => {
      expect(screen.getByTestId("triad-graph-node-ent-a")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId("triad-prov-COL"));
    fireEvent.click(screen.getByTestId("triad-layout-btn-graph-map"));
    fireEvent.click(screen.getByTestId("triad-graph-node-ent-a"));
    fireEvent.change(screen.getByTestId("triad-lens-name"), {
      target: { value: "COL focus" },
    });
    fireEvent.click(screen.getByTestId("triad-lens-save"));

    const lensButton = await screen.findByRole("button", { name: "COL focus" });
    expect(lensButton).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("triad-layout-btn-triad"));
    fireEvent.click(screen.getByTestId("triad-clear-selection"));
    fireEvent.click(screen.getByTestId("triad-prov-COL"));
    expect(screen.getByTestId("triad-layout-triad")).toBeInTheDocument();

    fireEvent.click(lensButton);
    expect(screen.getByTestId("triad-layout-graph-map")).toBeInTheDocument();
    expect(onSelectEntity).toHaveBeenCalledWith("ent-a");
  });
});
