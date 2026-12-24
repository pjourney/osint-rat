/** Pure helpers for the Graph Structural Analytics Studio. */

import type {
  ArticulationPoint,
  BridgeEdge,
  BridgesReport,
  CentralityReport,
  CommunityReport,
  CommunityView,
  CycleMatchView,
  CyclesReport,
  EntityCentralityView,
  GraphPath,
  Marking,
  MotifsReport,
  SharedPivotMotifView,
  ShortestPathsReport,
  StarMotifView,
  TriangleMotifView,
} from "../../api/types";

export type AnalyticsPanel = "players" | "paths" | "communities";

export type CentralityMetric = "pagerank" | "betweenness" | "degree" | "core_number";

export type MotifKind = "triangle" | "star" | "shared_pivot" | "cycle";

export type AnalyticsUiState = {
  panel: AnalyticsPanel;
  metric: CentralityMetric;
  maxMarking: Marking;
  pathFromId: string;
  pathToId: string;
  pathDirected: boolean;
  selectedCommunityId: number | null;
};

export type RankedKeyPlayer = {
  entity: EntityCentralityView;
  rank: number;
  metricValue: number;
  barPercent: number;
  isArticulation: boolean;
  bridgeCount: number;
};

export type CommunitySummary = {
  community: CommunityView;
  memberCount: number;
  kindBreakdown: Array<{ kind: string; count: number }>;
  topHub: { entityId: string; label: string; reference: string } | null;
  entityIds: string[];
};

export type MotifEntry = {
  key: string;
  kind: MotifKind;
  title: string;
  subtitle: string;
  entityIds: string[];
};

export type AnalyticsTelemetry = {
  nodeCount: number;
  edgeCount: number;
  topKeyPlayer: string;
  communityCount: number;
  bridgeCount: number;
  articulationCount: number;
  motifCount: number;
  activeCeiling: Marking;
};

export const ANALYTICS_PANEL_OPTIONS: Array<{ value: AnalyticsPanel; label: string }> = [
  { value: "players", label: "Key Players" },
  { value: "paths", label: "Paths & Bridges" },
  { value: "communities", label: "Communities & Motifs" },
];

export const CENTRALITY_METRIC_OPTIONS: Array<{ value: CentralityMetric; label: string }> = [
  { value: "pagerank", label: "PageRank" },
  { value: "betweenness", label: "Betweenness" },
  { value: "degree", label: "Degree" },
  { value: "core_number", label: "K-Core" },
];

export const MARKING_CEILING_OPTIONS: Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];

export function createInitialAnalyticsUiState(
  maxMarking: Marking = "tlp:clear",
): AnalyticsUiState {
  const ceiling = maxMarking === "unmarked" ? "tlp:clear" : maxMarking;
  return {
    panel: "players",
    metric: "pagerank",
    maxMarking: ceiling,
    pathFromId: "",
    pathToId: "",
    pathDirected: false,
    selectedCommunityId: null,
  };
}

export function setAnalyticsPanel(
  state: AnalyticsUiState,
  panel: AnalyticsPanel,
): AnalyticsUiState {
  return { ...state, panel };
}

export function setAnalyticsMetric(
  state: AnalyticsUiState,
  metric: CentralityMetric,
): AnalyticsUiState {
  return { ...state, metric };
}

export function setAnalyticsMaxMarking(
  state: AnalyticsUiState,
  maxMarking: Marking,
): AnalyticsUiState {
  return { ...state, maxMarking, selectedCommunityId: null };
}

export function setAnalyticsPathFrom(
  state: AnalyticsUiState,
  pathFromId: string,
): AnalyticsUiState {
  return { ...state, pathFromId };
}

export function setAnalyticsPathTo(state: AnalyticsUiState, pathToId: string): AnalyticsUiState {
  return { ...state, pathToId };
}

export function setAnalyticsPathDirected(
  state: AnalyticsUiState,
  pathDirected: boolean,
): AnalyticsUiState {
  return { ...state, pathDirected };
}

export function selectAnalyticsCommunity(
  state: AnalyticsUiState,
  communityId: number | null,
): AnalyticsUiState {
  if (state.selectedCommunityId === communityId) {
    return { ...state, selectedCommunityId: null };
  }
  return { ...state, selectedCommunityId: communityId };
}

export function metricValueForEntity(
  entity: EntityCentralityView,
  metric: CentralityMetric,
): number {
  switch (metric) {
    case "pagerank":
      return Number.isFinite(entity.pagerank) ? entity.pagerank : 0;
    case "betweenness":
      return Number.isFinite(entity.betweenness) ? entity.betweenness : 0;
    case "degree":
      return Number.isFinite(entity.degree) ? entity.degree : 0;
    case "core_number":
      return Number.isFinite(entity.core_number) ? entity.core_number : 0;
  }
}

export function formatMetricValue(value: number, metric: CentralityMetric): string {
  if (!Number.isFinite(value)) {
    return "—";
  }
  if (metric === "degree" || metric === "core_number") {
    return String(Math.round(value));
  }
  if (value === 0) {
    return "0";
  }
  if (value >= 1) {
    return value.toFixed(3);
  }
  return value.toFixed(4);
}

/**
 * Rank key players by the chosen centrality metric (desc), then entity_id asc.
 * Bar widths are normalized to 0..100 against the top score in the ranked list.
 */
export function rankKeyPlayers(
  report: CentralityReport | null,
  metric: CentralityMetric,
  bridges: BridgesReport | null = null,
): RankedKeyPlayer[] {
  const entities = report?.entities ?? [];
  const articulationIds = new Set(
    (bridges?.articulation_points ?? []).map((point) => point.entity_id),
  );
  const bridgeCounts = new Map<string, number>();
  for (const bridge of bridges?.bridges ?? []) {
    bridgeCounts.set(bridge.from_id, (bridgeCounts.get(bridge.from_id) ?? 0) + 1);
    bridgeCounts.set(bridge.to_id, (bridgeCounts.get(bridge.to_id) ?? 0) + 1);
  }
  const ranked = [...entities].sort((left, right) => {
    const leftValue = metricValueForEntity(left, metric);
    const rightValue = metricValueForEntity(right, metric);
    if (rightValue !== leftValue) {
      return rightValue - leftValue;
    }
    if (left.entity_id < right.entity_id) {
      return -1;
    }
    if (left.entity_id > right.entity_id) {
      return 1;
    }
    return 0;
  });
  const maxValue = ranked.reduce((max, entity) => {
    const value = metricValueForEntity(entity, metric);
    return value > max ? value : max;
  }, 0);
  return ranked.map((entity, index) => {
    const metricValue = metricValueForEntity(entity, metric);
    return {
      entity,
      rank: index + 1,
      metricValue,
      barPercent: maxValue <= 0 ? 0 : Math.round((metricValue / maxValue) * 100),
      isArticulation: articulationIds.has(entity.entity_id),
      bridgeCount: bridgeCounts.get(entity.entity_id) ?? 0,
    };
  });
}

export function entityDisplayLabel(entity: {
  label?: string;
  value?: string;
  reference?: string;
  entity_id: string;
}): string {
  const label = entity.label?.trim();
  if (label) {
    return label;
  }
  const value = entity.value?.trim();
  if (value) {
    return value;
  }
  if (entity.reference) {
    return entity.reference;
  }
  return entity.entity_id.slice(0, 8);
}

/** Community member counts, kind breakdown, and top hub (first member by reference). */
export function summarizeCommunities(
  report: CommunityReport | null,
): CommunitySummary[] {
  const communities = report?.communities ?? [];
  const summaries = communities.map((community) => {
    const kindCounts = new Map<string, number>();
    for (const member of community.members) {
      const kind = member.kind || "unknown";
      kindCounts.set(kind, (kindCounts.get(kind) ?? 0) + 1);
    }
    const kindBreakdown = [...kindCounts.entries()]
      .map(([kind, count]) => ({ kind, count }))
      .sort((left, right) => {
        if (right.count !== left.count) {
          return right.count - left.count;
        }
        if (left.kind < right.kind) {
          return -1;
        }
        if (left.kind > right.kind) {
          return 1;
        }
        return 0;
      });
    const hub = [...community.members].sort((left, right) => {
      if (left.reference < right.reference) {
        return -1;
      }
      if (left.reference > right.reference) {
        return 1;
      }
      return left.entity_id < right.entity_id ? -1 : left.entity_id > right.entity_id ? 1 : 0;
    })[0];
    return {
      community,
      memberCount: community.members.length,
      kindBreakdown,
      topHub: hub
        ? {
            entityId: hub.entity_id,
            label: entityDisplayLabel(hub),
            reference: hub.reference,
          }
        : null,
      entityIds: community.members.map((member) => member.entity_id),
    };
  });
  summaries.sort((left, right) => {
    if (right.memberCount !== left.memberCount) {
      return right.memberCount - left.memberCount;
    }
    return left.community.id - right.community.id;
  });
  return summaries;
}

export function pathEntityIds(path: GraphPath | null | undefined): string[] {
  if (!path) {
    return [];
  }
  return dedupePreserveOrder(path.entity_ids);
}

export function pathEntityIdsFromReport(
  report: ShortestPathsReport | null,
  pathIndex = 0,
): string[] {
  const path = report?.paths[pathIndex];
  return pathEntityIds(path);
}

export function bridgeEntityIds(bridge: BridgeEdge): string[] {
  return dedupePreserveOrder([bridge.from_id, bridge.to_id]);
}

export function articulationEntityIds(points: ArticulationPoint[]): string[] {
  return dedupePreserveOrder(points.map((point) => point.entity_id));
}

export function communityEntityIds(summary: CommunitySummary): string[] {
  return dedupePreserveOrder(summary.entityIds);
}

export function triangleEntityIds(triangle: TriangleMotifView): string[] {
  return dedupePreserveOrder([...(triangle.entity_ids ?? [])]);
}

export function starEntityIds(star: StarMotifView): string[] {
  return dedupePreserveOrder([star.hub.entity_id, ...(star.spoke_ids ?? [])]);
}

export function sharedPivotEntityIds(pivot: SharedPivotMotifView): string[] {
  return dedupePreserveOrder([
    pivot.left.entity_id,
    pivot.right.entity_id,
    ...(pivot.shared_pivot_ids ?? []),
  ]);
}

export function cycleEntityIds(cycle: CycleMatchView): string[] {
  return dedupePreserveOrder(cycle.entity_ids ?? []);
}

/** Flatten motifs + cycles into a deterministic display list. */
export function collectMotifEntries(
  motifs: MotifsReport | null,
  cycles: CyclesReport | null,
): MotifEntry[] {
  const entries: MotifEntry[] = [];
  for (const [index, triangle] of (motifs?.triangles ?? []).entries()) {
    const entityIds = triangleEntityIds(triangle);
    entries.push({
      key: `triangle-${index}-${entityIds.join("-")}`,
      kind: "triangle",
      title: `Triangle ${index + 1}`,
      subtitle: (triangle.relationship_kinds ?? []).join(" · ") || "3-cycle motif",
      entityIds,
    });
  }
  for (const [index, star] of (motifs?.stars ?? []).entries()) {
    const entityIds = starEntityIds(star);
    entries.push({
      key: `star-${index}-${star.hub.entity_id}`,
      kind: "star",
      title: `Star · ${entityDisplayLabel(star.hub)}`,
      subtitle: `degree ${star.degree} · ${star.spokes.length} spokes listed`,
      entityIds,
    });
  }
  for (const [index, pivot] of (motifs?.shared_pivots ?? []).entries()) {
    const entityIds = sharedPivotEntityIds(pivot);
    entries.push({
      key: `pivot-${index}-${pivot.left.entity_id}-${pivot.right.entity_id}`,
      kind: "shared_pivot",
      title: `${entityDisplayLabel(pivot.left)} ↔ ${entityDisplayLabel(pivot.right)}`,
      subtitle: `${pivot.shared_pivot_count} shared pivots`,
      entityIds,
    });
  }
  for (const [index, cycle] of (cycles?.cycles ?? []).entries()) {
    const entityIds = cycleEntityIds(cycle);
    entries.push({
      key: `cycle-${index}-${entityIds.join("-")}`,
      kind: "cycle",
      title: `Cycle length ${cycle.length}`,
      subtitle: cycle.directed ? "directed" : "undirected",
      entityIds,
    });
  }
  return entries;
}

export function computeAnalyticsTelemetry(input: {
  centrality: CentralityReport | null;
  communities: CommunityReport | null;
  bridges: BridgesReport | null;
  motifs: MotifsReport | null;
  cycles: CyclesReport | null;
  metric: CentralityMetric;
  maxMarking: Marking;
}): AnalyticsTelemetry {
  const ranked = rankKeyPlayers(input.centrality, input.metric, input.bridges);
  const top = ranked[0];
  const motifCount =
    (input.motifs?.triangles.length ?? 0) +
    (input.motifs?.stars.length ?? 0) +
    (input.motifs?.shared_pivots.length ?? 0) +
    (input.cycles?.cycles.length ?? 0);
  return {
    nodeCount: input.centrality?.entity_count ?? 0,
    edgeCount: input.centrality?.edge_count ?? 0,
    topKeyPlayer: top ? entityDisplayLabel(top.entity) : "—",
    communityCount: input.communities?.communities.length ?? 0,
    bridgeCount: input.bridges?.bridges.length ?? 0,
    articulationCount: input.bridges?.articulation_points.length ?? 0,
    motifCount,
    activeCeiling: input.maxMarking,
  };
}

export function motifKindLabel(kind: MotifKind): string {
  switch (kind) {
    case "triangle":
      return "Triangle";
    case "star":
      return "Star";
    case "shared_pivot":
      return "Shared pivot";
    case "cycle":
      return "Cycle";
  }
}

function dedupePreserveOrder(ids: string[]): string[] {
  const seen = new Set<string>();
  const result: string[] = [];
  for (const id of ids) {
    if (!id || seen.has(id)) {
      continue;
    }
    seen.add(id);
    result.push(id);
  }
  return result;
}
