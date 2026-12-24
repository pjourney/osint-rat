import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { LineageStudioView } from "../../api/types";
import { LineageStudio } from "./LineageStudio";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>("../../api/client");
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

function studioFixture(): LineageStudioView {
  return {
    case_id: "case-1",
    case_name: "Lineage Case",
    effective_marking: "tlp:clear",
    kpis: {
      source_count: 2,
      evidence_count: 2,
      entity_count: 2,
      link_count: 1,
      corroborated_count: 1,
      single_source_count: 1,
      ai_only_count: 1,
      unverified_count: 0,
      provenance_mix: { collected: 1, extracted: 0, analyst: 0, ai: 1 },
    },
    dag: {
      nodes: [
        {
          id: "src:dns",
          layer: 0,
          kind: "source",
          label: "dns",
          provenance: "collected",
          marking: "tlp:clear",
        },
        {
          id: "ev:1",
          layer: 1,
          kind: "evidence",
          label: "DNS lookup",
          provenance: "collected",
          marking: "tlp:clear",
          admiralty: "B2",
        },
        {
          id: "ent:ent-1",
          layer: 2,
          kind: "claim",
          label: "solo.example",
          provenance: "collected",
          marking: "tlp:clear",
          corroboration_grade: "single_source",
          distinct_source_count: 1,
          target_id: "ent-1",
        },
      ],
      edges: [
        { from_id: "src:dns", to_id: "ev:1", kind: "source_evidence" },
        { from_id: "ev:1", to_id: "ent:ent-1", kind: "evidence_claim" },
      ],
    },
    admiralty_matrix: [
      { reliability: "B", credibility: 2, evidence_count: 1, entity_support_count: 1 },
    ],
    unrated_evidence_count: 1,
    source_profiles: [
      {
        source: "dns",
        evidence_count: 2,
        supported_entities: 2,
        provenance_mix: { collected: 2, extracted: 0, analyst: 0, ai: 0 },
        rated_count: 1,
        dominant_admiralty: "B2",
        share_pct: 66.6,
      },
    ],
    vulnerabilities: [
      {
        target_kind: "entity",
        target_id: "ent-ai",
        label: "ghost.example",
        provenance: "agent",
        marking: "tlp:clear",
        corroboration_grade: "ai_only",
        distinct_source_count: 1,
        evidence_count: 1,
        has_ai_provenance: true,
        recommendation: "AI-only inference — verify against collected evidence before release",
      },
      {
        target_kind: "entity",
        target_id: "ent-1",
        label: "solo.example",
        provenance: "collected",
        marking: "tlp:clear",
        corroboration_grade: "single_source",
        distinct_source_count: 1,
        evidence_count: 1,
        has_ai_provenance: false,
        recommendation: "Corroborate with independent passive collector",
      },
    ],
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

function createClient(): ApiClient {
  return {
    getLineageStudio: vi.fn(async () => studioFixture()),
  } as unknown as ApiClient;
}

describe("LineageStudio", () => {
  it("loads KPIs, DAG, triage, and Admiralty tabs", async () => {
    const user = userEvent.setup();
    const client = createClient();
    const onSelectEntity = vi.fn();
    const onOpenInGraph = vi.fn();
    render(
      <LineageStudio
        client={client}
        caseId="case-1"
        caseMarking="tlp:clear"
        selectedEntityId="ent-1"
        onSelectEntity={onSelectEntity}
        onOpenInGraph={onOpenInGraph}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("kpi-sources")).toHaveTextContent("2");
    });
    expect(screen.getByTestId("kpi-single-source")).toHaveTextContent("1");
    expect(screen.getByTestId("kpi-ai-only")).toHaveTextContent("1");
    expect(screen.getByTestId("lineage-dag-svg")).toBeInTheDocument();
    await user.click(screen.getByTestId("lineage-node-ent:ent-1"));
    expect(onSelectEntity).toHaveBeenCalledWith("ent-1");
    await user.click(screen.getByTestId("lineage-tab-triage"));
    expect(screen.getByText("ghost.example")).toBeInTheDocument();
    await user.click(screen.getByTestId("lineage-risk-ai_only"));
    expect(screen.getByText("ghost.example")).toBeInTheDocument();
    expect(screen.queryByText("solo.example")).not.toBeInTheDocument();
    await user.click(screen.getByTestId("lineage-tab-admiralty"));
    expect(screen.getByTestId("lineage-unrated")).toHaveTextContent("Unrated 1");
    expect(screen.getByTestId("admiralty-B2")).toHaveTextContent("1");
    expect(screen.getByText("dns")).toBeInTheDocument();
    await user.click(screen.getByTestId("lineage-focus-toggle"));
    await waitFor(() => {
      expect(client.getLineageStudio).toHaveBeenCalledWith(
        "case-1",
        expect.objectContaining({ entityId: "ent-1" }),
      );
    });
  });
});
