import { describe, expect, it, vi } from "vitest";
import type { Entity, OqlMatch, SavedView } from "../../api/types";
import {
  GRAPH_LENS_OQL_PLACEHOLDER,
  createEmptyGraphLensSnapshot,
  encodeLensDescription,
} from "../graph/lensState";
import {
  OQL_TEMPLATES,
  OQL_TOKEN_CHIPS,
  buildOqlExportRows,
  canSaveView,
  collectMatchEntityIds,
  escapeCsvField,
  formatElapsedMs,
  formatOqlMatchesCsv,
  formatOqlMatchesJson,
  insertTokenAtCursor,
  listAnalystSavedViews,
  nextSortState,
  oqlExportFilename,
  pushRecentQuery,
  sortOqlMatches,
} from "./oqlState";

const matches: OqlMatch[] = [
  {
    entity_id: "e1",
    kind: "domain",
    value: "alpha.example",
    label: "Alpha",
    degree: 2,
    created_at: "2024-01-02T00:00:00Z",
  },
  {
    entity_id: "e2",
    kind: "ip",
    value: "1.2.3.4",
    label: "Beta",
    degree: 5,
    created_at: "2024-01-01T00:00:00Z",
  },
  {
    entity_id: "e3",
    kind: "domain",
    value: 'say "hi", please',
    label: "Gamma\nLine",
    degree: 5,
    created_at: "2024-01-03T00:00:00Z",
  },
];

const entities: Entity[] = [
  {
    id: "e1",
    investigation_id: "c1",
    seq: 1,
    kind: "domain",
    value: "alpha.example",
    label: "Alpha",
    notes: "",
    provenance: "collected",
    fields: [
      ["marking", "tlp:green"],
      ["admiralty", "B2"],
    ],
    source_ids: [],
    created_at: "2024-01-02T00:00:00Z",
    updated_at: "2024-01-02T00:00:00Z",
  },
  {
    id: "e2",
    investigation_id: "c1",
    seq: 2,
    kind: "ip",
    value: "1.2.3.4",
    label: "Beta",
    notes: "",
    provenance: "external",
    fields: { marking: "tlp:amber" },
    source_ids: [],
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
  },
];

describe("oqlState templates and tokens", () => {
  it("ships curated templates covering high-confidence, infra, TLP, leads, and recent", () => {
    const ids = OQL_TEMPLATES.map((template) => template.id);
    expect(ids).toEqual(
      expect.arrayContaining([
        "high-confidence",
        "domains",
        "ips",
        "domains-ips",
        "tlp-green",
        "uncorroborated",
        "recent",
        "collected",
      ]),
    );
    for (const template of OQL_TEMPLATES) {
      expect(template.query.trim().length).toBeGreaterThan(0);
      expect(template.query).not.toMatch(/localStorage|eval\(|http:\/\//i);
    }
  });

  it("exposes field and operator chips for composer insertion", () => {
    expect(OQL_TOKEN_CHIPS.some((chip) => chip.kind === "field")).toBe(true);
    expect(OQL_TOKEN_CHIPS.some((chip) => chip.kind === "operator")).toBe(true);
    expect(OQL_TOKEN_CHIPS.find((chip) => chip.id === "field-kind")?.insert).toBe(
      "kind = ",
    );
    expect(OQL_TOKEN_CHIPS.find((chip) => chip.id === "op-and")?.insert).toBe(" AND ");
  });
});

describe("oqlState composer helpers", () => {
  it("inserts tokens at the cursor without clobbering the rest of the query", () => {
    const result = insertTokenAtCursor("kind = domain", " AND degree >= 1", 13);
    expect(result.query).toBe("kind = domain AND degree >= 1");
    expect(result.cursor).toBe("kind = domain AND degree >= 1".length);
  });

  it("replaces a selected range when inserting", () => {
    const result = insertTokenAtCursor("kind = domain", "ip", 7, 13);
    expect(result.query).toBe("kind = ip");
    expect(result.cursor).toBe(9);
  });

  it("keeps recent query history session-scoped, deduped, and capped", () => {
    const first = pushRecentQuery([], "kind = domain");
    const second = pushRecentQuery(first, "kind = ip");
    const third = pushRecentQuery(second, "kind = domain");
    expect(third).toEqual(["kind = domain", "kind = ip"]);
    const capped = pushRecentQuery(
      Array.from({ length: 20 }, (_, index) => `q${index}`),
      "fresh",
      3,
    );
    expect(capped).toEqual(["fresh", "q0", "q1"]);
    expect(pushRecentQuery(["a"], "   ")).toEqual(["a"]);
  });
});

describe("oqlState sorting and views", () => {
  it("sorts matches deterministically by key and direction", () => {
    const byDegreeDesc = sortOqlMatches(matches, {
      key: "degree",
      ascending: false,
    });
    expect(byDegreeDesc.map((match) => match.entity_id)).toEqual(["e2", "e3", "e1"]);

    const byLabelAsc = sortOqlMatches(matches, { key: "label", ascending: true });
    expect(byLabelAsc.map((match) => match.label)).toEqual(["Alpha", "Beta", "Gamma\nLine"]);

    const entityById = new Map(entities.map((entity) => [entity.id, entity]));
    const byProv = sortOqlMatches(
      matches.slice(0, 2),
      { key: "provenance", ascending: true },
      entityById,
    );
    expect(byProv.map((match) => match.entity_id)).toEqual(["e1", "e2"]);
  });

  it("toggles sort direction when the same key is clicked again", () => {
    expect(nextSortState({ key: "degree", ascending: false }, "degree")).toEqual({
      key: "degree",
      ascending: true,
    });
    expect(nextSortState({ key: "degree", ascending: false }, "label")).toEqual({
      key: "label",
      ascending: true,
    });
  });

  it("filters graph-lens SavedViews out of the analyst rail", () => {
    const views: SavedView[] = [
      {
        id: "v1",
        investigation_id: "c1",
        name: "domains",
        query: "kind = domain",
        created_at: "2024-01-01T00:00:00Z",
        updated_at: "2024-01-01T00:00:00Z",
      },
      {
        id: "v2",
        investigation_id: "c1",
        name: "lens",
        query: GRAPH_LENS_OQL_PLACEHOLDER,
        description: encodeLensDescription(createEmptyGraphLensSnapshot()),
        created_at: "2024-01-01T00:00:00Z",
        updated_at: "2024-01-01T00:00:00Z",
      },
    ];
    expect(listAnalystSavedViews(views).map((view) => view.name)).toEqual(["domains"]);
  });

  it("gates save on non-empty name and query while idle", () => {
    expect(canSaveView({ name: "  ", query: "kind = domain", busy: false })).toBe(false);
    expect(canSaveView({ name: "domains", query: "", busy: false })).toBe(false);
    expect(canSaveView({ name: "domains", query: "kind = domain", busy: true })).toBe(
      false,
    );
    expect(canSaveView({ name: "domains", query: "kind = domain", busy: false })).toBe(
      true,
    );
  });
});

describe("oqlState CSV/JSON export", () => {
  it("escapes RFC 4180 special characters", () => {
    expect(escapeCsvField('say "hi"')).toBe('"say ""hi"""');
    expect(escapeCsvField("a,b")).toBe('"a,b"');
    expect(escapeCsvField("line\nbreak")).toBe('"line\nbreak"');
    expect(escapeCsvField("plain")).toBe("plain");
  });

  it("formats deterministic CSV and JSON export payloads", () => {
    const entityById = new Map(entities.map((entity) => [entity.id, entity]));
    const rows = buildOqlExportRows(matches.slice(0, 2), entityById);
    const csv = formatOqlMatchesCsv(rows);
    expect(csv.startsWith("entity_id,kind,label,value,degree,created_at,provenance,marking,admiralty")).toBe(
      true,
    );
    expect(csv).toContain("e1,domain,Alpha,alpha.example,2,2024-01-02T00:00:00Z,collected,tlp:green,B2");
    expect(csv).toContain("tlp:amber");
    expect(csv.endsWith("\r\n")).toBe(true);

    const tricky = formatOqlMatchesCsv(
      buildOqlExportRows([matches[2]!], new Map()),
    );
    expect(tricky).toContain('"Gamma\nLine"');
    expect(tricky).toContain('"say ""hi"", please"');

    const json = formatOqlMatchesJson(rows);
    expect(JSON.parse(json)).toEqual(rows);
    expect(oqlExportFilename("Case #1!", "csv")).toBe("oql-results-Case-1.csv");
  });

  it("collects unique match entity ids in order", () => {
    expect(
      collectMatchEntityIds([
        matches[0]!,
        matches[0]!,
        matches[1]!,
      ]),
    ).toEqual(["e1", "e2"]);
  });

  it("formats elapsed timing badges", () => {
    expect(formatElapsedMs(1000, 1042)).toBe("42 ms");
    expect(formatElapsedMs(0, 2500)).toBe("2.50 s");
  });
});

describe("oqlState download wiring", () => {
  it("builds a blob download without touching storage APIs", async () => {
    const { downloadOqlExport } = await import("./oqlState");
    const createObjectURL = vi.fn(() => "blob:oql");
    const revokeObjectURL = vi.fn();
    const click = vi.fn();
    const originalCreate = URL.createObjectURL;
    const originalRevoke = URL.revokeObjectURL;
    const originalCreateElement = document.createElement.bind(document);
    URL.createObjectURL = createObjectURL;
    URL.revokeObjectURL = revokeObjectURL;
    vi.spyOn(document, "createElement").mockImplementation((tagName: string) => {
      const element = originalCreateElement(tagName);
      if (tagName === "a") {
        element.click = click;
      }
      return element;
    });
    try {
      downloadOqlExport("a,b\r\n", "oql.csv", "text/csv");
      expect(createObjectURL).toHaveBeenCalled();
      expect(click).toHaveBeenCalled();
      expect(revokeObjectURL).toHaveBeenCalledWith("blob:oql");
    } finally {
      URL.createObjectURL = originalCreate;
      URL.revokeObjectURL = originalRevoke;
      vi.restoreAllMocks();
    }
  });
});
