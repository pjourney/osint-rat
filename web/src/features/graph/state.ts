/** Pure helpers for path highlight, overlay filters, and ego-diff coloring. */

import type {
  BridgesReport,
  CentralityReport,
  CommunityReport,
  CycleMatchView,
  EgoDiffReport,
  PredictedLink,
  SharedPivotMotifView,
  StarMotifView,
  TriangleMotifView,
} from "../../api/types";

export type EgoDiffRole = "added" | "removed" | "retained" | "unknown";

export type HighlightSet = {
  nodeIds: Set<string>;
  edgeIds: Set<string>;
};

export type MotifHighlightItem =
  | { kind: "triangle"; item: TriangleMotifView }
  | { kind: "star"; item: StarMotifView }
  | { kind: "shared_pivot"; item: SharedPivotMotifView }
  | { kind: "cycle"; item: CycleMatchView };

export function emptyHighlight(): HighlightSet {
  return { nodeIds: new Set(), edgeIds: new Set() };
}

/** Highlight matched OQL entity ids on the Graph Workbench (nodes only). */
export function oqlMatchHighlight(entityIds: readonly string[]): HighlightSet {
  return {
    nodeIds: new Set(entityIds),
    edgeIds: new Set(),
  };
}

export function pathHighlight(
  paths: Array<{ entity_ids: string[]; steps: Array<{ relationship_id: string }> }>,
  pathIndex = 0,
): HighlightSet {
  const path = paths[pathIndex];
  if (!path) {
    return emptyHighlight();
  }
  return {
    nodeIds: new Set(path.entity_ids),
    edgeIds: new Set(path.steps.map((step) => step.relationship_id)),
  };
}

export function predicateChain(
  paths: Array<{
    hops: number;
    steps: Array<{ relationship_kind: string; reversed: boolean }>;
  }>,
  pathIndex = 0,
): string | null {
  const path = paths[pathIndex];
  if (!path) {
    return null;
  }
  if (path.hops === 0) {
    return "(zero-hop)";
  }
  return path.steps
    .map((step) => (step.reversed ? `←${step.relationship_kind}` : step.relationship_kind))
    .join(" → ");
}

export function motifHighlight(item: MotifHighlightItem): HighlightSet {
  switch (item.kind) {
    case "triangle":
      return {
        nodeIds: new Set(item.item.entity_ids),
        edgeIds: new Set(item.item.relationship_ids),
      };
    case "star":
      return {
        nodeIds: new Set([item.item.hub.entity_id, ...item.item.spoke_ids]),
        edgeIds: new Set(),
      };
    case "shared_pivot":
      return {
        nodeIds: new Set([
          item.item.left.entity_id,
          item.item.right.entity_id,
          ...item.item.shared_pivot_ids,
        ]),
        edgeIds: new Set(),
      };
    case "cycle":
      return {
        nodeIds: new Set(item.item.entity_ids),
        edgeIds: new Set(item.item.relationship_ids),
      };
  }
}

export function bridgeHighlight(report: BridgesReport | null): HighlightSet {
  if (!report) {
    return emptyHighlight();
  }
  return {
    nodeIds: new Set(report.articulation_points.map((point) => point.entity_id)),
    edgeIds: new Set(report.bridges.map((bridge) => bridge.relationship_id)),
  };
}

export function communityMembership(
  report: CommunityReport | null,
): Map<string, number> {
  const map = new Map<string, number>();
  if (!report) {
    return map;
  }
  for (const community of report.communities) {
    for (const member of community.members) {
      map.set(member.entity_id, community.id);
    }
  }
  return map;
}

export function centralityRankMap(
  report: CentralityReport | null,
): Map<string, { pagerank: number; betweenness: number; core_number: number; rank: number }> {
  const map = new Map<
    string,
    { pagerank: number; betweenness: number; core_number: number; rank: number }
  >();
  if (!report) {
    return map;
  }
  report.entities.forEach((entity, index) => {
    map.set(entity.entity_id, {
      pagerank: entity.pagerank,
      betweenness: entity.betweenness,
      core_number: entity.core_number,
      rank: index + 1,
    });
  });
  return map;
}

/** Scale factor for node radius from PageRank (1 = baseline). */
export function pagerankScale(
  pagerank: number | undefined,
  maxPagerank: number,
): number {
  if (pagerank === undefined || maxPagerank <= 0) {
    return 1;
  }
  const normalized = pagerank / maxPagerank;
  return 0.85 + normalized * 1.6;
}

export function egoDiffNodeRole(
  entityId: string,
  report: EgoDiffReport | null,
): EgoDiffRole {
  if (!report) {
    return "unknown";
  }
  if (report.added_entities.some((entity) => entity.entity_id === entityId)) {
    return "added";
  }
  if (report.removed_entities.some((entity) => entity.entity_id === entityId)) {
    return "removed";
  }
  return "retained";
}

export function egoDiffEdgeRole(
  relationshipId: string,
  report: EgoDiffReport | null,
): EgoDiffRole {
  if (!report) {
    return "unknown";
  }
  if (report.added_relationships.includes(relationshipId)) {
    return "added";
  }
  if (report.removed_relationships.includes(relationshipId)) {
    return "removed";
  }
  return "retained";
}

export function egoDiffSummary(report: EgoDiffReport | null): {
  added: number;
  removed: number;
  unchanged: number;
} {
  if (!report) {
    return { added: 0, removed: 0, unchanged: 0 };
  }
  return {
    added: report.counts.added_entities + report.counts.added_relationships,
    removed: report.counts.removed_entities + report.counts.removed_relationships,
    unchanged: report.counts.retained_entities + report.counts.retained_relationships,
  };
}

export type OverlayFlags = {
  centrality: boolean;
  communities: boolean;
  bridges: boolean;
  motifs: boolean;
  suggestedLinks: boolean;
};

export function toggleOverlay(flags: OverlayFlags, key: keyof OverlayFlags): OverlayFlags {
  return { ...flags, [key]: !flags[key] };
}

/** Highlight endpoints plus shared neighbors for a suggested missing edge. */
export function suggestedLinkHighlight(lead: PredictedLink | null): HighlightSet {
  if (!lead) {
    return emptyHighlight();
  }
  return {
    nodeIds: new Set([lead.from_id, lead.to_id, ...lead.shared_neighbor_ids]),
    edgeIds: new Set(),
  };
}
