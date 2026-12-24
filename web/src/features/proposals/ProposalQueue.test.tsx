import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { Proposal } from "../../api/types";
import { ProposalQueue } from "./ProposalQueue";
import { actionSummary, pendingCount } from "./proposalSummary";

const pending: Proposal = {
  id: "p1",
  investigation_id: "c1",
  agent_run_id: "r1",
  seq: 1,
  action: { action: "ADD_FINDING", title: "AI draft", details: "x" },
  status: "pending",
  created_at: "2024-03-01T00:00:00Z",
};

describe("proposalSummary", () => {
  it("summarizes actions and counts pending", () => {
    expect(actionSummary(pending.action)).toContain("AI draft");
    expect(pendingCount([pending, { ...pending, id: "p2", status: "accepted" }])).toBe(1);
  });
});

describe("ProposalQueue", () => {
  beforeEach(() => {
    vi.spyOn(window, "confirm").mockReturnValue(true);
  });

  it("lists pending proposals and approves with confirmation", async () => {
    const approveProposal = vi.fn().mockResolvedValue({ ...pending, status: "accepted" });
    const listProposals = vi
      .fn()
      .mockResolvedValueOnce([pending])
      .mockResolvedValueOnce([{ ...pending, status: "accepted" }]);
    const client = {
      listProposals,
      approveProposal,
      rejectProposal: vi.fn(),
    } as unknown as ApiClient;

    render(<ProposalQueue client={client} caseId="c1" />);
    await waitFor(() => expect(screen.getByTestId("proposal-p1")).toBeInTheDocument());
    expect(screen.getByTestId("proposal-pending-count")).toHaveTextContent("1 pending");
    fireEvent.click(screen.getByTestId("approve-p1"));
    await waitFor(() => expect(approveProposal).toHaveBeenCalledWith("c1", "p1"));
  });

  it("rejects without applying", async () => {
    const rejectProposal = vi.fn().mockResolvedValue({ ...pending, status: "rejected" });
    const listProposals = vi
      .fn()
      .mockResolvedValueOnce([pending])
      .mockResolvedValueOnce([{ ...pending, status: "rejected" }]);
    const client = {
      listProposals,
      approveProposal: vi.fn(),
      rejectProposal,
    } as unknown as ApiClient;

    render(<ProposalQueue client={client} caseId="c1" />);
    await waitFor(() => expect(screen.getByTestId("reject-p1")).toBeInTheDocument());
    fireEvent.click(screen.getByTestId("reject-p1"));
    await waitFor(() => expect(rejectProposal).toHaveBeenCalledWith("c1", "p1"));
  });
});
