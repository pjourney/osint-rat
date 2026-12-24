import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { CaseCompareView, InvestigationSummary } from "../../api/types";
import { CaseCompareStudio } from "./CaseCompareStudio";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>("../../api/client");
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

function summary(id: string, name: string): InvestigationSummary {
  return {
    investigation: {
      id,
      name,
      description: "",
      tags: [],
      marking: "tlp:green",
      created_at: "2024-01-01T00:00:00Z",
      updated_at: "2024-01-01T00:00:00Z",
    },
    page_count: 0,
    source_count: 0,
    finding_count: 0,
    entity_count: 1,
  };
}

function viewFixture(): CaseCompareView {
  return {
    left_investigation_id: "left",
    right_investigation_id: "right",
    left_investigation_name: "Left",
    right_investigation_name: "Right",
    left_marking: "tlp:green",
    right_marking: "tlp:green",
    match_mode: "normalized",
    limit: 100,
    truncated: false,
    kpis: {
      left_entity_count: 2,
      right_entity_count: 2,
      shared_entity_count: 1,
      left_only_entity_count: 1,
      right_only_entity_count: 1,
      divergent_entity_count: 1,
      total_attribute_conflicts: 1,
      shared_evidence_count: 1,
      entity_jaccard_pct: 33.3,
      evidence_jaccard_pct: 50,
      kind_breakdown: [{ kind: "domain", shared: 1, left_only: 1, right_only: 1 }],
    },
    matched: [
      {
        match_reason: "canonical_label",
        left: {
          id: "e1",
          kind: "domain",
          label: "shared.example",
          value: "shared.example",
          marking: "tlp:green",
          provenance: "collected",
          provenance_badge: "COL",
          confidence: "high",
          degree: 1,
        },
        right: {
          id: "e2",
          kind: "domain",
          label: "shared.example",
          value: "shared.example",
          marking: "tlp:green",
          provenance: "collected",
          provenance_badge: "COL",
          confidence: "medium",
          degree: 0,
        },
        attribute_diffs: [
          {
            key: "role",
            left_value: "analyst",
            right_value: "operator",
            diff_kind: "conflict",
          },
        ],
        divergent: true,
      },
    ],
    left_only: [
      {
        entity: {
          id: "e3",
          kind: "domain",
          label: "left-only.example",
          value: "left-only.example",
          marking: "tlp:green",
          provenance: "collected",
          provenance_badge: "COL",
          confidence: "unknown",
          degree: 0,
        },
      },
    ],
    right_only: [],
    shared_evidence: [
      {
        match_key: "abc123",
        match_kind: "sha256",
        left_id: "s1",
        right_id: "s2",
        left_title: "Left page",
        right_title: "Right page",
        left_provenance: "collected",
        right_provenance: "collected",
        left_provenance_badge: "COL",
        right_provenance_badge: "COL",
        content_hash: "abc123",
      },
    ],
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

describe("CaseCompareStudio", () => {
  it("shows empty-state guidance when only one investigation exists", () => {
    render(
      <CaseCompareStudio
        client={{ getCaseCompareStudio: vi.fn() } as unknown as ApiClient}
        caseId="left"
        cases={[summary("left", "Left")]}
        caseMarking="tlp:green"
        onSelectEntity={vi.fn()}
        onOpenDossier360={vi.fn()}
        onOpenGraph={vi.fn()}
        onOpenBridge={vi.fn()}
      />,
    );
    expect(screen.getByTestId("case-compare-empty")).toHaveTextContent("second visible investigation");
  });

  it("loads KPIs, expands attribute diffs, and pivots", async () => {
    const user = userEvent.setup();
    const getCaseCompareStudio = vi.fn().mockResolvedValue(viewFixture());
    const onOpenDossier360 = vi.fn();
    const onOpenGraph = vi.fn();
    const onOpenBridge = vi.fn();
    render(
      <CaseCompareStudio
        client={{ getCaseCompareStudio } as unknown as ApiClient}
        caseId="left"
        cases={[summary("left", "Left"), summary("right", "Right")]}
        caseMarking="tlp:green"
        onSelectEntity={vi.fn()}
        onOpenDossier360={onOpenDossier360}
        onOpenGraph={onOpenGraph}
        onOpenBridge={onOpenBridge}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("case-compare-kpis")).toHaveTextContent("Shared entities");
    });
    expect(getCaseCompareStudio).toHaveBeenCalled();
    expect(screen.getByTestId("case-compare-entity-jaccard")).toHaveTextContent("33.3%");
    await user.click(screen.getByTestId("case-compare-expand-e1"));
    expect(screen.getByTestId("case-compare-diffs-e1")).toHaveTextContent("analyst");
    await user.click(screen.getByTestId("case-compare-dossier-e1"));
    expect(onOpenDossier360).toHaveBeenCalledWith("e1");
    await user.click(screen.getByTestId("case-compare-graph-e1"));
    expect(onOpenGraph).toHaveBeenCalledWith("e1");
    const bridgeButtons = screen.getAllByTestId("case-compare-bridge");
    expect(bridgeButtons.length).toBeGreaterThan(0);
    const firstBridge = bridgeButtons[0];
    if (!firstBridge) {
      throw new Error("expected a Cross-Case Bridge pivot");
    }
    await user.click(firstBridge);
    expect(onOpenBridge).toHaveBeenCalled();
    await user.click(screen.getByTestId("case-compare-tab-shared_evidence"));
    expect(screen.getByTestId("case-compare-evidence-s1")).toHaveTextContent("Left page");
  });
});
