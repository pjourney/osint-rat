import { describe, expect, it } from "vitest";
import type { GeoView } from "../../api/types";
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
  ],
  arcs: [],
  geolocated_entities: 2,
  geolocated_events: 0,
  geolocated_arcs: 0,
  total_entities: 2,
  bounds: null,
};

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
