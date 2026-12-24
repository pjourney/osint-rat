import { describe, expect, it, vi } from "vitest";
import type { PathfindingView } from "../../api/types";
import {
  buildLayeredPathDiagram,
  edgeBadgeAnchor,
  clampPathfindingHops,
  clampPathfindingPaths,
  createInitialPathfindingState,
  formatPathfindingCsv,
  formatPathfindingMarkdown,
  pathfindingEntityLabel,
  pathfindingExportFilename,
  swapPathfindingEndpoints,
  toPathfindingSpec,
  toggleListValue,
  truncatePathfindingLabel,
} from "./pathfindingState";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>("../../api/client");
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

function viewFixture(): PathfindingView {
  return {
    case_id: "case-1",
    case_name: "Demo",
    effective_marking: "tlp:green",
    source: {
      id: "s",
      kind: "domain",
      label: "source.example",
      value: "source.example",
      marking: "tlp:clear",
      provenance: "collected",
      provenance_badge: "COL",
    },
    target: {
      id: "t",
      kind: "domain",
      label: "target.example",
      value: "target.example",
      marking: "tlp:clear",
      provenance: "collected",
      provenance_badge: "COL",
    },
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
        nodes: [
          {
            id: "s",
            kind: "domain",
            label: "source.example",
            value: "source.example",
            marking: "tlp:clear",
            provenance: "collected",
            provenance_badge: "COL",
          },
          {
            id: "b",
            kind: "domain",
            label: "bridge.example",
            value: "bridge.example",
            marking: "tlp:clear",
            provenance: "collected",
            provenance_badge: "COL",
          },
          {
            id: "t",
            kind: "domain",
            label: "target.example",
            value: "target.example",
            marking: "tlp:clear",
            provenance: "collected",
            provenance_badge: "COL",
          },
        ],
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
            provenance: "agent",
            provenance_badge: "AI",
            reversed: false,
            weight: 1,
          },
        ],
      },
    ],
    chokepoints: [
      {
        entity: {
          id: "b",
          kind: "domain",
          label: "bridge.example",
          value: "bridge.example",
          marking: "tlp:clear",
          provenance: "collected",
          provenance_badge: "COL",
        },
        path_count: 1,
        path_coverage_ratio: 1,
        is_mandatory_chokepoint: true,
      },
    ],
    min_edge_cut: 1,
    min_vertex_cut: 1,
    mandatory_cut_vertices: [
      {
        id: "b",
        kind: "domain",
        label: "bridge.example",
        value: "bridge.example",
        marking: "tlp:clear",
        provenance: "collected",
        provenance_badge: "COL",
      },
    ],
    visible_entities: [],
    available_predicates: ["resolves_to"],
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

describe("pathfindingState", () => {
  it("clamps hops and path counts and swaps endpoints", () => {
    expect(clampPathfindingHops(0)).toBe(1);
    expect(clampPathfindingHops(99)).toBe(10);
    expect(clampPathfindingPaths(0)).toBe(1);
    expect(clampPathfindingPaths(99)).toBe(12);
    const swapped = swapPathfindingEndpoints(createInitialPathfindingState("s", "t"));
    expect(swapped.sourceEntityId).toBe("t");
    expect(swapped.targetEntityId).toBe("s");
    expect(toggleListValue(["a"], "b")).toEqual(["a", "b"]);
  });

  it("builds a TLP-aware spec and layered diagram", () => {
    const spec = toPathfindingSpec(createInitialPathfindingState("s", "t"), {
      markingCeiling: "tlp:green",
      asOf: "2024-01-01T00:00:00Z",
    });
    expect(spec?.marking_ceiling).toBe("tlp:green");
    expect(spec?.as_of).toBe("2024-01-01T00:00:00Z");
    const diagram = buildLayeredPathDiagram(viewFixture());
    expect(diagram.nodes.map((node) => node.id)).toEqual(["s", "b", "t"]);
    expect(diagram.nodes.find((node) => node.id === "b")?.mandatory).toBe(true);
    expect(diagram.edges.some((edge) => edge.aiDependent)).toBe(true);
    expect(edgeBadgeAnchor({ x: 0, y: 0 }, { x: 40, y: 0 })).toBeNull();
    const anchor = edgeBadgeAnchor({ x: 0, y: 0 }, { x: 200, y: 0 });
    expect(anchor?.x).toBeCloseTo(76);
    expect(anchor?.y).toBeCloseTo(18);
  });

  it("exports deterministic JSON-adjacent CSV and Markdown briefs", () => {
    const view = viewFixture();
    expect(formatPathfindingCsv(view)).toContain("s|b|t");
    expect(formatPathfindingMarkdown(view)).toContain("Min vertex cut: 1");
    expect(pathfindingExportFilename("case/1", "s:1", "t:1", "md")).toBe("pathfinding-case_1-s_1-t_1.md");
  });

  it("resolves exclude-chip labels and truncates long diagram labels", () => {
    const view = viewFixture();
    expect(pathfindingEntityLabel("b", view, [])).toBe("bridge.example");
    expect(truncatePathfindingLabel("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")).toBe(
      "aaaaaaaaaaaaaaaaaaaaa…",
    );
  });
});
