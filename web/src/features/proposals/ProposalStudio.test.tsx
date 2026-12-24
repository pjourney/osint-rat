import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { ProposalStudioView } from "../../api/types";
import { ProposalStudio } from "./ProposalStudio";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>("../../api/client");
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

const VIEW: ProposalStudioView = {
  investigation_id: "c1",
  max_marking: "tlp:green",
  kpis: {
    pending: 1,
    approved: 0,
    rejected: 0,
    invalid: 0,
    by_kind: { finding: 1 },
    average_confidence: 0.25,
    redacted_count: 0,
    zero_silent_writeback: true,
    ai_never_relabelled_col: true,
  },
  proposals: [
    {
      id: "p1",
      short_ref: "X-1",
      kind: "finding",
      action: "ADD_FINDING",
      status: "pending",
      studio_status: "pending",
      provenance_badge: "AI",
      provenance: "agent",
      confidence: 0.25,
      confidence_label: "low",
      marking: "tlp:green",
      created_at: "2024-09-20T18:00:00Z",
      summary: "+ Finding: AI draft",
      diff: {
        summary: "Approve writes finding \"AI draft\" with agent provenance",
        before: [{ field: "finding", value: "(none)", change: "unchanged" }],
        after: [{ field: "finding", value: "AI draft", change: "added" }],
        writes_on_approve: true,
      },
      evidence: [],
      target_entity_ids: ["ent-1"],
    },
  ],
  audit: [],
};

describe("ProposalStudio", () => {
  it("loads the triage queue and batch-approves with rationale", async () => {
    const getProposalStudio = vi.fn().mockResolvedValue(VIEW);
    const batchDecideProposals = vi.fn().mockResolvedValue({
      decision: "approve",
      confirm: true,
      succeeded: 1,
      skipped: 0,
      failed: 0,
      outcomes: [],
    });
    const client = {
      getProposalStudio,
      batchDecideProposals,
    } as unknown as ApiClient;

    render(<ProposalStudio client={client} caseId="c1" caseMarking="tlp:green" />);
    await waitFor(() => expect(screen.getByTestId("proposal-p1")).toBeInTheDocument());
    expect(screen.getByTestId("proposal-kpis")).toHaveTextContent("Pending 1");
    expect(screen.getByTestId("proposal-pending-count")).toHaveTextContent("1 pending");
    fireEvent.click(screen.getByTestId("proposal-check-p1"));
    fireEvent.change(screen.getByTestId("proposal-rationale"), {
      target: { value: "analyst reviewed" },
    });
    fireEvent.click(screen.getByTestId("proposal-batch-approve"));
    await waitFor(() =>
      expect(batchDecideProposals).toHaveBeenCalledWith("c1", {
        confirm: true,
        decision: "approve",
        proposal_ids: ["p1"],
        rationale: "analyst reviewed",
      }),
    );
  });

  it("opens the diff inspector and audit export controls", async () => {
    const client = {
      getProposalStudio: vi.fn().mockResolvedValue(VIEW),
      batchDecideProposals: vi.fn(),
    } as unknown as ApiClient;
    render(<ProposalStudio client={client} caseId="c1" />);
    await waitFor(() => expect(screen.getByTestId("proposal-p1")).toBeInTheDocument());
    fireEvent.click(screen.getByTestId("proposal-tab-inspector"));
    expect(screen.getByTestId("proposal-inspector")).toBeInTheDocument();
    expect(screen.getByTestId("proposal-diff-before")).toHaveTextContent("(none)");
    expect(screen.getByTestId("proposal-diff-after")).toHaveTextContent("AI draft");
    fireEvent.click(screen.getByTestId("proposal-tab-audit"));
    expect(screen.getByTestId("proposal-export-csv")).toBeInTheDocument();
  });
});
