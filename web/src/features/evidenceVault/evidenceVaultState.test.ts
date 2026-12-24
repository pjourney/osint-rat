import { describe, expect, it } from "vitest";
import type { EvidenceVaultView } from "../../api/types";
import {
  clampLimit,
  clampSearch,
  clampStaleDays,
  createInitialEvidenceVaultState,
  evidenceVaultExportFilename,
  formatEvidenceVaultCsv,
  formatEvidenceVaultJson,
  formatEvidenceVaultMarkdown,
  formatPercent,
  hashedPercent,
  natoGradedPercent,
  shortDigest,
  toEvidenceVaultQuery,
  toggleNatoReliability,
  toggleSourceFilter,
} from "./evidenceVaultState";

function viewFixture(): EvidenceVaultView {
  return {
    investigation_id: "case-1",
    marking_ceiling: "tlp:green",
    stale_days: 90,
    total_visible_evidence: 2,
    filtered_count: 2,
    truncated: false,
    summary: {
      total_evidence: 2,
      hashed_count: 1,
      duplicate_hash_group_count: 0,
      unlinked_count: 1,
      nato_graded_count: 1,
      weak_nato_count: 0,
      stale_count: 0,
      by_source: [{ source: "dns", count: 2 }],
      by_provenance: [{ provenance: "collected", badge: "COL", count: 2 }],
      nato_matrix: [{ reliability: "B", credibility: "2", code: "B2", count: 1 }],
    },
    duplicate_groups: [],
    items: [
      {
        id: "src-1",
        source: "dns",
        title: "DNS lookup",
        provenance: "collected",
        provenance_badge: "COL",
        marking: "tlp:green",
        collected_at: "2024-01-10T00:00:00Z",
        created_at: "2024-01-10T00:00:00Z",
        content_hash: "aaa111bbb222ccc333",
        content_bytes: 12,
        locator: "dns://hub.example",
        nato_reliability: "B",
        nato_credibility: "2",
        nato_code: "B2",
        linked_entities: [{ id: "e1", label: "hub.example", kind: "domain" }],
        linked_relationship_count: 1,
        linked_hypothesis_count: 0,
        flags: [],
        excerpt: "A 192.0.2.10",
      },
    ],
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

describe("evidenceVaultState", () => {
  it("builds a TLP-aware query and toggles NATO / source filters", () => {
    const initial = createInitialEvidenceVaultState("2024-01-01T00:00:00Z", "");
    const withNato = toggleNatoReliability(initial, "B");
    const withSource = toggleSourceFilter(withNato, "dns");
    const query = toEvidenceVaultQuery(
      { ...withSource, search: "hub", provenance: "COL", flag: "duplicate_hash" },
      { markingCeiling: "tlp:green" },
    );
    expect(query.marking_ceiling).toBe("tlp:green");
    expect(query.nato_reliability).toBe("B");
    expect(query.source).toBe("dns");
    expect(query.provenance).toBe("collected");
    expect(query.flag).toBe("duplicate_hash");
    expect(toggleNatoReliability(withNato, "B").natoReliability).toBe("");
  });

  it("formats deterministic custody manifests and clamps inputs", () => {
    const view = viewFixture();
    expect(hashedPercent(view)).toBe(0.5);
    expect(natoGradedPercent(view)).toBe(0.5);
    expect(formatPercent(0.5)).toBe("50%");
    expect(shortDigest("aaa111bbb222ccc333")).toBe("aaa111bb…c333");
    expect(formatEvidenceVaultJson(view)).toContain("DNS lookup");
    expect(formatEvidenceVaultCsv(view)).toContain("aaa111bbb222ccc333");
    expect(formatEvidenceVaultMarkdown(view)).toContain("Evidence Custody Manifest");
    expect(evidenceVaultExportFilename("case/1", "md")).toBe("evidence-custody-case_1.md");
    expect(clampLimit(0)).toBe(1);
    expect(clampStaleDays(9999)).toBe(3650);
    expect(clampSearch("x".repeat(250)).length).toBe(200);
  });
});
