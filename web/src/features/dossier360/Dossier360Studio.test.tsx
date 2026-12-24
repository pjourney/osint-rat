import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { Dossier360View, Entity } from "../../api/types";
import { Dossier360Studio } from "./Dossier360Studio";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>("../../api/client");
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

function entityFixture(): Entity {
  return {
    id: "ent-1",
    investigation_id: "case-1",
    seq: 1,
    kind: "domain",
    value: "clear.example",
    label: "clear.example",
    notes: "",
    provenance: "collected",
    fields: [],
    source_ids: [],
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
  };
}

function studioFixture(): Dossier360View {
  return {
    case_id: "case-1",
    case_name: "Demo",
    effective_marking: "tlp:clear",
    identity: {
      id: "ent-1",
      kind: "domain",
      label: "clear.example",
      value: "clear.example",
      marking: "tlp:clear",
      provenance: "collected",
      provenance_badge: "COL",
      confidence: "high",
      aliases: [],
      tags: [],
      external_ids: [],
      created_at: "2024-01-01T00:00:00Z",
      updated_at: "2024-01-01T00:00:00Z",
      in_degree: 0,
      out_degree: 1,
      total_degree: 1,
      reliability_posture: "single_source",
      nato_best_grade: "B2",
      nato_grade_breakdown: [{ grade: "B2", count: 1 }],
    },
    properties: [
      {
        key: "owner",
        has_conflict: true,
        canonical_value: "Example Corp",
        active: [
          {
            id: "a1",
            key: "owner",
            value: "Example Corp",
            provenance: "collected",
            provenance_badge: "COL",
            confidence: "high",
            asserted_at: "2024-01-01T00:00:00Z",
            is_active: true,
            evidence_refs: ["S-1"],
          },
        ],
        historical: [],
      },
    ],
    relationships: [
      {
        predicate: "resolves_to",
        direction: "outgoing",
        links: [
          {
            id: "rel-1",
            predicate: "resolves_to",
            direction: "outgoing",
            neighbor: {
              id: "ent-2",
              kind: "ip",
              label: "192.0.2.10",
              value: "192.0.2.10",
              marking: "tlp:clear",
              provenance: "collected",
              provenance_badge: "COL",
            },
            confidence: "high",
            provenance: "collected",
            provenance_badge: "COL",
            created_at: "2024-01-01T00:00:00Z",
          },
        ],
      },
    ],
    evidence: [
      {
        id: "src-1",
        kind: "source",
        reference: "S-1",
        title: "DNS lookup",
        source: "dns",
        collector: "dns",
        provenance: "collected",
        provenance_badge: "COL",
        nato_grade: "B2",
        collected_at: "2024-01-01T00:00:00Z",
        excerpt: "A 192.0.2.10",
      },
    ],
    cross_case: [
      {
        investigation_id: "case-2",
        investigation_name: "Other",
        investigation_marking: "tlp:green",
        entity_id: "ent-9",
        kind: "domain",
        label: "clear.example",
        value: "clear.example",
        match_reason: "normalized_label_kind",
      },
    ],
    hypotheses: [],
    alerts: [],
    merges: [],
    citation: { token: "[[entity:ent-1]]", evidence_block: "[[entity:ent-1]]" },
    visible_entities: [],
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

describe("Dossier360Studio", () => {
  it("loads the selected entity dossier and pivots to a neighbor", async () => {
    const user = userEvent.setup();
    const getDossier360 = vi.fn().mockResolvedValue(studioFixture());
    const onSelectEntity = vi.fn();
    render(
      <Dossier360Studio
        client={{ getDossier360 } as unknown as ApiClient}
        caseId="case-1"
        entities={[entityFixture()]}
        selectedEntityId="ent-1"
        onSelectEntity={onSelectEntity}
        onOpenInGraph={vi.fn()}
        onOpenLineage={vi.fn()}
        onFindPaths={vi.fn()}
        onOpenCompare={vi.fn()}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("dossier360-reliability")).toHaveTextContent("single_source");
    });
    expect(screen.getByTestId("dossier360-reliability-warning")).toBeInTheDocument();
    expect(screen.getByTestId("dossier360-conflict-owner")).toHaveTextContent("Conflict");
    await user.click(screen.getByTestId("dossier360-tab-relationships"));
    await user.click(screen.getByTestId("dossier360-pivot-ent-2"));
    expect(onSelectEntity).toHaveBeenCalledWith("ent-2");
    await user.click(screen.getByTestId("dossier360-tab-context"));
    expect(screen.getByTestId("dossier360-cross-ent-9")).toHaveTextContent("Other");
    expect(getDossier360).toHaveBeenCalled();
  });
});
