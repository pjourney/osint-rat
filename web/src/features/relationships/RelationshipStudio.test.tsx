import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { RelationshipStudioView } from "../../api/types";
import { RelationshipStudio } from "./RelationshipStudio";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>("../../api/client");
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

function viewFixture(): RelationshipStudioView {
  return {
    investigation_id: "case-1",
    marking_ceiling: "tlp:green",
    total_visible_relationships: 1,
    filtered_count: 1,
    truncated: false,
    summary: {
      total_relationships: 1,
      corroborated_count: 1,
      uncorroborated_count: 0,
      ai_only_count: 0,
      reciprocal_pair_count: 0,
      average_confidence: 0.75,
      by_kind: [{ kind: "resolves_to", count: 1 }],
      by_provenance: [{ provenance: "collected", badge: "COL", count: 1 }],
    },
    adjacency_matrix: {
      kinds: ["domain", "ip"],
      cells: [
        {
          source_kind: "domain",
          target_kind: "ip",
          count: 1,
          corroborated_count: 1,
          ai_only_count: 0,
          avg_confidence: 0.75,
        },
      ],
    },
    relationships: [
      {
        id: "rel-1",
        kind: "resolves_to",
        source_id: "e1",
        source_label: "hub.example",
        source_kind: "domain",
        target_id: "e2",
        target_label: "192.0.2.10",
        target_kind: "ip",
        provenance: "collected",
        provenance_badge: "COL",
        confidence: 0.75,
        marking: "tlp:green",
        created_at: "2024-01-02T00:00:00Z",
        corroborating_evidence_count: 1,
        has_reciprocal: false,
        risk_flags: [],
        rationale: "collected dns",
      },
    ],
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

describe("RelationshipStudio", () => {
  it("renders KPIs, toggles a heatmap cell, and pivots to dossier and pathfinder", async () => {
    const user = userEvent.setup();
    const getRelationshipStudio = vi.fn().mockResolvedValue(viewFixture());
    const onOpenDossier360 = vi.fn();
    const onSelectEntity = vi.fn();
    const onOpenPathfinder = vi.fn();
    render(
      <RelationshipStudio
        client={{ getRelationshipStudio } as unknown as ApiClient}
        caseId="case-1"
        caseMarking="tlp:green"
        selectedEntityId="e1"
        onSelectEntity={onSelectEntity}
        onOpenDossier360={onOpenDossier360}
        onOpenPathfinder={onOpenPathfinder}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("relationship-kpi-total")).toHaveTextContent("1");
    });
    expect(getRelationshipStudio).toHaveBeenCalled();
    expect(screen.getByTestId("relationship-heatmap")).toBeInTheDocument();
    expect(screen.getByTestId("relationship-row-rel-1")).toHaveTextContent("hub.example");
    await user.click(screen.getByTestId("relationship-heatmap-domain-ip"));
    await waitFor(() => {
      expect(getRelationshipStudio).toHaveBeenCalledTimes(2);
    });
    await user.click(screen.getByTestId("relationship-inspect-source-rel-1"));
    expect(onSelectEntity).toHaveBeenCalledWith("e1");
    await user.click(screen.getByTestId("relationship-dossier-target-rel-1"));
    expect(onOpenDossier360).toHaveBeenCalledWith("e2");
    await user.click(screen.getByTestId("relationship-pathfinder-rel-1"));
    expect(onOpenPathfinder).toHaveBeenCalledWith("e1", "e2");
  });
});
