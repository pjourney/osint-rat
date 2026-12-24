import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { GeoStudioView } from "../../api/types";
import { GeoMapStudio } from "./GeoMapStudio";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>("../../api/client");
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

const SAMPLE: GeoStudioView = {
  radius_km: 50,
  points: [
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
      provenance: "collected",
      marking: "tlp:amber",
      confidence: "unknown",
      country: "GB",
    },
  ],
  clusters: [
    {
      id: "cluster:nyc",
      lat: 40.73,
      lon: -73.99,
      member_ids: ["ent-nyc"],
      member_count: 2,
      max_spread_km: 5,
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
  asns: [
    {
      key: "AS64500",
      entity_count: 1,
      mapped_count: 1,
      unmapped_count: 0,
      tlp_distribution: { unmarked: 1 },
    },
  ],
  cidrs: [
    {
      key: "192.0.2.0/24",
      entity_count: 2,
      mapped_count: 2,
      unmapped_count: 0,
      tlp_distribution: { "tlp:green": 1, "tlp:amber": 1 },
    },
  ],
  mapped_entities: 2,
  mapped_events: 0,
  unmapped_entities: 3,
  total_entities: 5,
  geojson: { type: "FeatureCollection", features: [] },
};

function mockClient(view: GeoStudioView = SAMPLE): ApiClient {
  return {
    getGeoStudio: vi.fn(async () => view),
  } as unknown as ApiClient;
}

describe("GeoMapStudio", () => {
  it("renders the offline map, clusters, and synced table selection", async () => {
    const onOpenInspector = vi.fn();
    const onFocusInGraph = vi.fn();
    render(
      <GeoMapStudio
        client={mockClient()}
        caseId="case-1"
        caseMarking="tlp:amber"
        onOpenInspector={onOpenInspector}
        onFocusInGraph={onFocusInGraph}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId("geo-map-studio")).toBeInTheDocument();
      expect(screen.getByTestId("geo-studio-marker-ent-nyc")).toBeInTheDocument();
    });
    expect(screen.getByTestId("geo-studio-stat-mapped")).toHaveTextContent("2 mapped");
    expect(screen.getByTestId("geo-studio-arc-rel-1")).toBeInTheDocument();
    expect(screen.getByTestId("geo-studio-cluster-cluster:nyc")).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("geo-studio-marker-ent-nyc"));
    expect(screen.getByTestId("geo-studio-inspector")).toBeInTheDocument();
    fireEvent.click(screen.getByTestId("geo-studio-inspect-entity"));
    expect(onOpenInspector).toHaveBeenCalledWith("ent-nyc");
    fireEvent.click(screen.getByTestId("geo-studio-open-graph"));
    expect(onFocusInGraph).toHaveBeenCalledWith("ent-nyc");
  });

  it("switches to clusters and infrastructure tabs", async () => {
    render(
      <GeoMapStudio
        client={mockClient()}
        caseId="case-1"
        onOpenInspector={vi.fn()}
        onFocusInGraph={vi.fn()}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("geo-studio-tab-clusters")).toBeInTheDocument();
    });
    fireEvent.click(screen.getByTestId("geo-studio-tab-clusters"));
    expect(screen.getByTestId("geo-studio-clusters-panel")).toBeInTheDocument();
    fireEvent.click(screen.getByTestId("geo-studio-tab-infrastructure"));
    expect(screen.getByTestId("geo-studio-infra-panel")).toBeInTheDocument();
    expect(screen.getByTestId("geo-studio-rollup-country")).toHaveTextContent("US");
    expect(screen.getByTestId("geo-studio-rollup-asn")).toHaveTextContent("AS64500");
    expect(screen.getByTestId("geo-studio-rollup-cidr")).toHaveTextContent("192.0.2.0/24");
  });

  it("reloads when the radius selector changes and shows empty guidance", async () => {
    const client = mockClient({
      ...SAMPLE,
      points: [],
      clusters: [],
      arcs: [],
      mapped_entities: 0,
    });
    render(
      <GeoMapStudio
        client={client}
        caseId="empty"
        onOpenInspector={vi.fn()}
        onFocusInGraph={vi.fn()}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("geo-studio-empty-state")).toBeInTheDocument();
    });
    fireEvent.click(screen.getByTestId("geo-studio-radius-250"));
    await waitFor(() => {
      expect(client.getGeoStudio).toHaveBeenCalledWith(
        "empty",
        expect.objectContaining({ radiusKm: 250 }),
      );
    });
  });
});
