import { describe, expect, it, vi } from "vitest";
import { triggerBlobDownload } from "../../api/client";
import type {
  CustodyAuditEntryView,
  CustodyAuditReportView,
  ReleaseExportView,
  ReleasePreviewView,
} from "../../api/types";
import {
  acceptVerifyLocalFileName,
  buildCustodyExportRequest,
  buildCustodyVerifyRequest,
  canExportCustodyRelease,
  chainStatusBadge,
  createInitialCustodyState,
  downloadCustodyReleaseBundle,
  filterAuditEntries,
  releaseCountsTotal,
  signatureVerifyStatus,
} from "./custodyState";

vi.mock("../../api/client", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../../api/client")>();
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

function auditFixture(
  overrides: Partial<CustodyAuditReportView> = {},
): CustodyAuditReportView {
  return {
    investigation_id: "case-1",
    valid: true,
    entry_count: 1,
    genesis_hash: "GENESIS",
    head_hash: "abc",
    entries: [],
    truncated: false,
    ...overrides,
  };
}

function entry(action: string, summary: string): CustodyAuditEntryView {
  return {
    sequence_index: 0,
    seq: 1,
    id: "e1",
    action,
    actor: "analyst",
    timestamp: "2024-01-01T00:00:00Z",
    summary,
    prev_hash: "GENESIS",
    entry_hash: "hash1",
  };
}

describe("custodyState", () => {
  it("maps chain and signature badges", () => {
    expect(chainStatusBadge(null)).toBe("UNKNOWN");
    expect(chainStatusBadge(auditFixture({ valid: true }))).toBe("VERIFIED");
    expect(chainStatusBadge(auditFixture({ valid: false }))).toBe("BROKEN");
    expect(signatureVerifyStatus(null)).toBe("UNKNOWN");
    expect(signatureVerifyStatus({ valid: true } as never)).toBe("VERIFIED");
    expect(signatureVerifyStatus({ valid: false } as never)).toBe("INVALID");
  });

  it("filters audit timeline rows", () => {
    const rows = [
      entry("ingest_commit", "imported feed"),
      entry("custody_release_export", "released bundle"),
    ];
    expect(filterAuditEntries(rows, "")).toHaveLength(2);
    expect(filterAuditEntries(rows, "release")).toHaveLength(1);
    expect(filterAuditEntries(rows, "missing")).toHaveLength(0);
  });

  it("gates export on audit validity, preview, and rationale", () => {
    const preview: ReleasePreviewView = {
      investigation_id: "c",
      ceiling: "tlp:clear",
      case_marking: "tlp:clear",
      format: "json",
      case_exceeds_ceiling: false,
      kept: {
        entities: 1,
        relationships: 0,
        evidence: 0,
        findings: 0,
        property_assertions: 0,
        audit_entries: 0,
      },
      redacted: {
        entities: 0,
        relationships: 0,
        evidence: 0,
        findings: 0,
        property_assertions: 0,
        audit_entries: 0,
      },
    };
    const base = {
      audit: auditFixture(),
      preview,
      reason: "partner share",
      busy: false,
    };
    expect(canExportCustodyRelease(base)).toBe(true);
    expect(canExportCustodyRelease({ ...base, reason: "  " })).toBe(false);
    expect(
      canExportCustodyRelease({
        ...base,
        preview: { ...preview, case_exceeds_ceiling: true },
      }),
    ).toBe(false);
    expect(canExportCustodyRelease({ ...base, audit: auditFixture({ valid: false }) })).toBe(
      false,
    );
  });

  it("builds export and verify requests", () => {
    const state = createInitialCustodyState("tlp:amber");
    state.reason = "  rationale ";
    state.verifyPublicKey = "deadbeef";
    state.verifyPayload = JSON.stringify({ algorithm: "Ed25519", signature: "aa" });
    expect(buildCustodyExportRequest(state).reason).toBe("rationale");
    const verify = buildCustodyVerifyRequest(state);
    expect("error" in verify).toBe(false);
    if (!("error" in verify)) {
      expect(verify.public_key).toBe("deadbeef");
      expect(verify.attestation).toBeTruthy();
    }
    expect(acceptVerifyLocalFileName("attestation.json")).toBe(true);
    expect(acceptVerifyLocalFileName("notes.txt")).toBe(false);
  });

  it("sums release class counts", () => {
    expect(
      releaseCountsTotal({
        entities: 2,
        relationships: 1,
        evidence: 3,
        findings: 0,
        property_assertions: 4,
        audit_entries: 1,
      }),
    ).toBe(11);
  });

  it("downloads via blob helper without retaining object URLs", () => {
    const exportView: ReleaseExportView = {
      investigation_id: "c",
      ceiling: "tlp:clear",
      format: "json",
      filename: "out.json",
      content_type: "application/json",
      payload_sha256: "sha",
      byte_length: 2,
      payload: "{}",
      redaction_summary: {
        max_marking: "tlp:clear",
        redacted_at: "2024-01-01T00:00:00Z",
        total_redacted: 0,
        counts: {
          entities: 0,
          relationships: 0,
          sources: 0,
          snapshots: 0,
          findings: 0,
          notes: 0,
          events: 0,
          property_assertions: 0,
          resolution_rejections: 0,
          audit_entries: 0,
        },
      },
      kept: {
        entities: 0,
        relationships: 0,
        evidence: 0,
        findings: 0,
        property_assertions: 0,
        audit_entries: 0,
      },
      redacted: {
        entities: 0,
        relationships: 0,
        evidence: 0,
        findings: 0,
        property_assertions: 0,
        audit_entries: 0,
      },
      audit_entry_id: "a1",
    };
    downloadCustodyReleaseBundle(exportView);
    expect(triggerBlobDownload).toHaveBeenCalledWith(
      expect.objectContaining({
        filename: "out.json",
        contentType: "application/json",
      }),
    );
  });
});