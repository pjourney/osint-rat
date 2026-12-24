import { describe, expect, it } from "vitest";
import type { GeoStudioPoint, GeoStudioView } from "../../api/types";
import {
  createInitialGeoStudioState,
  escapeGeoStudioCsvField,
  filterGeoStudioArcs,
  filterGeoStudioClusters,
  filterGeoStudioPoints,
  formatGeoStudioGeoJson,
  formatGeoStudioPointsCsv,
  geoStudioBounds,
  geoStudioExportFilename,
  patchGeoStudioState,
  rollupSummary,
  syncGeoStudioMarkingCeiling,
  toggleGeoStudioSetValue,
  uniqueGeoStudioEntityTypes,
} from "./geoState";

const POINTS: GeoStudioPoint[] = [
  {
    id: "ent-nyc",
    record_kind: "entity",
    entity_type: "ip",
    label: "NYC edge",
    short_ref: "E-5",
    lat: 40.758,
    lon: -73.9855,
    provenance: "collected",
    marking: "tlp:green",
    confidence: "unknown",
    country: "US",
    asn: "AS64500",
    cidr: "192.0.2.0/24",
    ip: "192.0.2.10",
  },
  {
    id: "ent-lon",
    record_kind: "entity",
    entity_type: "ip",
    label: "London edge",
    short_ref: "E-6",
    lat: 51.5074,
    lon: -0.1278,
    provenance: "external",
    marking: "tlp:amber",
    confidence: "high",
    country: "GB",
    ip: "192.0.2.20",
  },
  {
    id: "evt-paris",
    record_kind: "event",
    entity_type: "observed",
    label: "Paris sighting",
    short_ref: "V-1",
    lat: 48.8566,
    lon: 2.3522,
    provenance: "analyst",
    marking: "unmarked",
    confidence: "unknown",
    country: "FR",
  },
];

const VIEW: GeoStudioView = {
  radius_km: 50,
  points: POINTS,
  clusters: [
    {
      id: "cluster:ent-nyc:loc-nyc",
      lat: 40.73,
      lon: -73.99,
      member_ids: ["ent-nyc", "loc-nyc"],
      member_count: 2,
      max_spread_km: 5.2,
      shared_countries: ["US"],
      shared_asns: [],
    },
  ],
  arcs: [
    {
      relationship_id: "rel-1",
      kind: "resolves_to",
      directed: true,
      from_id: "ent-nyc",
      to_id: "ent-lon",
      from_lat: 40.758,
      from_lon: -73.9855,
      to_lat: 51.5074,
      to_lon: -0.1278,
      distance_km: 5570,
      provenance: "collected",
      marking: "tlp:amber",
    },
  ],
  countries: [
    {
      key: "US",
      entity_count: 2,
      mapped_count: 1,
      unmapped_count: 1,
      tlp_distribution: { "tlp:green": 2 },
    },
  ],
  asns: [],
  cidrs: [],
  mapped_entities: 2,
  mapped_events: 1,
  unmapped_entities: 4,
  total_entities: 6,
  geojson: { type: "FeatureCollection", features: [] },
};

describe("geoState", () => {
  it("creates a default studio state from the case marking", () => {
    const state = createInitialGeoStudioState("tlp:amber");
    expect(state.tab).toBe("map");
    expect(state.radiusKm).toBe(50);
    expect(state.maxMarking).toBe("tlp:amber");
    expect(state.showArcs).toBe(true);
  });

  it("syncs the TLP ceiling when the case marking changes", () => {
    const state = createInitialGeoStudioState("tlp:green");
    const next = syncGeoStudioMarkingCeiling(
      { ...state, selectedId: "ent-nyc" },
      "tlp:amber",
    );
    expect(next.maxMarking).toBe("tlp:amber");
    expect(next.selectedId).toBeNull();
  });

  it("filters points by type, provenance, and search", () => {
    const state = patchGeoStudioState(createInitialGeoStudioState(), {
      entityTypes: toggleGeoStudioSetValue(new Set(), "ip"),
      provenances: toggleGeoStudioSetValue(new Set(), "COL"),
      searchQuery: "nyc",
    });
    const actual = filterGeoStudioPoints(POINTS, state);
    expect(actual).toHaveLength(1);
    expect(actual[0]?.id).toBe("ent-nyc");
    expect(uniqueGeoStudioEntityTypes(POINTS)).toEqual(["ip", "observed"]);
  });

  it("hides arcs and clusters when toggled off or endpoints are filtered", () => {
    const visible = new Set(["ent-nyc"]);
    expect(filterGeoStudioArcs(VIEW.arcs, visible, true)).toHaveLength(0);
    expect(filterGeoStudioArcs(VIEW.arcs, new Set(["ent-nyc", "ent-lon"]), false)).toHaveLength(
      0,
    );
    expect(filterGeoStudioClusters(VIEW.clusters, visible, true)).toHaveLength(1);
    expect(filterGeoStudioClusters(VIEW.clusters, visible, false)).toHaveLength(0);
  });

  it("builds RFC 4180 CSV and GeoJSON from the redacted server payload", () => {
    expect(escapeGeoStudioCsvField('NYC, "edge"')).toBe('"NYC, ""edge"""');
    const csv = formatGeoStudioPointsCsv(POINTS);
    expect(csv.startsWith("id,record_kind,entity_type")).toBe(true);
    expect(csv).toContain("ent-nyc");
    expect(csv.endsWith("\r\n")).toBe(true);
    const geojson = formatGeoStudioGeoJson(VIEW);
    expect(geojson).toContain("FeatureCollection");
    expect(geoStudioExportFilename("Case 1", "csv")).toBe("geo-map-studio-Case-1.csv");
    expect(geoStudioBounds(POINTS)?.min_lat).toBe(40.758);
    expect(rollupSummary(VIEW.countries)).toEqual({
      groups: 1,
      entities: 2,
      mapped: 1,
      unmapped: 1,
    });
  });
});
