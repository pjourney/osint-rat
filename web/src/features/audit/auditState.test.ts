import { describe, expect, it } from "vitest";
import type { AuditStudioView } from "../../api/types";
import {
  auditExportFilename,
  createInitialAuditStudioState,
  formatAuditCertificateJson,
  formatAuditLedgerCsv,
  formatAuditMarkdownReport,
  maxBucketCount,
  patchAuditStudioState,
  selectedAuditEvent,
  shortHash,
  sortedCountEntries,
  toRfc3339End,
  toRfc3339Start,
} from "./auditState";

function fixture(overrides: Partial<AuditStudioView> = {}): AuditStudioView {
  return {
    investigation_id: "case-1",
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
    marking_ceiling: "tlp:green",
    chain_verification: {
      verified: true,
      total_events: 2,
      verified_events: 2,
      genesis_hash: "GENESIS",
      tip_hash: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
    },
    summary: {
      filtered_count: 2,
      unique_actors: 2,
      event_kind_counts: { export: 1, entity_created: 1 },
      actor_counts: { bob: 1, alice: 1 },
      sensitive_event_count: 1,
      activity_buckets: [
        { date: "2023-11-14", count: 1 },
        { date: "2023-11-15", count: 1 },
      ],
    },
    events: [
      {
        seq: 2,
        timestamp: "2023-11-15T00:00:00Z",
        event_kind: "export",
        actor: "bob",
        reason: "analyst export",
        target_id: null,
        prev_hash: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        event_hash: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
        chain_ok: true,
        redacted_target: false,
        summary: "Exported investigation",
        details: { reason: "analyst export" },
      },
      {
        seq: 1,
        timestamp: "2023-11-14T00:00:00Z",
        event_kind: "entity_created",
        actor: "alice",
        reason: "",
        target_id: "[REDACTED]",
        prev_hash: "GENESIS",
        event_hash: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        chain_ok: true,
        redacted_target: true,
        summary: "created entity [REDACTED]",
        details: { value: "[REDACTED]" },
      },
    ],
    available_kinds: ["entity_created", "export"],
    available_actors: ["alice", "bob"],
    ...overrides,
  };
}

describe("audit studio state helpers", () => {
  it("creates and patches filter state", () => {
    const initial = createInitialAuditStudioState();
    expect(initial.eventKind).toBe("all");
    const next = patchAuditStudioState(initial, { query: "export", selectedSeq: 2 });
    expect(next.query).toBe("export");
    expect(next.selectedSeq).toBe(2);
    expect(initial.query).toBe("");
  });

  it("normalizes date filters to RFC3339 bounds", () => {
    expect(toRfc3339Start("2023-11-14")).toBe("2023-11-14T00:00:00Z");
    expect(toRfc3339End("2023-11-15")).toBe("2023-11-15T23:59:59Z");
    expect(toRfc3339Start("")).toBeUndefined();
  });

  it("selects the requested ledger row and falls back to newest", () => {
    const view = fixture();
    expect(selectedAuditEvent(view, 1)?.seq).toBe(1);
    expect(selectedAuditEvent(view, 99)?.seq).toBe(2);
    expect(selectedAuditEvent(null, 1)).toBeNull();
  });

  it("builds deterministic telemetry helpers and exports from the redacted payload", () => {
    const view = fixture();
    expect(maxBucketCount(view)).toBe(1);
    expect(sortedCountEntries(view.summary.actor_counts).map((row) => row.key)).toEqual([
      "alice",
      "bob",
    ]);
    expect(shortHash("GENESIS")).toBe("GENESIS");
    const certificate = formatAuditCertificateJson(view);
    expect(certificate).toContain("os-int-audit-verification-certificate");
    expect(certificate).not.toContain("secret-red.example");
    const csv = formatAuditLedgerCsv(view);
    expect(csv).toContain("seq,timestamp,event_kind");
    expect(csv).toContain("[REDACTED]");
    const markdown = formatAuditMarkdownReport(view);
    expect(markdown).toContain("CHAIN VERIFIED · SHA-256");
    expect(markdown).toContain("created entity [REDACTED]");
    expect(auditExportFilename("case-1", "certificate")).toBe(
      "os-int-audit-certificate-case-1.json",
    );
  });

  it("reports a broken chain in the markdown forensic report", () => {
    const view = fixture({
      chain_verification: {
        verified: false,
        total_events: 2,
        verified_events: 1,
        genesis_hash: "GENESIS",
        tip_hash: "aaaa",
        first_broken_seq: 2,
        failure_reason: "hash mismatch",
      },
    });
    const markdown = formatAuditMarkdownReport(view);
    expect(markdown).toContain("CHAIN BREAK DETECTED");
    expect(markdown).toContain("First broken sequence: 2");
  });
});
