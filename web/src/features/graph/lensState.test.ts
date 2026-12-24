import { describe, expect, it } from "vitest";
import type { Entity, SavedView } from "../../api/types";
import {
  GRAPH_LENS_ENVELOPE_PREFIX,
  GRAPH_LENS_OQL_PLACEHOLDER,
  captureGraphLens,
  createEmptyGraphLensSnapshot,
  decodeLensDescription,
  encodeLensDescription,
  filterEntitiesByLens,
  formatLensCaption,
  isPinnedLensView,
  listPinnedLenses,
  savedViewBodyFromLens,
} from "./lensState";

const CASE_ID = "11111111-1111-1111-1111-111111111111";

function entity(partial: Partial<Entity> & Pick<Entity, "id" | "kind" | "value">): Entity {
  return {
    investigation_id: CASE_ID,
    seq: 1,
    label: "",
    notes: "",
    provenance: "collected",
    fields: [],
    source_ids: [],
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
    ...partial,
  };
}

describe("captureGraphLens", () => {
  it("normalizes arrays and trims strings deterministically", () => {
    const actual = captureGraphLens({
      layoutMode: "radial",
      searchQuery: "  example  ",
      kindFilters: ["IP", "domain", "domain"],
      provenanceFilters: ["AI", "COL", "COL"],
      tlpCeiling: "tlp:amber",
      asOf: " 2024-06-01T00:00:00Z ",
      selectedEntityIds: ["b", "a", "a"],
      focusedEntityId: " a ",
      showLegend: false,
      showBanner: true,
    });
    expect(actual).toEqual({
      version: 1,
      layoutMode: "radial",
      searchQuery: "example",
      kindFilters: ["domain", "ip"],
      provenanceFilters: ["AI", "COL"],
      tlpCeiling: "tlp:amber",
      asOf: "2024-06-01T00:00:00Z",
      diffFrom: null,
      diffTo: null,
      selectedEntityIds: ["a", "b"],
      focusedEntityId: "a",
      showLegend: false,
      showBanner: true,
    });
  });

  it("defaults empty lens to legend and banner on", () => {
    const actual = createEmptyGraphLensSnapshot();
    expect(actual.showLegend).toBe(true);
    expect(actual.showBanner).toBe(true);
    expect(actual.layoutMode).toBe("force");
  });
});

describe("lens envelope", () => {
  it("round-trips through SavedView description encoding", () => {
    const snapshot = captureGraphLens({
      layoutMode: "community",
      kindFilters: ["domain"],
      provenanceFilters: ["EXT"],
      tlpCeiling: "tlp:green",
      asOf: "2024-01-02T00:00:00Z",
      diffFrom: "2024-01-01T00:00:00Z",
      diffTo: "2024-01-03T00:00:00Z",
      selectedEntityIds: ["e1"],
      focusedEntityId: "e1",
    });
    const encoded = encodeLensDescription(snapshot);
    expect(encoded.startsWith(GRAPH_LENS_ENVELOPE_PREFIX)).toBe(true);
    const decoded = decodeLensDescription(encoded);
    expect(decoded).toEqual(snapshot);
    const again = encodeLensDescription(decoded!);
    expect(again).toBe(encoded);
  });

  it("rejects non-lens descriptions and bad JSON", () => {
    expect(decodeLensDescription("plain OQL note")).toBeNull();
    expect(decodeLensDescription(`${GRAPH_LENS_ENVELOPE_PREFIX}{`)).toBeNull();
    expect(decodeLensDescription(`${GRAPH_LENS_ENVELOPE_PREFIX}{"version":2}`)).toBeNull();
  });

  it("builds a valid saveView body with OQL placeholder", () => {
    const snapshot = captureGraphLens({ layoutMode: "force", tlpCeiling: "tlp:clear" });
    const body = savedViewBodyFromLens("Amber Focus", snapshot);
    expect(body.name).toBe("Amber Focus");
    expect(body.query).toBe(GRAPH_LENS_OQL_PLACEHOLDER);
    expect(body.default_max_marking).toBe("tlp:clear");
    expect(body.description.startsWith(GRAPH_LENS_ENVELOPE_PREFIX)).toBe(true);
  });

  it("lists only pinned lens views sorted by name", () => {
    const lens = captureGraphLens({ layoutMode: "triad", provenanceFilters: ["COL"] });
    const views: SavedView[] = [
      {
        id: "v2",
        investigation_id: CASE_ID,
        name: "zeta",
        description: encodeLensDescription(lens),
        query: GRAPH_LENS_OQL_PLACEHOLDER,
        created_at: "2024-01-01T00:00:00Z",
        updated_at: "2024-01-01T00:00:00Z",
      },
      {
        id: "v1",
        investigation_id: CASE_ID,
        name: "alpha",
        description: encodeLensDescription(lens),
        query: GRAPH_LENS_OQL_PLACEHOLDER,
        created_at: "2024-01-01T00:00:00Z",
        updated_at: "2024-01-01T00:00:00Z",
      },
      {
        id: "v3",
        investigation_id: CASE_ID,
        name: "domains",
        description: "all domains",
        query: "kind = domain",
        created_at: "2024-01-01T00:00:00Z",
        updated_at: "2024-01-01T00:00:00Z",
      },
    ];
    const pinned = listPinnedLenses(views);
    expect(pinned.map((item) => item.name)).toEqual(["alpha", "zeta"]);
    expect(isPinnedLensView(views[2]!)).toBe(false);
  });
});

describe("formatLensCaption / filterEntitiesByLens", () => {
  it("formats a deterministic caption", () => {
    const caption = formatLensCaption(
      captureGraphLens({
        layoutMode: "force",
        asOf: "2024-05-01T00:00:00Z",
        kindFilters: ["domain"],
        provenanceFilters: ["COL", "EXT"],
      }),
    );
    expect(caption).toBe(
      "As-Of: 2024-05-01T00:00:00Z · Kinds: domain · Prov: COL,EXT",
    );
  });

  it("filters by kind, provenance, search, and TLP ceiling", () => {
    const entities = [
      entity({
        id: "e1",
        kind: "domain",
        value: "evil.example",
        label: "Evil",
        provenance: "collected",
        fields: [["marking", "tlp:green"]],
      }),
      entity({
        id: "e2",
        kind: "ip",
        value: "192.0.2.1",
        provenance: "agent",
        fields: [["marking", "tlp:red"]],
      }),
      entity({
        id: "e3",
        kind: "domain",
        value: "safe.example",
        provenance: "external",
        fields: [["marking", "tlp:clear"]],
      }),
    ];
    const snapshot = captureGraphLens({
      layoutMode: "force",
      kindFilters: ["domain"],
      provenanceFilters: ["COL", "EXT"],
      tlpCeiling: "tlp:green",
      searchQuery: "evil",
    });
    const actual = filterEntitiesByLens(entities, snapshot, (item) => String(item.kind));
    expect(actual.map((item) => item.id)).toEqual(["e1"]);
  });
});
