import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { AuditVerifyReport, ExportDownload, RedactionManifest } from "../../api/types";
import { ReleaseTab } from "./ReleaseTab";

const verify: AuditVerifyReport = {
  investigation_id: "c1",
  name: "Example Corp",
  valid: true,
  entry_count: 4,
  head_hash: "abcdef0123456789deadbeef",
  first_broken_index: null,
  error: null,
};

const redaction: RedactionManifest = {
  max_marking: "tlp:green",
  redacted_at: "2024-01-01T00:00:00Z",
  total_redacted: 3,
  counts: {
    entities: 1,
    relationships: 1,
    sources: 1,
    snapshots: 0,
    findings: 0,
    notes: 0,
    events: 0,
    property_assertions: 0,
    resolution_rejections: 0,
    audit_entries: 0,
  },
};

function createClient(overrides: Partial<ApiClient> = {}): ApiClient {
  const download: ExportDownload = {
    blob: new Blob(["{}"], { type: "application/json" }),
    filename: "c1-archive.json",
    contentType: "application/json",
    redaction,
  };
  return {
    verifyAudit: vi.fn(async () => verify),
    exportInvestigation: vi.fn(async () => download),
    downloadReport: vi.fn(async () => ({
      blob: new Blob(["# report"], { type: "text/markdown" }),
      filename: "c1-report.md",
      contentType: "text/markdown",
      redaction: null,
    })),
    ...overrides,
  } as unknown as ApiClient;
}

describe("ReleaseTab", () => {
  it("shows audit chain verification and downloads exports", async () => {
    const user = userEvent.setup();
    const createObjectURL = vi.fn(() => "blob:mock");
    const revokeObjectURL = vi.fn();
    Object.defineProperty(URL, "createObjectURL", {
      writable: true,
      value: createObjectURL,
    });
    Object.defineProperty(URL, "revokeObjectURL", {
      writable: true,
      value: revokeObjectURL,
    });
    const click = vi
      .spyOn(HTMLAnchorElement.prototype, "click")
      .mockImplementation(() => undefined);

    const client = createClient();
    render(
      <ReleaseTab
        client={client}
        caseId="c1"
        caseName="Example Corp"
        caseMarking="tlp:green"
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId("audit-chain-status")).toHaveAttribute(
        "data-status",
        "VERIFIED",
      );
    });
    expect(screen.getByTestId("audit-entry-count")).toHaveTextContent("4");
    expect(screen.getByTestId("audit-head-hash")).toHaveTextContent("abcdef012345");
    expect(screen.getByTestId("custody-note")).toHaveTextContent("Ed25519");

    await user.selectOptions(screen.getByTestId("export-format"), "stix");
    await user.click(screen.getByTestId("export-download"));
    await waitFor(() => {
      expect(client.exportInvestigation).toHaveBeenCalledWith("c1", {
        format: "stix",
        maxMarking: "tlp:green",
      });
    });
    expect(createObjectURL).toHaveBeenCalled();
    expect(click).toHaveBeenCalled();
    await waitFor(() => {
      expect(screen.getByTestId("redaction-manifest")).toBeInTheDocument();
      expect(screen.getByTestId("redaction-total")).toHaveTextContent("total 3");
    });

    await user.click(screen.getByTestId("export-report"));
    await waitFor(() => {
      expect(client.downloadReport).toHaveBeenCalledWith("c1", {
        maxMarking: "tlp:green",
      });
    });

    click.mockRestore();
  });

  it("surfaces TAMPERED when the chain is invalid", async () => {
    const client = createClient({
      verifyAudit: vi.fn(async () => ({
        ...verify,
        valid: false,
        first_broken_index: 2,
        error: "hash mismatch",
      })),
    });
    render(<ReleaseTab client={client} caseId="c1" />);
    await waitFor(() => {
      expect(screen.getByTestId("audit-chain-status")).toHaveAttribute(
        "data-status",
        "TAMPERED",
      );
    });
  });
});
