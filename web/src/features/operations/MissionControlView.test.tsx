import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { OperationsOverviewView } from "../../api/types";
import { MissionControlView } from "./MissionControlView";

function overviewFixture(): OperationsOverviewView {
  return {
    ceiling: null,
    kpis: {
      visible_case_count: 2,
      excluded_case_count: 0,
      total_entities: 12,
      total_relationships: 7,
      total_pending_proposals: 1,
      total_open_conflicts: 2,
      total_triggered_watches: 1,
      total_schema_violations: 0,
      verified_audit_chain_count: 2,
    },
    audit_chain_health: {
      verified_case_count: 2,
      broken_case_count: 0,
      total_audit_entries: 5,
    },
    cases: [
      {
        investigation_id: "case-a",
        name: "Alpha Green",
        description: "primary case",
        marking: "tlp:green",
        updated_at: "2024-02-01T00:00:00Z",
        entity_count: 8,
        relationship_count: 4,
        evidence_count: 3,
        finding_count: 2,
        pending_proposal_count: 1,
        open_conflict_count: 0,
        active_watch_count: 1,
        triggered_watch_count: 1,
        schema_has_custom: false,
        schema_violation_count: 0,
        active_merge_count: 0,
        audit_entry_count: 3,
        audit_chain_valid: true,
        latest_activity_at: "2024-02-01T12:00:00Z",
      },
      {
        investigation_id: "case-b",
        name: "Bravo Amber",
        description: "secondary",
        marking: "tlp:amber",
        updated_at: "2024-01-15T00:00:00Z",
        entity_count: 4,
        relationship_count: 3,
        evidence_count: 1,
        finding_count: 0,
        pending_proposal_count: 0,
        open_conflict_count: 2,
        active_watch_count: 0,
        triggered_watch_count: 0,
        schema_has_custom: true,
        schema_violation_count: 0,
        active_merge_count: 1,
        audit_entry_count: 2,
        audit_chain_valid: true,
        latest_activity_at: "2024-01-15T08:00:00Z",
      },
    ],
    recent_activity: [
      {
        investigation_id: "case-a",
        investigation_name: "Alpha Green",
        investigation_marking: "tlp:green",
        action: "entity_created",
        actor: "analyst",
        timestamp: "2024-02-01T12:00:00Z",
        summary: "Added example.com",
        audit_seq: 3,
      },
    ],
  };
}

describe("MissionControlView", () => {
  it("renders KPI strip, portfolio cards, activity, and deep-links", async () => {
    const user = userEvent.setup();
    const fixture = overviewFixture();
    const operationsOverview = vi.fn(async () => fixture);
    const client = { operationsOverview } as unknown as ApiClient;
    const onOpenCase = vi.fn();
    render(<MissionControlView client={client} onOpenCase={onOpenCase} />);

    await waitFor(() => expect(screen.getByTestId("mission-control-view")).toBeInTheDocument());
    expect(operationsOverview).toHaveBeenCalled();
    await waitFor(() => expect(screen.getByTestId("mission-kpi-strip")).toBeInTheDocument());
    expect(screen.getByTestId("mission-case-case-a")).toBeInTheDocument();
    expect(screen.getByTestId("mission-case-case-b")).toBeInTheDocument();
    expect(screen.getByText("Added example.com")).toBeInTheDocument();

    await user.click(screen.getByTestId("mission-open-triad-case-a"));
    expect(onOpenCase).toHaveBeenCalledWith("case-a", { kind: "view", view: "triad" });

    await user.click(screen.getByTestId("mission-open-ingest-case-b"));
    expect(onOpenCase).toHaveBeenCalledWith("case-b", { kind: "governance", tab: "ingest" });

    await user.click(screen.getByTestId("mission-open-watches-case-a"));
    expect(onOpenCase).toHaveBeenCalledWith("case-a", {
      kind: "governance",
      tab: "watchlists",
    });

    await user.click(screen.getByTestId("mission-open-watchlists-case-a"));
    expect(onOpenCase).toHaveBeenCalledWith("case-a", {
      kind: "governance",
      tab: "watchlists",
    });

    await user.type(screen.getByTestId("mission-search"), "bravo");
    await waitFor(() => {
      expect(screen.queryByTestId("mission-case-case-a")).not.toBeInTheDocument();
      expect(screen.getByTestId("mission-case-case-b")).toBeInTheDocument();
    });
  });

  it("reloads when the TLP ceiling changes", async () => {
    const user = userEvent.setup();
    const operationsOverview = vi
      .fn()
      .mockResolvedValueOnce(overviewFixture())
      .mockResolvedValueOnce({
        ...overviewFixture(),
        ceiling: "tlp:green",
        kpis: { ...overviewFixture().kpis, visible_case_count: 1, excluded_case_count: 1 },
        cases: [overviewFixture().cases[0]],
      });
    const client = { operationsOverview } as unknown as ApiClient;
    render(<MissionControlView client={client} onOpenCase={vi.fn()} />);
    await waitFor(() => expect(screen.getByTestId("mission-case-case-a")).toBeInTheDocument());
    await user.selectOptions(screen.getByTestId("mission-ceiling"), "tlp:green");
    await waitFor(() =>
      expect(operationsOverview).toHaveBeenLastCalledWith(
        expect.objectContaining({ ceiling: "tlp:green" }),
      ),
    );
  });
});
