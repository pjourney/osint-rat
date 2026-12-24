import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { CompareEntitiesView, Entity, Relationship } from "../../api/types";
import { CompareStudio } from "./CompareStudio";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>("../../api/client");
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

function entityFixture(id: string, label: string): Entity {
  return {
    id,
    investigation_id: "case-1",
    seq: 1,
    kind: "domain",
    value: label,
    label,
    notes: "",
    provenance: "collected",
    fields: [],
    source_ids: [],
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
  };
}

function viewFixture(): CompareEntitiesView {
  return {
    case_id: "case-1",
    case_name: "Demo",
    effective_marking: "tlp:green",
    entities: [
      {
        id: "a",
        kind: "domain",
        value: "left.example",
        label: "left.example",
        marking: "tlp:clear",
        provenance: "collected",
        provenance_badge: "COL",
        confidence: "high",
        in_degree: 0,
        out_degree: 2,
        evidence_count: 1,
        best_nato_grade: "B2",
        reliability_posture: "single_source",
        first_seen: "2024-01-01T00:00:00Z",
        last_seen: "2024-01-01T00:00:00Z",
        aliases: [],
        tags: ["infra"],
      },
      {
        id: "b",
        kind: "domain",
        value: "right.example",
        label: "right.example",
        marking: "tlp:clear",
        provenance: "collected",
        provenance_badge: "COL",
        confidence: "high",
        in_degree: 1,
        out_degree: 1,
        evidence_count: 1,
        reliability_posture: "single_source",
        first_seen: "2024-01-01T00:00:00Z",
        last_seen: "2024-01-01T00:00:00Z",
        aliases: [],
        tags: [],
      },
    ],
    pairwise: [
      {
        left_id: "a",
        right_id: "b",
        shared_neighbor_count: 1,
        neighbor_jaccard: 1,
        shared_evidence_count: 1,
        evidence_jaccard: 1,
        shared_property_value_count: 1,
        property_conflict_count: 1,
        direct_link_count: 1,
        direct_predicates: ["alias_of"],
        shortest_hop_distance: 1,
        composite_similarity: 0.82,
        verdict: "strong_overlap",
      },
    ],
    property_diffs: [
      {
        key: "owner",
        status: "identical",
        cells: [
          { entity_id: "a", values: [{ value: "Example Corp", provenance: "collected", provenance_badge: "COL" }] },
          { entity_id: "b", values: [{ value: "Example Corp", provenance: "collected", provenance_badge: "COL" }] },
        ],
      },
      {
        key: "registrar",
        status: "divergent",
        cells: [
          {
            entity_id: "a",
            values: [{ value: "Example Registrar", provenance: "collected", provenance_badge: "COL", nato_grade: "B2" }],
          },
          {
            entity_id: "b",
            values: [{ value: "Other Registrar", provenance: "external", provenance_badge: "EXT", nato_grade: "A1" }],
          },
        ],
      },
    ],
    shared_neighbors: [
      {
        entity: {
          id: "n",
          kind: "domain",
          label: "bridge.example",
          value: "bridge.example",
          marking: "tlp:clear",
          provenance: "collected",
          provenance_badge: "COL",
        },
        connected_entity_ids: ["a", "b"],
        predicates: ["resolves_to"],
      },
    ],
    shared_evidence: [
      {
        id: "s1",
        kind: "source",
        reference: "S-10",
        title: "dns lookup",
        provenance: "collected",
        provenance_badge: "COL",
        nato_grade: "B2",
        collected_at: "2024-01-01T00:00:00Z",
        connected_entity_ids: ["a", "b"],
      },
    ],
    direct_links: [],
    visible_entities: [
      {
        id: "a",
        kind: "domain",
        label: "left.example",
        value: "left.example",
        marking: "tlp:clear",
        provenance: "collected",
        provenance_badge: "COL",
      },
      {
        id: "b",
        kind: "domain",
        label: "right.example",
        value: "right.example",
        marking: "tlp:clear",
        provenance: "collected",
        provenance_badge: "COL",
      },
    ],
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

describe("CompareStudio", () => {
  it("compares two entities, filters diffs, and pivots to pathfinder and dossier", async () => {
    const user = userEvent.setup();
    const compareEntities = vi.fn().mockResolvedValue(viewFixture());
    const onOpenDossier360 = vi.fn();
    const onRunPathfinder = vi.fn();
    const relationships: Relationship[] = [
      {
        id: "r1",
        investigation_id: "case-1",
        seq: 1,
        from_id: "a",
        to_id: "n",
        kind: "resolves_to",
        provenance: "collected",
        confidence: "high",
        notes: "",
        source_ids: [],
        created_at: "2024-01-01T00:00:00Z",
      },
    ];
    render(
      <CompareStudio
        client={{ compareEntities } as unknown as ApiClient}
        caseId="case-1"
        caseMarking="tlp:green"
        entities={[entityFixture("a", "left.example"), entityFixture("b", "right.example")]}
        relationships={relationships}
        selectedEntityId="a"
        seedEntityIds={["a", "b"]}
        persistedEntityIds={["a", "b"]}
        onSelectEntity={() => undefined}
        onOpenDossier360={onOpenDossier360}
        onRunPathfinder={onRunPathfinder}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("compare-verdict-a-b")).toHaveTextContent("strong_overlap");
    });
    expect(compareEntities).toHaveBeenCalled();
    expect(screen.getByTestId("compare-diff-owner")).toHaveTextContent("identical");
    await user.click(screen.getByTestId("compare-filter-differences"));
    expect(screen.queryByTestId("compare-diff-owner")).not.toBeInTheDocument();
    expect(screen.getByTestId("compare-diff-registrar")).toHaveTextContent("divergent");
    await user.click(screen.getByTestId("compare-pathfinder-a-b"));
    expect(onRunPathfinder).toHaveBeenCalledWith("a", "b");
    await user.click(screen.getByTestId("compare-neighbor-n"));
    expect(onOpenDossier360).toHaveBeenCalledWith("n");
  });
});
