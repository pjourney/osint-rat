import { describe, expect, it } from "vitest";
import type { IngestPreviewReport } from "../../api/types";
import {
  acceptLocalFileName,
  buildIngestRequest,
  canCommitPreview,
  createInitialIngestState,
  previewSummary,
  samplePayload,
} from "./ingestState";

describe("ingestState", () => {
  it("loads distinct local samples per format", () => {
    expect(samplePayload("csv")).toContain("kind,value");
    expect(samplePayload("json")).toContain('"entities"');
    expect(samplePayload("stix")).toContain('"type": "bundle"');
  });

  it("builds a typed ingest request from studio state", () => {
    const state = createInitialIngestState();
    state.sourceLabel = "  feed-a  ";
    state.provenance = "analyst";
    state.defaultMarking = "tlp:amber";
    state.format = "json";
    state.payload = samplePayload("json");
    expect(buildIngestRequest(state)).toEqual({
      format: "json",
      payload: samplePayload("json"),
      source_label: "feed-a",
      provenance: "analyst",
      default_marking: "tlp:amber",
    });
  });

  it("blocks commit when row errors exist or nothing is new", () => {
    const empty: IngestPreviewReport = {
      format: "csv",
      source_label: "x",
      provenance: "external",
      new_entities: [],
      existing_entities: [],
      new_relationships: [],
      row_errors: [],
      skipped_warnings: [],
      schema_warnings: [],
    };
    expect(canCommitPreview(null)).toBe(false);
    expect(canCommitPreview(empty)).toBe(false);
    expect(
      canCommitPreview({
        ...empty,
        row_errors: [{ line: 2, message: "bad" }],
        new_entities: [
          {
            kind: "domain",
            value: "a.example",
            marking: "tlp:clear",
            status: "new",
          },
        ],
      }),
    ).toBe(false);
    expect(
      canCommitPreview({
        ...empty,
        new_entities: [
          {
            kind: "domain",
            value: "a.example",
            marking: "tlp:clear",
            status: "new",
          },
        ],
      }),
    ).toBe(true);
  });

  it("summarizes preview KPIs", () => {
    const summary = previewSummary({
      format: "json",
      source_label: "x",
      provenance: "external",
      new_entities: [
        {
          kind: "domain",
          value: "a.example",
          marking: "tlp:clear",
          status: "new",
        },
      ],
      existing_entities: [
        {
          kind: "ip",
          value: "1.2.3.4",
          marking: "tlp:clear",
          status: "existing",
        },
      ],
      new_relationships: [
        {
          from_kind: "domain",
          from_value: "a.example",
          relation: "resolves_to",
          to_kind: "ip",
          to_value: "1.2.3.4",
          marking: "tlp:clear",
          already_present: false,
        },
        {
          from_kind: "domain",
          from_value: "a.example",
          relation: "alias_of",
          to_kind: "domain",
          to_value: "b.example",
          marking: "tlp:clear",
          already_present: true,
        },
      ],
      row_errors: [{ message: "x" }],
      skipped_warnings: [],
      schema_warnings: ["warn"],
    });
    expect(summary).toEqual({
      newEntities: 1,
      matchedExisting: 1,
      newLinks: 1,
      rowErrors: 1,
      schemaWarnings: 1,
    });
  });

  it("accepts only local csv/json filenames", () => {
    expect(acceptLocalFileName("feed.csv")).toBe(true);
    expect(acceptLocalFileName("bundle.JSON")).toBe(true);
    expect(acceptLocalFileName("notes.txt")).toBe(false);
  });
});
