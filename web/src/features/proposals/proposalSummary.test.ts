import { describe, expect, it } from "vitest";
import type { Proposal } from "../../api/types";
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
