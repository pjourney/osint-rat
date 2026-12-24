import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import { triggerBlobDownload } from "../../api/client";
import type {
  CustodyAuditReportView,
  ReleaseExportView,
  ReleasePreviewView,
  SignatureVerifyView,
} from "../../api/types";
import { CustodyReleasePanel } from "./CustodyReleasePanel";

vi.mock("../../api/client", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../../api/client")>();
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

function auditFixture(): CustodyAuditReportView {
  return {
    investigation_id: "case-1",
    valid: true,
    entry_count: 1,
    genesis_hash: "GENESIS",
    head_hash: "headhash",
    entries: [
      {
        sequence_index: 0,
        seq: 1,
        id: "a1",
        action: "ingest_commit",
        actor: "analyst",
        timestamp: "2024-01-01T00:00:00Z",
        summary: "imported rows",
        prev_hash: "GENESIS",
        entry_hash: "abc",
      },
    ],
    truncated: false,
  };
}

function previewFixture(): ReleasePreviewView {
  return {
    investigation_id: "case-1",
    ceiling: "tlp:clear",
    case_marking: "tlp:clear",
    format: "json",
    case_exceeds_ceiling: false,
    kept: {
      entities: 2,
      relationships: 1,
      evidence: 0,
      findings: 0,
      property_assertions: 0,
      audit_entries: 1,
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
}

function exportFixture(): ReleaseExportView {
  return {
    investigation_id: "case-1",
    ceiling: "tlp:clear",
    format: "json",
    filename: "release.json",
    content_type: "application/json",
    payload_sha256: "deadbeef",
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
    kept: previewFixture().kept,
    redacted: previewFixture().redacted,
    audit_entry_id: "audit-1",
  };
}

function createClient(): ApiClient {
  return {
    getCustodyAudit: vi.fn(async () => auditFixture()),
    previewCustodyRelease: vi.fn(async () => previewFixture()),
    exportCustodyRelease: vi.fn(async () => exportFixture()),
    verifyCustodySignature: vi.fn(
      async (): Promise<SignatureVerifyView> => ({
        valid: true,
        key_fingerprint: "fp",
        public_key: "pub",
        payload_sha256: "sha",
        reason: null,
      }),
    ),
  } as unknown as ApiClient;
}

describe("CustodyReleasePanel", () => {
  it("loads audit chain, previews redaction, and exports bundle", async () => {
    const user = userEvent.setup();
    const client = createClient();
    render(<CustodyReleasePanel client={client} caseId="case-1" caseMarking="tlp:green" />);

    await waitFor(() =>
      expect(screen.getByTestId("custody-chain-status")).toHaveAttribute(
        "data-status",
        "VERIFIED",
      ),
    );
    expect(screen.getByTestId("custody-audit-row-1")).toBeInTheDocument();
    expect(client.getCustodyAudit).toHaveBeenCalled();

    await user.type(screen.getByTestId("custody-audit-filter"), "ingest");
    expect(screen.getByTestId("custody-audit-row-1")).toBeInTheDocument();

    await user.click(screen.getByTestId("custody-preview-btn"));
    await waitFor(() => expect(screen.getByTestId("custody-preview")).toBeInTheDocument());
    expect(screen.getByTestId("custody-kept-counts")).toBeInTheDocument();

    await user.type(screen.getByTestId("custody-reason"), "partner disclosure");
    await user.click(screen.getByTestId("custody-export-btn"));
    await waitFor(() =>
      expect(screen.getByTestId("custody-export-manifest")).toBeInTheDocument(),
    );
    expect(client.exportCustodyRelease).toHaveBeenCalled();
    expect(triggerBlobDownload).toHaveBeenCalled();
  });

  it("verifies pasted attestation with public key only", async () => {
    const user = userEvent.setup();
    const client = createClient();
    render(<CustodyReleasePanel client={client} caseId="case-1" />);
    await waitFor(() => expect(screen.getByTestId("custody-release-panel")).toBeInTheDocument());

    fireEvent.change(screen.getByTestId("custody-verify-payload"), {
      target: {
        value: JSON.stringify({ algorithm: "Ed25519", signature: "abc" }),
      },
    });
    fireEvent.change(screen.getByTestId("custody-verify-public-key"), {
      target: { value: "PUBLICKEY" },
    });
    await user.click(screen.getByTestId("custody-verify-btn"));

    await waitFor(() =>
      expect(screen.getByTestId("custody-verify-status")).toHaveAttribute(
        "data-status",
        "VERIFIED",
      ),
    );
    expect(client.verifyCustodySignature).toHaveBeenCalledWith(
      expect.objectContaining({ public_key: "PUBLICKEY" }),
    );
  });
});