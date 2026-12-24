import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import { GovernanceStudio } from "./GovernanceStudio";

function createClient(): ApiClient {
  return {
    listWatches: vi.fn(async () => ({ watches: [] })),
    listAlerts: vi.fn(async () => ({ alerts: [] })),
    listResolutionSuggestions: vi.fn(async () => ({ suggestions: [] })),
    listMerges: vi.fn(async () => ({ merges: [] })),
    listEntities: vi.fn(async () => ({ entities: [] })),
    getSchema: vi.fn(async () => ({
      schema: { mode: "advisory", object_types: [], link_types: [] },
      configured: false,
      updated_at: null,
    })),
    getSchemaConformance: vi.fn(async () => ({
      total_checked: 0,
      compliant_count: 0,
      violation_count: 0,
      conformance_pct: 100,
      by_kind: {},
      violations: [],
    })),
    saveSchema: vi.fn(),
    deleteSchema: vi.fn(async () => ({ cleared: false })),
    validateSchema: vi.fn(async () => {
      throw new Error("no schema");
    }),
    verifyAudit: vi.fn(async () => ({
      investigation_id: "c1",
      name: "Case",
      valid: true,
      entry_count: 0,
      head_hash: null,
      first_broken_index: null,
      error: null,
    })),
    exportInvestigation: vi.fn(),
    downloadReport: vi.fn(),
  } as unknown as ApiClient;
}

describe("GovernanceStudio", () => {
  it("switches between live governance tabs with no placeholders", async () => {
    const user = userEvent.setup();
    render(
      <GovernanceStudio
        client={createClient()}
        caseId="c1"
        caseName="Case"
        onSelectEntity={vi.fn()}
      />,
    );

    expect(screen.getByTestId("governance-studio")).toBeInTheDocument();
    await waitFor(() => expect(screen.getByTestId("watchlists-tab")).toBeInTheDocument());

    await user.click(screen.getByTestId("governance-tab-resolution"));
    await waitFor(() => expect(screen.getByTestId("resolution-tab")).toBeInTheDocument());

    await user.click(screen.getByTestId("governance-tab-merges"));
    await waitFor(() => expect(screen.getByTestId("merge-ledger-studio")).toBeInTheDocument());

    await user.click(screen.getByTestId("governance-tab-schema"));
    await waitFor(() => expect(screen.getByTestId("schema-studio")).toBeInTheDocument());

    await user.click(screen.getByTestId("governance-tab-ingest"));
    await waitFor(() => expect(screen.getByTestId("ingest-studio")).toBeInTheDocument());

    await user.click(screen.getByTestId("governance-tab-release"));
    await waitFor(() => expect(screen.getByTestId("release-tab")).toBeInTheDocument());

    expect(screen.queryByTestId("placeholder-view")).not.toBeInTheDocument();
  });
});
