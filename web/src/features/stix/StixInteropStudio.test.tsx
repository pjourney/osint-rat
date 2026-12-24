import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type {
  StixImportCommitReport,
  StixImportPreviewReport,
  StixPreviewReport,
} from "../../api/types";
import { StixInteropStudio } from "./StixInteropStudio";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>(
    "../../api/client",
  );
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

function exportFixture(): StixPreviewReport {
  return {
    bundle: {
      type: "bundle",
      spec_version: "2.1",
      objects: [{ type: "domain-name", id: "domain-name--1", value: "evil.example" }],
    },
    summary: {
      counts_by_type: { "domain-name": 1, "marking-definition": 1 },
      total_objects: 2,
      redacted_entities_omitted: 1,
      max_marking_applied: "tlp:green",
      tlp_compliant: true,
    },
    indicators: [
      {
        stix_id: "domain-name--1",
        stix_type: "domain-name",
        name: "evil.example",
        value: "evil.example",
        marking: "tlp:green",
        entity_id: "ent-1",
        provenance: "COL",
      },
    ],
  };
}

function importFixture(): StixImportPreviewReport {
  return {
    zero_writeback: true,
    provenance: "external",
    never_auto_merge: true,
    source_label: "stix-interop-studio",
    candidates: [
      {
        kind: "domain",
        value: "fresh-stix.example",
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
        existing_ref: "E-1",
      },
    ],
    relationships: [],
    potential_duplicates: [
      {
        kind: "domain",
        value: "northbridge.example",
        marking: "tlp:green",
        provenance: "EXT",
        status: "existing",
        potential_duplicate: true,
        existing_ref: "E-1",
      },
    ],
    skipped: [
      {
        stix_type: "campaign",
        reason: "unsupported STIX object type campaign",
      },
    ],
    skipped_warnings: [],
    schema_warnings: [],
    row_errors: [],
  };
}

function createClient(): ApiClient {
  return {
    previewStix: vi.fn(async () => exportFixture()),
    previewStixImport: vi.fn(async () => importFixture()),
    commitStixImport: vi.fn(
      async (): Promise<StixImportCommitReport> => ({
        created_entities: 1,
        matched_existing_entities: 1,
        created_relationships: 0,
        skipped_duplicates: 1,
        source_id: "src-1",
        provenance: "external",
        never_auto_merge: true,
        source_label: "stix-interop-studio",
        payload_sha256: "abc",
        audit_entry_id: "audit-1",
        audit_hash: "deadbeefcafebabe",
        entity_refs: [],
      }),
    ),
  } as unknown as ApiClient;
}

describe("StixInteropStudio", () => {
  it("loads the export preview, filters indicators, and deep-links", async () => {
    const user = userEvent.setup();
    const onSelectEntity = vi.fn();
    const onOpenInGraph = vi.fn();
    render(
      <StixInteropStudio
        client={createClient()}
        caseId="case-1"
        caseMarking="tlp:green"
        onSelectEntity={onSelectEntity}
        onOpenInGraph={onOpenInGraph}
      />,
    );

    expect(screen.getByTestId("stix-studio")).toBeInTheDocument();
    await waitFor(() => {
      expect(screen.getByTestId("stix-redaction-banner")).toHaveTextContent(
        "1 entity omitted",
      );
    });
    expect(screen.getByTestId("stix-indicator-table")).toHaveTextContent(
      "evil.example",
    );
    await user.click(screen.getByTestId("stix-inspect-domain-name--1"));
    expect(onSelectEntity).toHaveBeenCalledWith("ent-1");
    await user.click(screen.getByTestId("stix-graph-domain-name--1"));
    expect(onOpenInGraph).toHaveBeenCalledWith("ent-1");
    expect(screen.getByTestId("stix-bundle-json")).toHaveTextContent(
      '"spec_version": "2.1"',
    );
  });

  it("dry-runs an import, shows duplicate warnings, then commits", async () => {
    const user = userEvent.setup();
    const client = createClient();
    render(
      <StixInteropStudio
        client={client}
        caseId="case-1"
        onSelectEntity={vi.fn()}
        onOpenInGraph={vi.fn()}
      />,
    );

    await user.click(screen.getByTestId("stix-tab-import"));
    expect(screen.getByTestId("stix-commit")).toBeDisabled();
    await user.click(screen.getByTestId("stix-dry-run"));
    await waitFor(() => {
      expect(screen.getByTestId("stix-import-preview")).toBeInTheDocument();
    });
    expect(screen.getByTestId("stix-zero-writeback")).toHaveTextContent(
      "zero_writeback: true",
    );
    expect(screen.getByTestId("stix-duplicate-warnings")).toHaveTextContent(
      "never auto-merged",
    );
    expect(screen.getByTestId("stix-skipped-types")).toHaveTextContent("campaign");
    expect(screen.getByTestId("stix-candidate-table")).toHaveTextContent("EXT");
    await user.click(screen.getByTestId("stix-commit"));
    await waitFor(() => {
      expect(screen.getByTestId("stix-commit-summary")).toHaveTextContent(
        "left unmerged",
      );
    });
    expect(client.commitStixImport).toHaveBeenCalled();
  });
});
