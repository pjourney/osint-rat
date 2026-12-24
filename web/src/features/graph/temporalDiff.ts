/** Pure helpers for Graph Workbench time-travel anchors and as-of/diff overlays. */

import type {
  Entity,
  GraphAsOfView,
  GraphTemporalDiffView,
  Relationship,
} from "../../api/types";

export type TemporalDeltaStatus = "live" | "added" | "removed" | "unchanged";

export type TemporalWorkbenchMode = "live" | "as-of" | "diff";

export type TemporalGraphNode = {
  entity: Entity;
  status: TemporalDeltaStatus;
};

export type TemporalGraphEdge = {
  relationship: Relationship;
  status: TemporalDeltaStatus;
};

export type TemporalDeltaSummary = {
  addedNodes: number;
  removedNodes: number;
  unchangedNodes: number;
  addedEdges: number;
  removedEdges: number;
  unchangedEdges: number;
};

export type TimelineAnchorInput = {
  entities?: Array<{
    created_at?: string | null;
    updated_at?: string | null;
  }>;
  relationships?: Array<{
    created_at?: string | null;
    valid_from?: string | null;
    valid_to?: string | null;
  }>;
  events?: Array<{
    created_at?: string | null;
    started_at?: string | null;
    ended_at?: string | null;
  }>;
};

const ISO_TIMESTAMP =
  /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:\d{2})$/;

/** Collects deterministic, sorted RFC3339 timeline anchors for scrubber ticks. */
export function extractTimelineAnchors(input: TimelineAnchorInput): string[] {
  const stamps = new Set<string>();
  for (const entity of input.entities ?? []) {
    pushAnchor(stamps, entity.created_at);
    pushAnchor(stamps, entity.updated_at);
  }
  for (const relationship of input.relationships ?? []) {
    pushAnchor(stamps, relationship.created_at);
    pushAnchor(stamps, relationship.valid_from);
    pushAnchor(stamps, relationship.valid_to);
  }
  for (const event of input.events ?? []) {
    pushAnchor(stamps, event.created_at);
    pushAnchor(stamps, event.started_at);
    pushAnchor(stamps, event.ended_at);
  }
  return Array.from(stamps).sort((left, right) => left.localeCompare(right));
}

function pushAnchor(target: Set<string>, raw: string | null | undefined): void {
  if (!raw) {
    return;
  }
  const trimmed = raw.trim();
  if (!ISO_TIMESTAMP.test(trimmed)) {
    return;
  }
  target.add(trimmed);
}

/** Formats compact delta summary for the Time Travel pill. */
export function formatTemporalDeltaPill(summary: TemporalDeltaSummary): string {
  return `+${summary.addedNodes} / −${summary.removedNodes} nodes · +${summary.addedEdges} / −${summary.removedEdges} edges`;
}

/** Counts delta statuses for the Workbench summary pill. */
export function computeTemporalDeltaSummary(
  nodes: TemporalGraphNode[],
  edges: TemporalGraphEdge[],
): TemporalDeltaSummary {
  return {
    addedNodes: countStatus(nodes, "added"),
    removedNodes: countStatus(nodes, "removed"),
    unchangedNodes: countStatus(nodes, "unchanged") + countStatus(nodes, "live"),
    addedEdges: countStatus(edges, "added"),
    removedEdges: countStatus(edges, "removed"),
    unchangedEdges: countStatus(edges, "unchanged") + countStatus(edges, "live"),
  };
}

function countStatus(
  items: Array<{ status: TemporalDeltaStatus }>,
  status: TemporalDeltaStatus,
): number {
  let total = 0;
  for (const item of items) {
    if (item.status === status) {
      total += 1;
    }
  }
  return total;
}

type MergeArgs = {
  mode: TemporalWorkbenchMode;
  liveEntities: Entity[];
  liveRelationships: Relationship[];
  asOf?: GraphAsOfView | null;
  diff?: GraphTemporalDiffView | null;
};

/**
 * Merges live / as-of / diff payloads into renderable nodes & edges with delta status.
 * Diff mode unions from/to snapshots so removed elements remain drawable as rose overlays.
 */
export function mergeTemporalGraph(args: MergeArgs): {
  nodes: TemporalGraphNode[];
  edges: TemporalGraphEdge[];
  summary: TemporalDeltaSummary;
} {
  if (args.mode === "live") {
    const nodes = sortedNodes(
      args.liveEntities.map((entity) => ({ entity, status: "live" as const })),
    );
    const edges = sortedEdges(
      args.liveRelationships.map((relationship) => ({
        relationship,
        status: "live" as const,
      })),
    );
    return { nodes, edges, summary: computeTemporalDeltaSummary(nodes, edges) };
  }

  if (args.mode === "as-of") {
    const snapshot = args.asOf;
    const entities = snapshot?.entities ?? [];
    const relationships = snapshot?.relationships ?? [];
    const nodes = sortedNodes(
      entities.map((entity) => ({ entity, status: "unchanged" as const })),
    );
    const edges = sortedEdges(
      relationships.map((relationship) => ({
        relationship,
        status: "unchanged" as const,
      })),
    );
    return { nodes, edges, summary: computeTemporalDeltaSummary(nodes, edges) };
  }

  const diff = args.diff;
  if (!diff) {
    const nodes = sortedNodes(
      args.liveEntities.map((entity) => ({ entity, status: "live" as const })),
    );
    const edges = sortedEdges(
      args.liveRelationships.map((relationship) => ({
        relationship,
        status: "live" as const,
      })),
    );
    return { nodes, edges, summary: computeTemporalDeltaSummary(nodes, edges) };
  }

  const addedEntities = new Set(diff.added_entities);
  const removedEntities = new Set(diff.removed_entities);
  const addedRelationships = new Set(diff.added_relationships);
  const removedRelationships = new Set(diff.removed_relationships);
  const entityById = new Map<string, Entity>();
  for (const entity of diff.from_snapshot.entities) {
    entityById.set(entity.id, entity);
  }
  for (const entity of diff.to_snapshot.entities) {
    entityById.set(entity.id, entity);
  }
  const relationshipById = new Map<string, Relationship>();
  for (const relationship of diff.from_snapshot.relationships) {
    relationshipById.set(relationship.id, relationship);
  }
  for (const relationship of diff.to_snapshot.relationships) {
    relationshipById.set(relationship.id, relationship);
  }

  const nodes: TemporalGraphNode[] = [];
  for (const entity of entityById.values()) {
    let status: TemporalDeltaStatus = "unchanged";
    if (addedEntities.has(entity.id)) {
      status = "added";
    } else if (removedEntities.has(entity.id)) {
      status = "removed";
    }
    nodes.push({ entity, status });
  }

  const edges: TemporalGraphEdge[] = [];
  for (const relationship of relationshipById.values()) {
    let status: TemporalDeltaStatus = "unchanged";
    if (addedRelationships.has(relationship.id)) {
      status = "added";
    } else if (removedRelationships.has(relationship.id)) {
      status = "removed";
    }
    edges.push({ relationship, status });
  }

  const sortedNodeList = sortedNodes(nodes);
  const sortedEdgeList = sortedEdges(edges);
  return {
    nodes: sortedNodeList,
    edges: sortedEdgeList,
    summary: {
      addedNodes: diff.added_entities.length,
      removedNodes: diff.removed_entities.length,
      unchangedNodes: diff.unchanged_entities,
      addedEdges: diff.added_relationships.length,
      removedEdges: diff.removed_relationships.length,
      unchangedEdges: diff.unchanged_relationships,
    },
  };
}

function sortedNodes(nodes: TemporalGraphNode[]): TemporalGraphNode[] {
  return [...nodes].sort((left, right) => {
    const byId = left.entity.id.localeCompare(right.entity.id);
    if (byId !== 0) {
      return byId;
    }
    return left.entity.seq - right.entity.seq;
  });
}

function sortedEdges(edges: TemporalGraphEdge[]): TemporalGraphEdge[] {
  return [...edges].sort((left, right) => {
    const byId = left.relationship.id.localeCompare(right.relationship.id);
    if (byId !== 0) {
      return byId;
    }
    return left.relationship.seq - right.relationship.seq;
  });
}

export function temporalNodeRole(
  entityId: string,
  nodes: TemporalGraphNode[],
): TemporalDeltaStatus {
  const match = nodes.find((node) => node.entity.id === entityId);
  return match?.status ?? "live";
}

export function temporalEdgeRole(
  relationshipId: string,
  edges: TemporalGraphEdge[],
): TemporalDeltaStatus {
  const match = edges.find((edge) => edge.relationship.id === relationshipId);
  return match?.status ?? "live";
}
