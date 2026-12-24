import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { AuditStudioView } from "../../api/types";
import { AuditStudio } from "./AuditStudio";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>("../../api/client");
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

function studioFixture(overrides: Partial<AuditStudioView> = {}): AuditStudioView {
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
      tip_hash: "tiphash",
    },
    summary: {
      filtered_count: 2,
      unique_actors: 2,
      event_kind_counts: { export: 1, entity_created: 1 },
      actor_counts: { alice: 1, bob: 1 },
      sensitive_event_count: 1,
      activity_buckets: [{ date: "2023-11-14", count: 2 }],
    },
    events: [
      {
        seq: 2,
        timestamp: "2023-11-15T00:00:00Z",
        event_kind: "export",
        actor: "bob",
        reason: "analyst export",
        target_id: null,
        prev_hash: "prev",
        event_hash: "tiphash",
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
        event_hash: "prev",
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

function createClient(view: AuditStudioView = studioFixture()): ApiClient {
  return {
    getAuditStudio: vi.fn(async () => view),
  } as unknown as ApiClient;
}

describe("AuditStudio", () => {
  it("renders the verified banner, telemetry, ledger, and inspector", async () => {
    const user = userEvent.setup();
    const client = createClient();
    render(<AuditStudio client={client} caseId="case-1" caseMarking="tlp:green" />);
    await waitFor(() => {
      expect(screen.getByTestId("audit-chain-banner")).toHaveTextContent("CHAIN VERIFIED · SHA-256");
    });
    expect(screen.getByTestId("audit-kpi-filtered")).toHaveTextContent("2");
    expect(screen.getByTestId("audit-kpi-sensitive")).toHaveTextContent("1");
    expect(screen.getByTestId("audit-activity-chart")).toBeInTheDocument();
    expect(screen.getByTestId("audit-row-2")).toBeInTheDocument();
    await user.click(screen.getByTestId("audit-row-1"));
    expect(screen.getByTestId("audit-redacted-indicator")).toBeInTheDocument();
    expect(screen.getByTestId("audit-details-json")).toHaveTextContent("[REDACTED]");
    expect(client.getAuditStudio).toHaveBeenCalledWith(
      "case-1",
      expect.objectContaining({ markingCeiling: "tlp:green" }),
    );
  });

  it("shows a chain-break banner and reloads when filters change", async () => {
    const user = userEvent.setup();
    const client = createClient(
      studioFixture({
        chain_verification: {
          verified: false,
          total_events: 2,
          verified_events: 1,
          genesis_hash: "GENESIS",
          tip_hash: "prev",
          first_broken_seq: 2,
          failure_reason: "hash mismatch",
        },
      }),
    );
    render(<AuditStudio client={client} caseId="case-1" caseMarking="tlp:green" />);
    await waitFor(() => {
      expect(screen.getByTestId("audit-chain-banner")).toHaveTextContent("CHAIN BREAK DETECTED");
    });
    expect(screen.getByTestId("audit-break-reason")).toHaveTextContent("Sequence 2");
    await user.selectOptions(screen.getByTestId("audit-filter-kind"), "export");
    await waitFor(() => {
      expect(client.getAuditStudio).toHaveBeenCalledWith(
        "case-1",
        expect.objectContaining({ eventKind: "export" }),
      );
    });
  });
});
