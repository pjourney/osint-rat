import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { Entity, PathfindingView } from "../../api/types";
import { PathfindingStudio } from "./PathfindingStudio";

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

function viewFixture(): PathfindingView {
  const source = {
    id: "s",
    kind: "domain",
    label: "source.example",
    value: "source.example",
    marking: "tlp:clear" as const,
    provenance: "collected",
    provenance_badge: "COL",
  };
  const bridge = {
    id: "b",
    kind: "domain",
    label: "bridge.example",
    value: "bridge.example",
    marking: "tlp:clear" as const,
    provenance: "collected",
    provenance_badge: "COL",
  };
  const target = {
    id: "t",
    kind: "domain",
    label: "target.example",
    value: "target.example",
    marking: "tlp:clear" as const,
    provenance: "collected",
    provenance_badge: "COL",
  };
  return {
    case_id: "case-1",
    case_name: "Demo",
    effective_marking: "tlp:green",
    source,
    target,
    direction: "undirected",
    weight_mode: "hops",
    max_hops: 6,
    max_paths: 5,
    allowed_predicates: [],
    exclude_entity_ids: [],
    paths: [
      {
        rank: 1,
        hop_count: 2,
        total_weight: 2,
        min_confidence: "high",
        worst_provenance: "COL",
        has_ai_dependency: false,
        nodes: [source, bridge, target],
        edges: [
          {
            relationship_id: "r1",
            from_id: "s",
            to_id: "b",
            predicate: "resolves_to",
            confidence: "high",
            provenance: "collected",
            provenance_badge: "COL",
            reversed: false,
            weight: 1,
          },
          {
            relationship_id: "r2",
            from_id: "b",
            to_id: "t",
            predicate: "resolves_to",
            confidence: "high",
            provenance: "collected",
            provenance_badge: "COL",
            reversed: false,
            weight: 1,
          },
        ],
      },
    ],
    chokepoints: [
      {
        entity: bridge,
        path_count: 1,
        path_coverage_ratio: 1,
        is_mandatory_chokepoint: true,
      },
    ],
    min_edge_cut: 1,
    min_vertex_cut: 1,
    mandatory_cut_vertices: [bridge],
    visible_entities: [source, bridge, target],
    available_predicates: ["resolves_to"],
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

describe("PathfindingStudio", () => {
  it("analyzes selected endpoints and tests chokepoint removal", async () => {
    const user = userEvent.setup();
    const analyzePathfinding = vi.fn().mockResolvedValue(viewFixture());
    const onOpenDossier360 = vi.fn();
    render(
      <PathfindingStudio
        client={{ analyzePathfinding } as unknown as ApiClient}
        caseId="case-1"
        entities={[
          entityFixture("s", "source.example"),
          entityFixture("b", "bridge.example"),
          entityFixture("t", "target.example"),
        ]}
        selectedEntityId="s"
        pathSourceId="s"
        pathTargetId="t"
        onSelectEntity={vi.fn()}
        onOpenDossier360={onOpenDossier360}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("pathfinding-min-vertex-cut")).toHaveTextContent("1");
    });
    expect(screen.getByTestId("pathfinding-path-1")).toHaveTextContent("bridge.example");
    expect(screen.getByTestId("pathfinding-diagram")).toBeInTheDocument();
    await user.click(screen.getByTestId("pathfinding-test-removal-b"));
    await waitFor(() => {
      expect(analyzePathfinding).toHaveBeenCalledWith(
        "case-1",
        expect.objectContaining({ exclude_entity_ids: ["b"] }),
      );
    });
    expect(screen.getByTestId("pathfinding-exclude-b")).toHaveTextContent("exclude bridge.example");
    await user.click(screen.getByTestId("pathfinding-node-b"));
    expect(onOpenDossier360).toHaveBeenCalledWith("b");
  });
});
