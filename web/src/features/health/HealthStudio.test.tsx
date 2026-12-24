import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { OntologyHealthView } from "../../api/types";
import { HealthStudio } from "./HealthStudio";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>("../../api/client");
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

function viewFixture(): OntologyHealthView {
  return {
    investigation_id: "case-1",
    marking_ceiling: "tlp:green",
    stale_days: 90,
    reference_time: "2024-04-01T00:00:00Z",
    scorecard: {
      overall_score: 72,
      grade: "C",
      counts: {
        total_findings: 1,
        critical: 0,
        high: 1,
        medium: 0,
        low: 0,
        visible_entities: 3,
        visible_relationships: 2,
        visible_evidence: 2,
        visible_hypotheses: 0,
        corroborated_entity_ratio: 0.33,
        nato_graded_evidence_ratio: 0.5,
        ai_only_entity_ratio: 0.33,
      },
      findings: [
        {
          id: "provenance:entity:ai",
          category: "provenance",
          severity: "high",
          title: "AI-only entity ai.example",
          summary: "backed solely by AI provenance",
          subject_kind: "entity",
          subject_id: "ai",
          subject_label: "ai.example",
          provenance: "agent",
          provenance_badge: "AI",
          remediation_hint: "Open Lineage and attach collected evidence",
          recommended_studio: "lineage",
        },
      ],
    },
    dimensions: [
      { category: "provenance", score: 88, status: "pass", finding_count: 1, weight: 18 },
      { category: "corroboration", score: 100, status: "pass", finding_count: 0, weight: 16 },
      { category: "conflicts", score: 100, status: "pass", finding_count: 0, weight: 14 },
      { category: "topology", score: 100, status: "pass", finding_count: 0, weight: 10 },
      { category: "freshness", score: 100, status: "pass", finding_count: 0, weight: 14 },
      { category: "hypotheses", score: 94, status: "pass", finding_count: 1, weight: 12 },
      { category: "nato_grading", score: 100, status: "pass", finding_count: 0, weight: 16 },
    ],
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

describe("HealthStudio", () => {
  it("renders the scorecard, filters a dimension, and pivots to lineage and dossier", async () => {
    const user = userEvent.setup();
    const getHealthStudio = vi.fn().mockResolvedValue(viewFixture());
    const onOpenDossier360 = vi.fn();
    const onSelectEntity = vi.fn();
    const onOpenStudio = vi.fn();
    render(
      <HealthStudio
        client={{ getHealthStudio } as unknown as ApiClient}
        caseId="case-1"
        caseMarking="tlp:green"
        selectedEntityId="ai"
        onSelectEntity={onSelectEntity}
        onOpenDossier360={onOpenDossier360}
        onOpenStudio={onOpenStudio}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("health-grade")).toHaveTextContent("C");
    });
    expect(getHealthStudio).toHaveBeenCalled();
    expect(screen.getByTestId("health-gauge")).toBeInTheDocument();
    expect(screen.getByTestId("health-finding-provenance:entity:ai")).toHaveTextContent("AI-only");
    await user.click(screen.getByTestId("health-dimension-provenance"));
    expect(screen.getByTestId("health-finding-provenance:entity:ai")).toBeInTheDocument();
    await user.click(screen.getByTestId("health-inspect-provenance:entity:ai"));
    expect(onSelectEntity).toHaveBeenCalledWith("ai");
    await user.click(screen.getByTestId("health-dossier-provenance:entity:ai"));
    expect(onOpenDossier360).toHaveBeenCalledWith("ai");
    await user.click(screen.getByTestId("health-studio-provenance:entity:ai"));
    expect(onOpenStudio).toHaveBeenCalledWith("lineage");
  });
});
