import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { PortfolioMatrixView } from "../../api/types";
import { PortfolioStudio } from "./PortfolioStudio";

function matrixFixture(): PortfolioMatrixView {
  return {
    effective_marking: "tlp:green",
    redacted_case_count: 1,
    totals: {
      visible_cases: 2,
      total_entities: 6,
      total_links: 3,
      total_evidence: 2,
      total_pending_proposals: 1,
      total_active_alerts: 2,
      total_resolution_candidates: 0,
      shared_entity_bridges: 1,
      audit_chains_valid: 2,
      audit_chains_broken: 0,
    },
    tlp_distribution: [
      { marking: "tlp:green", case_count: 1, entity_count: 4 },
      { marking: "tlp:amber", case_count: 1, entity_count: 2 },
    ],
    cases: [
      {
        case_id: "case-a",
        case_name: "Alpha Green",
        marking: "tlp:green",
        updated_at: "2024-02-01T00:00:00Z",
        entities: 4,
        links: 2,
        evidence: 1,
        hypotheses: 1,
        pending_proposals: 1,
        active_alerts: 2,
        resolution_candidates: 0,
        provenance_mix: { collected: 3, extracted: 1, analyst: 0, ai: 0 },
        audit_chain_ok: true,
        audit_entry_count: 4,
        pressure_score: 13,
        pressure_band: "elevated",
      },
      {
        case_id: "case-b",
        case_name: "Bravo Amber",
        marking: "tlp:amber",
        updated_at: "2024-01-15T00:00:00Z",
        entities: 2,
        links: 1,
        evidence: 1,
        hypotheses: 0,
        pending_proposals: 0,
        active_alerts: 0,
        resolution_candidates: 0,
        provenance_mix: { collected: 2, extracted: 0, analyst: 0, ai: 0 },
        audit_chain_ok: true,
        audit_entry_count: 2,
        pressure_score: 0,
        pressure_band: "nominal",
      },
    ],
    overlap_matrix: [
      {
        case_a_id: "case-a",
        case_b_id: "case-a",
        shared_entity_count: 4,
        jaccard_score: 1,
        top_shared_kinds: ["domain"],
      },
      {
        case_a_id: "case-a",
        case_b_id: "case-b",
        shared_entity_count: 1,
        jaccard_score: 0.2,
        top_shared_kinds: ["domain"],
      },
      {
        case_a_id: "case-b",
        case_b_id: "case-a",
        shared_entity_count: 1,
        jaccard_score: 0.2,
        top_shared_kinds: ["domain"],
      },
      {
        case_a_id: "case-b",
        case_b_id: "case-b",
        shared_entity_count: 2,
        jaccard_score: 1,
        top_shared_kinds: ["domain"],
      },
    ],
    shared_hotspots: [
      {
        kind: "domain",
        value: "shared-bridge.example",
        case_count: 2,
        case_ids: ["case-a", "case-b"],
      },
    ],
  };
}

describe("PortfolioStudio", () => {
  it("renders KPIs, matrix actions, heatmap, and hotspots", async () => {
    const user = userEvent.setup();
    const onOpenCase = vi.fn();
    const onTriageAlerts = vi.fn();
    const onReviewProposals = vi.fn();
    const onOpenBridgeMatrix = vi.fn();
    const onFocusHotspot = vi.fn();
    const client = {
      portfolioMatrix: vi.fn().mockResolvedValue(matrixFixture()),
    } as unknown as ApiClient;

    render(
      <PortfolioStudio
        client={client}
        maxMarking="tlp:green"
        onOpenCase={onOpenCase}
        onTriageAlerts={onTriageAlerts}
        onReviewProposals={onReviewProposals}
        onOpenBridgeMatrix={onOpenBridgeMatrix}
        onFocusHotspot={onFocusHotspot}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId("portfolio-kpi-strip")).toBeInTheDocument();
    });
    expect(screen.getByTestId("portfolio-redacted-badge")).toHaveTextContent("1 redacted");
    expect(screen.getByText("Alpha Green")).toBeInTheDocument();
    const openButtons = screen.getAllByRole("button", { name: "Open Case" });
    const firstOpen = openButtons[0];
    expect(firstOpen).toBeDefined();
    if (!firstOpen) {
      throw new Error("expected Open Case action");
    }
    await user.click(firstOpen);
    expect(onOpenCase).toHaveBeenCalledWith("case-a");

    await user.click(screen.getByTestId("portfolio-tab-overlap"));
    expect(screen.getByTestId("portfolio-heatmap")).toBeInTheDocument();
    expect(screen.getByText("shared-bridge.example")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Bridge Matrix" }));
    expect(onOpenBridgeMatrix).toHaveBeenCalledWith("case-a");

    await user.click(screen.getByTestId("portfolio-tab-posture"));
    expect(screen.getByTestId("portfolio-posture")).toBeInTheDocument();
  });
});
