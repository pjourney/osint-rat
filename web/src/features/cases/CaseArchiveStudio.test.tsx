import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type {
  ArchiveExportPreview,
  ArchiveImportCommitReport,
  ArchiveImportPreview,
  CaseStudioView,
  InvestigationSummary,
} from "../../api/types";
import { CaseArchiveStudio } from "./CaseArchiveStudio";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>(
    "../../api/client",
  );
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

const CASE_ID = "01234567-89ab-4cde-8000-000000000001";

function casesFixture(): InvestigationSummary[] {
  return [
    {
      investigation: {
        id: CASE_ID,
        name: "Gotham Showcase",
        description: "fixture",
        tags: [],
        marking: "tlp:amber",
        created_at: "2026-01-01T00:00:00Z",
        updated_at: "2026-01-02T00:00:00Z",
      },
      page_count: 1,
      source_count: 2,
      finding_count: 1,
      entity_count: 3,
    },
  ];
}

function studioFixture(): CaseStudioView {
  return {
    ceiling: "tlp:amber",
    doctor: {
      schema_version: 17,
      archive_format_version: 5,
      total_investigations: 1,
      fts5_available: true,
      fts5_index_health: "ok",
      search_index_rows: 12,
      all_chains_valid: true,
      chains: [
        {
          investigation_id: CASE_ID,
          name: "Gotham Showcase",
          status: "valid",
          entry_count: 4,
        },
      ],
      safety: {
        passive_only: true,
        offline_local_first: true,
        no_silent_ai_writeback: true,
        never_auto_merge: true,
      },
    },
    kpis: {
      total_cases: 1,
      total_entities: 3,
      pending_ai_reviews: 1,
      valid_audit_chains: 1,
      tampered_audit_chains: 0,
      empty_audit_chains: 0,
    },
    cases: [
      {
        investigation_id: CASE_ID,
        name: "Gotham Showcase",
        description: "fixture",
        marking: "tlp:amber",
        created_at: "2026-01-01T00:00:00Z",
        updated_at: "2026-01-02T00:00:00Z",
        entity_count: 3,
        relationship_count: 2,
        observation_count: 2,
        assertion_count: 1,
        finding_count: 1,
        pending_ai_proposal_count: 1,
        active_watch_alert_count: 0,
        merge_ledger_count: 0,
        audit_chain_status: "valid",
      },
    ],
    excluded_case_count: 0,
  };
}

function exportFixture(): ArchiveExportPreview {
  return {
    zero_writeback: true,
    format_version: 5,
    tlp_compliant: true,
    max_marking: "tlp:clear",
    included: {
      entities: 2,
      relationships: 1,
      observations: 1,
      assertions: 1,
      findings: 1,
    },
    redacted: {
      entities: 1,
      relationships: 1,
      observations: 1,
      assertions: 0,
      findings: 0,
    },
    provenance: {
      collected: 2,
      external: 1,
      analyst: 1,
      analytical: 0,
      agent: 1,
    },
    provenance_badges: { COL: 2, EXT: 1, ANL: 1, AI: 1 },
    payload_sha256: "a".repeat(64),
    byte_size: 128,
    archive_json: "{\"format_version\":5}",
  };
}

function importFixture(): ArchiveImportPreview {
  return {
    zero_writeback: true,
    never_overwrites_existing: true,
    source_format_version: 5,
    proposed_name: "Imported Case",
    source_investigation_id: CASE_ID,
    remaps_ids: true,
    counts: {
      entities: 3,
      relationships: 2,
      observations: 2,
      assertions: 1,
      findings: 1,
    },
    provenance: {
      collected: 2,
      external: 1,
      analyst: 0,
      analytical: 0,
      agent: 1,
    },
    provenance_badges: { COL: 2, EXT: 1, ANL: 0, AI: 1 },
    tlp_distribution: { "tlp:amber": 2 },
    payload_sha256: "b".repeat(64),
    byte_size: 64,
  };
}

function commitFixture(): ArchiveImportCommitReport {
  return {
    investigation_id: "01234567-89ab-4cde-8000-000000000099",
    name: "Imported Case",
    imported: importFixture().counts,
    provenance: importFixture().provenance,
    payload_sha256: "b".repeat(64),
    remapped_ids: true,
    never_overwrites_existing: true,
    audit_entry_id: "audit-1",
    audit_hash: "c".repeat(64),
  };
}

describe("CaseArchiveStudio", () => {
  it("renders portfolio diagnostics and activates a case", async () => {
    const user = userEvent.setup();
    const onActivateCase = vi.fn();
    const client = {
      caseStudio: vi.fn(async () => studioFixture()),
      createInvestigation: vi.fn(),
      previewArchiveExport: vi.fn(),
      previewArchiveImport: vi.fn(),
      commitArchiveImport: vi.fn(),
    } as unknown as ApiClient;

    render(
      <CaseArchiveStudio
        client={client}
        cases={casesFixture()}
        activeCaseId={CASE_ID}
        caseMarking="tlp:amber"
        onActivateCase={onActivateCase}
        onCasesChanged={() => undefined}
      />,
    );

    expect(screen.getByTestId("case-archive-studio")).toBeInTheDocument();
    await waitFor(() => {
      expect(screen.getByTestId("cases-kpi-strip")).toHaveTextContent("Cases");
    });
    expect(screen.getByTestId("cases-doctor")).toHaveTextContent("FTS5 ok");
    expect(screen.getByTestId("cases-table")).toHaveTextContent("Gotham Showcase");
    await user.click(screen.getByTestId(`cases-activate-${CASE_ID}`));
    expect(onActivateCase).toHaveBeenCalledWith(CASE_ID);
  });

  it("previews a TLP-redacted Format 5 export and dry-runs import", async () => {
    const user = userEvent.setup();
    const client = {
      caseStudio: vi.fn(async () => studioFixture()),
      createInvestigation: vi.fn(),
      previewArchiveExport: vi.fn(async () => exportFixture()),
      previewArchiveImport: vi.fn(async () => importFixture()),
      commitArchiveImport: vi.fn(async () => commitFixture()),
    } as unknown as ApiClient;

    render(
      <CaseArchiveStudio
        client={client}
        cases={casesFixture()}
        activeCaseId={CASE_ID}
        caseMarking="tlp:amber"
        onActivateCase={() => undefined}
        onCasesChanged={() => undefined}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId("cases-table")).toBeInTheDocument();
    });
    await user.click(screen.getByTestId("cases-tab-export"));
    await user.click(screen.getByTestId("cases-preview-export"));
    await waitFor(() => {
      expect(screen.getByTestId("cases-export-preview")).toBeInTheDocument();
    });
    expect(screen.getByTestId("cases-export-digest")).toHaveTextContent("zero_writeback=true");
    expect(screen.getByTestId("cases-download-archive")).not.toBeDisabled();

    await user.click(screen.getByTestId("cases-tab-import"));
    expect(screen.getByTestId("cases-commit-import")).toBeDisabled();
    await user.click(screen.getByTestId("cases-import-payload"));
    await user.paste("{\"format_version\":5}");
    await user.click(screen.getByTestId("cases-dry-run"));
    await waitFor(() => {
      expect(screen.getByTestId("cases-import-preview")).toBeInTheDocument();
    });
    expect(screen.getByTestId("cases-zero-writeback")).toHaveTextContent(
      "zero_writeback=true",
    );
    expect(screen.getByTestId("cases-commit-import")).not.toBeDisabled();
    await user.click(screen.getByTestId("cases-commit-import"));
    await waitFor(() => {
      expect(screen.getByTestId("cases-commit-summary")).toHaveTextContent("Imported Case");
    });
  });
});
