import { describe, expect, it } from "vitest";
import type { ArchiveImportPreview, CasePortfolioRow } from "../../api/types";
import {
  acceptArchiveFileName,
  auditChainLabel,
  canCommitArchiveImport,
  checkArchiveJsonSyntax,
  createInitialCaseArchiveState,
  filterPortfolioRows,
  formatCountPair,
  provenanceBadgeEntries,
} from "./caseArchiveState";

function row(partial: Partial<CasePortfolioRow> & Pick<CasePortfolioRow, "investigation_id" | "name">): CasePortfolioRow {
  return {
    description: "",
    marking: "tlp:green",
    created_at: "2026-01-01T00:00:00Z",
    updated_at: "2026-01-02T00:00:00Z",
    entity_count: 1,
    relationship_count: 0,
    observation_count: 0,
    assertion_count: 0,
    finding_count: 0,
    pending_ai_proposal_count: 0,
    active_watch_alert_count: 0,
    merge_ledger_count: 0,
    audit_chain_status: "valid",
    ...partial,
  };
}

describe("caseArchiveState", () => {
  it("creates a deterministic initial state", () => {
    const state = createInitialCaseArchiveState("case-1", "tlp:amber");
    expect(state.tab).toBe("portfolio");
    expect(state.exportCaseId).toBe("case-1");
    expect(state.maxMarking).toBe("tlp:amber");
  });

  it("filters and sorts portfolio rows by name then id", () => {
    const rows = [
      row({ investigation_id: "b", name: "Zulu" }),
      row({ investigation_id: "a", name: "Alpha", description: "showcase" }),
    ];
    expect(filterPortfolioRows(rows, "").map((item) => item.name)).toEqual(["Alpha", "Zulu"]);
    expect(filterPortfolioRows(rows, "show").map((item) => item.investigation_id)).toEqual(["a"]);
  });

  it("accepts json and osint archive filenames", () => {
    expect(acceptArchiveFileName("case.osint.json")).toBe(true);
    expect(acceptArchiveFileName("bundle.json")).toBe(true);
    expect(acceptArchiveFileName("notes.txt")).toBe(false);
  });

  it("validates archive JSON syntax", () => {
    expect(checkArchiveJsonSyntax("").ok).toBe(false);
    expect(checkArchiveJsonSyntax("{").ok).toBe(false);
    expect(checkArchiveJsonSyntax("[]").ok).toBe(false);
    expect(checkArchiveJsonSyntax("{\"format_version\":5}").ok).toBe(true);
  });

  it("gates commit on a clean dry-run", () => {
    const preview: ArchiveImportPreview = {
      zero_writeback: true,
      never_overwrites_existing: true,
      source_format_version: 5,
      proposed_name: "Imported",
      source_investigation_id: "id",
      remaps_ids: true,
      counts: {
        entities: 1,
        relationships: 0,
        observations: 0,
        assertions: 0,
        findings: 0,
      },
      provenance: {
        collected: 1,
        external: 0,
        analyst: 0,
        analytical: 0,
        agent: 0,
      },
      provenance_badges: { COL: 1, EXT: 0, ANL: 0, AI: 0 },
      tlp_distribution: { "tlp:green": 1 },
      payload_sha256: "abc",
      byte_size: 12,
    };
    expect(canCommitArchiveImport(null, "{\"format_version\":5}")).toBe(false);
    expect(canCommitArchiveImport(preview, "{\"format_version\":5}")).toBe(true);
    expect(canCommitArchiveImport({ ...preview, zero_writeback: false }, "{\"format_version\":5}")).toBe(
      false,
    );
  });

  it("labels audit chains and provenance badges deterministically", () => {
    expect(auditChainLabel("valid")).toBe("valid");
    expect(auditChainLabel("tampered")).toBe("tampered");
    expect(auditChainLabel("empty")).toBe("empty");
    expect(provenanceBadgeEntries({ COL: 2, AI: 1 })).toEqual([
      ["COL", 2],
      ["EXT", 0],
      ["ANL", 0],
      ["AI", 1],
    ]);
    expect(formatCountPair(4, 1)).toBe("4 included · 1 redacted");
  });
});
