import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { BlindSpotStudioView } from "../../api/types";
import { BlindspotAnalysisStudio } from "./BlindspotAnalysisStudio";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>("../../api/client");
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

function viewFixture(): BlindSpotStudioView {
  return {
    investigation_id: "case-1",
    case_name: "Demo",
    effective_marking: "tlp:green",
    stale_days: 90,
    reference_time: "2024-01-20T00:00:00Z",
    categories: [],
    severities: [],
    limit: 100,
    resilience_score: 62,
    posture: "watch",
    category_scores: [
      { category: "collector_gap", score: 40, finding_count: 1 },
    ],
    findings_by_severity: { critical: 0, high: 1, medium: 0, low: 0 },
    findings_by_category: {
      single_source: 0,
      ai_reliance: 0,
      collector_gap: 1,
      temporal_gap: 0,
      graph_isolation: 0,
      hypothesis_gap: 0,
    },
    collector_matrix: [
      {
        entity_kind: "domain",
        collector: "dns",
        eligible_entities: 1,
        covered_entities: 1,
        coverage_pct: 100,
      },
      {
        entity_kind: "domain",
        collector: "http",
        eligible_entities: 1,
        covered_entities: 0,
        coverage_pct: 0,
      },
    ],
    blind_spots: [
      {
        finding_id: "collector_gap:entity:e1",
        category: "collector_gap",
        severity: "high",
        score: 80,
        title: "Collector gap on examplecorp.com",
        explanation: "Domain is missing HTTP coverage.",
        remediation: "Open Collectors and run the missing passive collectors.",
        target_studio: "collectors",
        entity_ids: ["e1"],
        evidence_ids: ["s1"],
        provenance_mix: { collected: 1, external: 0, analyst: 0, analytical: 0, agent: 1 },
      },
    ],
    truncated: false,
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

describe("BlindspotAnalysisStudio", () => {
  it("renders the scorecard, backlog inspector, matrix, and pivots", async () => {
    const user = userEvent.setup();
    const getBlindSpotStudio = vi.fn().mockResolvedValue(viewFixture());
    const onOpenStudio = vi.fn();
    const onOpenDossier360 = vi.fn();
    render(
      <BlindspotAnalysisStudio
        client={{ getBlindSpotStudio } as unknown as ApiClient}
        caseId="case-1"
        caseMarking="tlp:green"
        selectedEntityId="e1"
        onSelectEntity={vi.fn()}
        onOpenDossier360={onOpenDossier360}
        onOpenStudio={onOpenStudio}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("blindspot-scorecard")).toHaveTextContent("62");
    });
    expect(screen.getByTestId("blindspot-posture")).toHaveTextContent("watch");
    expect(screen.getByTestId("blindspot-inspector")).toHaveTextContent("Collector gap on examplecorp.com");
    expect(screen.getByTestId("blindspot-provenance")).toHaveTextContent("COL");
    expect(screen.getByTestId("blindspot-provenance")).toHaveTextContent("AI");
    await user.click(screen.getByTestId("blindspot-pivot-collectors"));
    expect(onOpenStudio).toHaveBeenCalledWith("collectors");
    await user.click(screen.getByTestId("blindspot-pivot-playbooks"));
    expect(onOpenStudio).toHaveBeenCalledWith("playbooks");
    await user.click(screen.getByTestId("blindspot-pivot-ach"));
    expect(onOpenStudio).toHaveBeenCalledWith("ach");
    await user.click(screen.getByTestId("blindspot-pivot-evidenceVault"));
    expect(onOpenStudio).toHaveBeenCalledWith("evidenceVault");
    await user.click(screen.getByTestId("blindspot-pivot-assertionConflicts"));
    expect(onOpenStudio).toHaveBeenCalledWith("assertionConflicts");
    await user.click(screen.getByTestId("blindspot-pivot-releaseReadiness"));
    expect(onOpenStudio).toHaveBeenCalledWith("releaseReadiness");
    await user.click(screen.getByTestId("blindspot-pivot-dossier360"));
    expect(onOpenDossier360).toHaveBeenCalledWith("e1");
    await user.click(screen.getByTestId("blindspot-tab-matrix"));
    expect(screen.getByTestId("blindspot-cell-domain-http")).toHaveTextContent("0%");
    await user.click(screen.getByTestId("blindspot-category-collector_gap"));
    await waitFor(() => {
      expect(getBlindSpotStudio).toHaveBeenCalledWith(
        "case-1",
        expect.objectContaining({ categories: "collector_gap" }),
      );
    });
  });
});
