import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { ResolutionStudioView } from "../../api/types";
import { ResolutionStudio } from "./ResolutionStudio";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>("../../api/client");
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

const VIEW: ResolutionStudioView = {
  investigation_id: "c1",
  max_marking: "tlp:green",
  min_score: 0,
  kpis: {
    candidate_pair_count: 1,
    high_confidence_pair_count: 1,
    not_same_rejection_count: 0,
    active_merge_ledger_count: 0,
    property_conflict_count: 1,
    never_auto_merge: true,
    reversible_v17_ledger: true,
  },
  candidates: [
    {
      pair_id: "a:b",
      score: 0.82,
      high_confidence: true,
      rule: "normalized_name",
      reason: "normalized person name (hale jordan)",
      evidence: [],
      left: {
        id: "a",
        short_ref: "E-1",
        kind: "person",
        value: "Jordan Hale",
        label: "Jordan Hale",
        marking: "tlp:green",
        provenance: "analyst",
        provenance_badge: "ANL",
        identifier_summary: [{ key: "email", value: "jordan@examplecorp.com" }],
        neighbor_count: 1,
      },
      right: {
        id: "b",
        short_ref: "E-2",
        kind: "person",
        value: "Hale, Jordan",
        label: "Hale, Jordan",
        marking: "tlp:green",
        provenance: "analyst",
        provenance_badge: "ANL",
        identifier_summary: [{ key: "email", value: "jordan@examplecorp.com" }],
        neighbor_count: 1,
      },
      breakdown: {
        shared_identifiers: [
          {
            key: "email",
            canonical: "jordan@examplecorp.com",
            left_value: "jordan@examplecorp.com",
            right_value: "jordan@examplecorp.com",
          },
        ],
        name_similarity: 1,
        shared_neighbors: {
          shared_count: 1,
          neighbor_ids: ["n"],
          sample_neighbors: ["Northbridge"],
        },
        field_matches: [{ key: "email", left_value: "jordan@examplecorp.com", right_value: "jordan@examplecorp.com" }],
        field_conflicts: [{ key: "role", left_value: "analyst", right_value: "operator" }],
      },
      merge_preview: {
        consolidating_fields: [],
        conflicting_fields: [{ key: "role", left_value: "analyst", right_value: "operator" }],
        consolidating_edges: [],
        zero_writeback: true,
      },
    },
  ],
  rejections: [],
  property_conflicts: [
    {
      entity_id: "a",
      entity_label: "Jordan Hale",
      entity_kind: "person",
      entity_marking: "tlp:green",
      key: "role",
      assertions: [
        {
          assertion_id: "x",
          entity_id: "a",
          value: "analyst",
          provenance: "collected",
          provenance_badge: "COL",
          admiralty: "A1",
          confidence: "high",
          asserted_at: "2024-09-18T16:00:00Z",
          assertion_ref: "S-1",
        },
        {
          assertion_id: "y",
          entity_id: "a",
          value: "operator",
          provenance: "agent",
          provenance_badge: "AI",
          admiralty: "C3",
          confidence: "medium",
          asserted_at: "2024-09-18T16:00:00Z",
          assertion_ref: "S-2",
        },
      ],
    },
  ],
};

function createClient(): ApiClient {
  return {
    getResolutionStudio: vi.fn(async () => VIEW),
    mergeEntities: vi.fn(async () => ({ merge: {}, survivor: {} })),
    rejectResolution: vi.fn(async () => ({
      investigation_id: "c1",
      entity_a: "a",
      entity_b: "b",
      created_at: "2024-09-18T16:00:00Z",
    })),
  } as unknown as ApiClient;
}

describe("ResolutionStudio", () => {
  it("renders KPI badges, side-by-side compare, and never auto-merge copy", async () => {
    render(
      <ResolutionStudio
        client={createClient()}
        caseId="c1"
        caseMarking="tlp:green"
        onSelectEntity={vi.fn()}
        onOpenInGraph={vi.fn()}
        onOpenMergeLedger={vi.fn()}
      />,
    );
    await waitFor(() => expect(screen.getByTestId("resolution-studio")).toBeInTheDocument());
    expect(screen.getByTestId("resolution-kpis")).toHaveTextContent("never auto-merge");
    expect(screen.getByTestId("resolution-compare")).toHaveTextContent("Jordan Hale");
    expect(screen.getByTestId("resolution-compare")).toHaveTextContent("Left · survivor");
    expect(screen.getByTestId("resolution-compare")).not.toHaveTextContent("Right · survivor");
    expect(screen.getByTestId("resolution-breakdown")).toHaveTextContent("name similarity");
    expect(screen.getByTestId("resolution-merge-preview")).toHaveTextContent("role");
  });

  it("requires confirmation before merge and can mark not-same", async () => {
    const user = userEvent.setup();
    const client = createClient();
    render(
      <ResolutionStudio
        client={client}
        caseId="c1"
        onSelectEntity={vi.fn()}
        onOpenInGraph={vi.fn()}
        onOpenMergeLedger={vi.fn()}
      />,
    );
    await waitFor(() => expect(screen.getByTestId("resolution-merge")).toBeDisabled());
    await user.type(screen.getByTestId("resolution-rationale"), "same operator");
    expect(screen.getByTestId("resolution-merge")).toBeDisabled();
    await user.click(screen.getByTestId("resolution-confirm-merge"));
    await user.click(screen.getByTestId("resolution-merge"));
    await waitFor(() => expect(client.mergeEntities).toHaveBeenCalled());
  });

  it("shows property conflicts and the not-same registry tabs", async () => {
    const user = userEvent.setup();
    render(
      <ResolutionStudio
        client={createClient()}
        caseId="c1"
        onSelectEntity={vi.fn()}
        onOpenInGraph={vi.fn()}
        onOpenMergeLedger={vi.fn()}
      />,
    );
    await waitFor(() => expect(screen.getByTestId("resolution-tab-conflicts")).toBeInTheDocument());
    await user.click(screen.getByTestId("resolution-tab-conflicts"));
    expect(screen.getByTestId("resolution-conflicts")).toHaveTextContent("A1");
    expect(screen.getByTestId("resolution-conflicts")).toHaveTextContent("COL");
    await user.click(screen.getByTestId("resolution-tab-registry"));
    expect(screen.getByTestId("resolution-registry")).toBeInTheDocument();
    expect(screen.getByTestId("resolution-export-csv")).toBeInTheDocument();
  });
});
