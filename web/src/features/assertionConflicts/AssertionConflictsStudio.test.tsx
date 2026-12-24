import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { AssertionConflictResolveView, AssertionConflictStudioView } from "../../api/types";
import { AssertionConflictsStudio } from "./AssertionConflictsStudio";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>("../../api/client");
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

function viewFixture(): AssertionConflictStudioView {
  return {
    investigation_id: "case-1",
    marking_ceiling: "tlp:green",
    include_resolved: false,
    total_visible_assertions: 2,
    filtered_count: 1,
    truncated: false,
    summary: {
      total_assertions: 2,
      active_conflicts: 1,
      high_severity_conflicts: 1,
      ai_vs_collected_conflicts: 1,
      affected_entities: 1,
      resolved_conflicts: 0,
      top_conflicting_keys: [{ key: "registrar", count: 1 }],
      by_provenance: [{ provenance: "collected", badge: "COL", count: 1 }],
      by_nato: [{ grade: "ungraded", count: 2 }],
    },
    conflicts: [
      {
        group_id: "e1:registrar",
        entity_id: "e1",
        entity_kind: "domain",
        entity_label: "hub.example",
        key: "registrar",
        conflict_kind: "ai_vs_collected",
        severity: "high",
        resolved: false,
        distinct_value_count: 2,
        recommended_winner: {
          assertion_id: "a1",
          value: "Alpha Registrar",
          provenance: "collected",
          provenance_badge: "COL",
          advisory: true,
          reason: "Advisory only",
        },
        candidates: [
          {
            assertion_id: "a1",
            entity_id: "e1",
            key: "registrar",
            value: "Alpha Registrar",
            normalized_value: "alpha registrar",
            provenance: "collected",
            provenance_badge: "COL",
            confidence: "high",
            evidence_count: 1,
            asserted_by: "",
            recorded_at: "2024-01-02T00:00:00Z",
            active: true,
          },
          {
            assertion_id: "a2",
            entity_id: "e1",
            key: "registrar",
            value: "Beta Registrar",
            normalized_value: "beta registrar",
            provenance: "ai",
            provenance_badge: "AI",
            confidence: "high",
            evidence_count: 0,
            asserted_by: "",
            recorded_at: "2024-01-03T00:00:00Z",
            active: true,
          },
        ],
      },
    ],
    recommended_winner_advisory_only: true,
    never_auto_applied: true,
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

const preview: AssertionConflictResolveView = {
  investigation_id: "case-1",
  dry_run: true,
  applied: false,
  operation: "confirm_winner",
  rationale: "analyst confirmed collected registrar",
  entity_id: "e1",
  key: "registrar",
  winning_assertion_id: "a1",
  superseded_assertion_ids: ["a2"],
  preserved_original_assertion_ids: ["a1", "a2"],
  original_assertions_preserved: true,
  ai_never_relabelled_collected: true,
  recommended_winner_advisory_only: true,
  tlp_enforced: true,
};

describe("AssertionConflictsStudio", () => {
  it("loads KPIs, requires dry-run before apply, and pivots to Dossier 360", async () => {
    const user = userEvent.setup();
    const getAssertionConflictStudio = vi.fn().mockResolvedValue(viewFixture());
    const resolveAssertionConflict = vi
      .fn()
      .mockResolvedValueOnce(preview)
      .mockResolvedValueOnce({ ...preview, dry_run: false, applied: true, audit_event_id: "L-9" });
    const onOpenDossier360 = vi.fn();
    const client = {
      getAssertionConflictStudio,
      resolveAssertionConflict,
    } as unknown as ApiClient;

    render(
      <AssertionConflictsStudio
        client={client}
        caseId="case-1"
        caseMarking="tlp:green"
        selectedEntityId={null}
        onSelectEntity={vi.fn()}
        onOpenDossier360={onOpenDossier360}
        onOpenEvidenceVault={vi.fn()}
        onOpenGraph={vi.fn()}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId("assertion-conflicts-kpis")).toHaveTextContent("Active conflicts");
    });
    expect(screen.getByTestId("assertion-conflicts-advisory")).toHaveTextContent("never auto-applied");
    expect(screen.getByTestId("assertion-conflicts-apply")).toBeDisabled();

    await user.click(screen.getByTestId("assertion-conflicts-row-e1:registrar"));
    await user.type(
      screen.getByTestId("assertion-conflicts-rationale"),
      "analyst confirmed collected registrar",
    );
    await user.click(screen.getByTestId("assertion-conflicts-preview"));
    await waitFor(() => {
      expect(screen.getByTestId("assertion-conflicts-preview-panel")).toHaveTextContent("confirm_winner");
    });
    expect(resolveAssertionConflict).toHaveBeenCalledWith(
      "case-1",
      expect.objectContaining({ dry_run: true }),
    );
    expect(screen.getByTestId("assertion-conflicts-apply")).not.toBeDisabled();

    await user.click(screen.getByText("Dossier 360"));
    expect(onOpenDossier360).toHaveBeenCalledWith("e1");

    getAssertionConflictStudio.mockResolvedValue({
      ...viewFixture(),
      filtered_count: 0,
      summary: { ...viewFixture().summary, active_conflicts: 0, affected_entities: 0 },
      conflicts: [],
    });
    await user.click(screen.getByTestId("assertion-conflicts-apply"));
    await waitFor(() => {
      expect(screen.getByTestId("assertion-conflicts-result")).toHaveTextContent("Audit L-9");
    });
    expect(resolveAssertionConflict).toHaveBeenCalledWith(
      "case-1",
      expect.objectContaining({ dry_run: false }),
    );
    expect(screen.getByText("No visible conflicts for the current filters.")).toBeInTheDocument();
  });
});
