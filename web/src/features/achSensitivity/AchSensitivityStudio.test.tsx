import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { AchSensitivityView, AchSimulateView } from "../../api/types";
import { AchSensitivityStudio } from "./AchSensitivityStudio";
import { resetAchSensitivitySessions } from "./achSensitivityState";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>("../../api/client");
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

function viewFixture(): AchSensitivityView {
  return {
    investigation_id: "case-1",
    marking_ceiling: "tlp:green",
    nato_weighted: false,
    baseline_ranking: [
      {
        hypothesis_id: "h1",
        title: "Alpha",
        inconsistency_score: 1,
        consistency_count: 2,
        support_score: 3,
        rank: 1,
      },
      {
        hypothesis_id: "h2",
        title: "Beta",
        inconsistency_score: 3,
        consistency_count: 1,
        support_score: 1,
        rank: 2,
      },
    ],
    baseline_leader_id: "h1",
    baseline_leader_title: "Alpha",
    lead_margin: 2,
    leave_one_out: [
      {
        evidence_id: "e1",
        evidence_kind: "source",
        label: "DNS",
        provenance: "collected",
        diagnosticity_score: 80,
        flips_leader: true,
        new_leader_id: "h2",
        new_leader_title: "Beta",
        lead_margin_delta: -2,
        impact_tier: "critical_flip",
      },
    ],
    stress_tests: [
      {
        scenario_id: "baseline",
        leader_id: "h1",
        leader_title: "Alpha",
        leader_changed: false,
        lead_margin: 2,
        included_evidence_count: 2,
        ranking: [],
      },
      {
        scenario_id: "no_ai_evidence",
        leader_id: "h2",
        leader_title: "Beta",
        leader_changed: true,
        lead_margin: 1,
        included_evidence_count: 1,
        ranking: [],
      },
    ],
    robustness_score: 55,
    fragility_verdict: "sensitive",
    visible_hypothesis_count: 2,
    visible_evidence_count: 2,
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

function simulateFixture(): AchSimulateView {
  return {
    investigation_id: "case-1",
    nato_weighted: false,
    baseline_ranking: viewFixture().baseline_ranking,
    simulated_ranking: [
      {
        hypothesis_id: "h2",
        title: "Beta",
        inconsistency_score: 0,
        consistency_count: 1,
        support_score: 1,
        rank: 1,
      },
    ],
    leader_changed: true,
    baseline_leader: viewFixture().baseline_ranking[0],
    simulated_leader: {
      hypothesis_id: "h2",
      title: "Beta",
      inconsistency_score: 0,
      consistency_count: 1,
      support_score: 1,
      rank: 1,
    },
    lead_margin_before: 2,
    lead_margin_after: 0,
    applied_override_count: 0,
    excluded_evidence_count: 1,
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

describe("AchSensitivityStudio", () => {
  beforeEach(() => {
    resetAchSensitivitySessions();
  });

  it("renders robustness, stress flips, leave-one-out, and runs a simulation", async () => {
    const user = userEvent.setup();
    const getAchSensitivity = vi.fn().mockResolvedValue(viewFixture());
    const simulateAchScenario = vi.fn().mockResolvedValue(simulateFixture());
    const onOpenStudio = vi.fn();
    render(
      <AchSensitivityStudio
        client={{ getAchSensitivity, simulateAchScenario } as unknown as ApiClient}
        caseId="case-1"
        caseMarking="tlp:green"
        onOpenStudio={onOpenStudio}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("ach-sens-verdict")).toHaveTextContent("SENSITIVE");
    });
    expect(screen.getByTestId("ach-sens-gauge")).toBeInTheDocument();
    expect(screen.getByTestId("ach-sens-flip-no_ai_evidence")).toHaveTextContent("LEADER FLIP");
    expect(screen.getByTestId("ach-sens-loo-e1")).toHaveTextContent("DNS");
    await user.click(screen.getByTestId("ach-sens-exclude-e1"));
    await user.click(screen.getByTestId("ach-sens-run"));
    await waitFor(() => {
      expect(screen.getByTestId("ach-sens-sim-flip")).toHaveTextContent("LEADER FLIP");
    });
    expect(simulateAchScenario).toHaveBeenCalled();
    await user.click(screen.getByText("ACH Matrix"));
    expect(onOpenStudio).toHaveBeenCalledWith("ach");
  });
});
