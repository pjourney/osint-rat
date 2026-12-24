import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { GeoView } from "../../api/types";
import { GeoMapView } from "./GeoMapView";
import { createDefaultGeoFilters, filterGeoFeatures, toggleFilterValue } from "./geoFilters";

const SAMPLE_GEO: GeoView = {
  points: [
    {
      id: "ent-nyc",
      record_kind: "entity",
      entity_kind: "ip",
      label: "NYC edge",
      short_ref: "E-1",
      lat: 40.7128,
      lon: -74.006,
      provenance: "collected",
      timestamp: "2024-02-01T10:00:00Z",
      source_count: 1,
    },
    {
      id: "ent-london",
      record_kind: "entity",
      entity_kind: "ip",
      label: "London edge",
      short_ref: "E-2",
      lat: 51.5074,
      lon: -0.1278,
      provenance: "external",
      timestamp: "2024-02-02T10:00:00Z",
      source_count: 1,
    },
    {
      id: "evt-paris",
      record_kind: "event",
      entity_kind: "observed",
      label: "Paris sighting",
      short_ref: "V-1",
      lat: 48.8566,
      lon: 2.3522,
      provenance: "analyst",
      timestamp: "2024-03-01T10:00:00Z",
      source_count: 1,
    },
  ],
  arcs: [
    {
      relationship_id: "rel-1",
      kind: "resolves_to",
      from_id: "ent-nyc",
      to_id: "ent-london",
      from_lat: 40.7128,
      from_lon: -74.006,
      to_lat: 51.5074,
      to_lon: -0.1278,
      distance_km: 5570.2,
      provenance: "collected",
    },
  ],
  geolocated_entities: 2,
  geolocated_events: 1,
  geolocated_arcs: 1,
  total_entities: 2,
  bounds: {
    min_lat: 40.7128,
    max_lat: 51.5074,
    min_lon: -74.006,
    max_lon: 2.3522,
  },
};

function mockClient(view: GeoView = SAMPLE_GEO): ApiClient {
  return {
    getGeo: vi.fn(async () => view),
  } as unknown as ApiClient;
}

describe("geoFilters", () => {
  it("filters by record kind and provenance", () => {
    let filters = createDefaultGeoFilters();
    filters = {
      ...filters,
      recordKinds: toggleFilterValue(filters.recordKinds, "entity"),
      provenances: toggleFilterValue(filters.provenances, "COL"),
    };
    const actual = filterGeoFeatures(SAMPLE_GEO.points, filters);
    expect(actual).toHaveLength(1);
    expect(actual[0]?.id).toBe("ent-nyc");
  });
});

describe("GeoMapView", () => {
  it("renders markers, filters by type, and hands selection to inspector/graph", async () => {
    const onOpenInspector = vi.fn();
    const onFocusInGraph = vi.fn();
    render(
      <GeoMapView
        client={mockClient()}
        caseId="case-1"
        onOpenInspector={onOpenInspector}
        onFocusInGraph={onFocusInGraph}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId("geo-map-view")).toBeInTheDocument();
      expect(screen.getByTestId("geo-marker-ent-nyc")).toBeInTheDocument();
    });
    expect(screen.getByTestId("geo-stat-entities")).toHaveTextContent("2 entities");
    expect(screen.getByTestId("geo-arc-rel-1")).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("geo-filter-type-event"));
    expect(screen.queryByTestId("geo-marker-ent-nyc")).not.toBeInTheDocument();
    expect(screen.getByTestId("geo-marker-evt-paris")).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("geo-filter-type-event"));
    fireEvent.click(screen.getByTestId("geo-marker-ent-nyc"));
    expect(screen.getByTestId("geo-selection-panel")).toBeInTheDocument();
    fireEvent.click(screen.getByTestId("geo-open-inspector"));
    expect(onOpenInspector).toHaveBeenCalledWith("ent-nyc");
    fireEvent.click(screen.getByTestId("geo-focus-graph"));
    expect(onFocusInGraph).toHaveBeenCalledWith("ent-nyc");
  });

  it("shows empty-state guidance when the case has no coordinates", async () => {
    render(
      <GeoMapView
        client={mockClient({
          points: [],
          arcs: [],
          geolocated_entities: 0,
          geolocated_events: 0,
          geolocated_arcs: 0,
          total_entities: 3,
          bounds: null,
        })}
        caseId="empty"
        onOpenInspector={vi.fn()}
        onFocusInGraph={vi.fn()}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("geo-empty-state")).toBeInTheDocument();
    });
    expect(screen.getByTestId("geo-empty-state")).toHaveTextContent("lat");
    expect(screen.getByTestId("geo-empty-state")).toHaveTextContent("coordinates");
  });
});
