import { describe, expect, it, vi } from "vitest";
import { triggerBlobDownload } from "../../api/client";
import type { StixImportPreviewReport, StixIndicatorRow } from "../../api/types";
import {
  acceptStixFileName,
  canCommitStixPreview,
  checkJsonSyntax,
  createInitialStixState,
  downloadIndicatorsCsv,
  downloadStixBundle,
  escapeCsvField,
  filterIndicatorRows,
  formatBundleJson,
  formatIndicatorsCsv,
  groupImportConflicts,
  importPreviewSummary,
  uniqueStixTypes,
} from "./stixState";

vi.mock("../../api/client", () => ({
  triggerBlobDownload: vi.fn(),
}));

const rows: StixIndicatorRow[] = [
  {
    stix_id: "domain-name--1",
    stix_type: "domain-name",
    name: "evil.example",
    value: "evil.example",
    marking: "tlp:amber",
    entity_id: "ent-1",
    provenance: "COL",
  },
  {
    stix_id: "ipv4-addr--1",
    stix_type: "ipv4-addr",
    name: "198.51.100.7",
    value: "198.51.100.7",
    marking: "tlp:green",
    provenance: "EXT",
  },
];

function previewFixture(
  overrides: Partial<StixImportPreviewReport> = {},
): StixImportPreviewReport {
  return {
    zero_writeback: true,
    provenance: "external",
    never_auto_merge: true,
    source_label: "fixture",
    candidates: [
      {
        kind: "domain",
        value: "fresh.example",
        marking: "tlp:green",
        provenance: "EXT",
        status: "new",
        potential_duplicate: false,
      },
      {
        kind: "domain",
        value: "northbridge.example",
        marking: "tlp:green",
        provenance: "EXT",
        status: "existing",
        potential_duplicate: true,
        existing_id: "ent-dup",
        existing_ref: "E-1",
      },
    ],
    relationships: [
      {
        from_kind: "domain",
        from_value: "fresh.example",
        relation: "resolves_to",
        to_kind: "ip",
        to_value: "198.51.100.44",
        marking: "tlp:green",
        already_present: false,
      },
    ],
    potential_duplicates: [
      {
        kind: "domain",
        value: "northbridge.example",
        marking: "tlp:green",
        provenance: "EXT",
        status: "existing",
        potential_duplicate: true,
        existing_id: "ent-dup",
        existing_ref: "E-1",
      },
    ],
    skipped: [
      {
        stix_type: "campaign",
        stix_id: "campaign--1",
        reason: "unsupported STIX object type campaign",
      },
    ],
    skipped_warnings: [],
    schema_warnings: [],
    row_errors: [],
    ...overrides,
  };
}

describe("stixState", () => {
  it("creates export-first studio state from the case marking", () => {
    const state = createInitialStixState("tlp:amber");
    expect(state.tab).toBe("export");
    expect(state.maxMarking).toBe("tlp:amber");
    expect(state.importPayload).toContain('"spec_version": "2.1"');
  });

  it("filters indicators by type, TLP, and free text", () => {
    expect(filterIndicatorRows(rows, "", "domain-name", "all")).toHaveLength(1);
    expect(filterIndicatorRows(rows, "", "all", "tlp:green")).toHaveLength(1);
    expect(filterIndicatorRows(rows, "198.51", "all", "all")[0]?.stix_type).toBe(
      "ipv4-addr",
    );
    expect(uniqueStixTypes(rows)).toEqual(["domain-name", "ipv4-addr"]);
  });

  it("formats bundle JSON and RFC 4180 indicator CSV", () => {
    expect(formatBundleJson({ type: "bundle" })).toContain('"type": "bundle"');
    expect(escapeCsvField('say "hi"')).toBe('"say ""hi"""');
    const csv = formatIndicatorsCsv(rows);
    expect(csv.startsWith("stix_id,stix_type,name")).toBe(true);
    expect(csv).toContain("evil.example");
    expect(csv.endsWith("\r\n")).toBe(true);
  });

  it("pre-checks JSON syntax without accepting arrays", () => {
    expect(checkJsonSyntax("{").ok).toBe(false);
    expect(checkJsonSyntax("[]").ok).toBe(false);
    expect(checkJsonSyntax('{"type":"bundle"}').ok).toBe(true);
  });

  it("summarizes import preview conflicts and gates commit", () => {
    const preview = previewFixture();
    expect(importPreviewSummary(preview)).toEqual({
      candidates: 2,
      newEntities: 1,
      duplicates: 1,
      relationships: 1,
      skipped: 1,
    });
    const grouped = groupImportConflicts(preview);
    expect(grouped.duplicates).toHaveLength(1);
    expect(grouped.fresh).toHaveLength(1);
    expect(canCommitStixPreview(preview)).toBe(true);
    expect(canCommitStixPreview(previewFixture({ zero_writeback: false }))).toBe(
      false,
    );
    expect(
      canCommitStixPreview(
        previewFixture({
          candidates: preview.candidates.filter((item) => item.status !== "new"),
          relationships: [],
        }),
      ),
    ).toBe(false);
  });

  it("accepts local json files and downloads bundle plus csv", () => {
    expect(acceptStixFileName("feed.json")).toBe(true);
    expect(acceptStixFileName("feed.csv")).toBe(false);
    downloadStixBundle({ type: "bundle" }, "case-1");
    downloadIndicatorsCsv(rows, "case-1");
    expect(triggerBlobDownload).toHaveBeenCalledTimes(2);
  });
});
