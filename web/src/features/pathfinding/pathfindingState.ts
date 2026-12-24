/** Pure helpers for Pathfinding & Chokepoint Studio. No network or storage. */

import { triggerBlobDownload } from "../../api/client";
import type {
  PathDirection,
  PathWeightMode,
  PathfindingEntity,
  PathfindingPath,
  PathfindingSpec,
  PathfindingView,
} from "../../api/types";

export const DEFAULT_PATHFINDING_MAX_HOPS = 6;
export const DEFAULT_PATHFINDING_MAX_PATHS = 5;
export const MIN_PATHFINDING_MAX_HOPS = 1;
export const MAX_PATHFINDING_MAX_HOPS = 10;
export const MIN_PATHFINDING_MAX_PATHS = 1;
export const MAX_PATHFINDING_MAX_PATHS = 12;

export type PathfindingUiState = {
  sourceEntityId: string | null;
  targetEntityId: string | null;
  direction: PathDirection;
  weightMode: PathWeightMode;
  maxHops: number;
  maxPaths: number;
  allowedPredicates: string[];
  excludeEntityIds: string[];
};

export type PathfindingSelectorOption = {
  id: string;
  label: string;
};

export type LayeredPathNode = {
  id: string;
  label: string;
  layer: number;
  row: number;
  mandatory: boolean;
};

export type LayeredPathEdge = {
  id: string;
  fromId: string;
  toId: string;
  predicate: string;
  provenanceBadge: string;
  aiDependent: boolean;
};

export type LayeredPathDiagram = {
  nodes: LayeredPathNode[];
  edges: LayeredPathEdge[];
  width: number;
  height: number;
};

export function createInitialPathfindingState(
  sourceEntityId: string | null,
  targetEntityId: string | null,
): PathfindingUiState {
  return {
    sourceEntityId,
    targetEntityId,
    direction: "undirected",
    weightMode: "hops",
    maxHops: DEFAULT_PATHFINDING_MAX_HOPS,
    maxPaths: DEFAULT_PATHFINDING_MAX_PATHS,
    allowedPredicates: [],
    excludeEntityIds: [],
  };
}

export function patchPathfindingState(
  current: PathfindingUiState,
  partial: Partial<PathfindingUiState>,
): PathfindingUiState {
  return { ...current, ...partial };
}

export function clampPathfindingHops(value: number): number {
  if (!Number.isFinite(value)) {
    return DEFAULT_PATHFINDING_MAX_HOPS;
  }
  return Math.min(MAX_PATHFINDING_MAX_HOPS, Math.max(MIN_PATHFINDING_MAX_HOPS, Math.round(value)));
}

export function clampPathfindingPaths(value: number): number {
  if (!Number.isFinite(value)) {
    return DEFAULT_PATHFINDING_MAX_PATHS;
  }
  return Math.min(MAX_PATHFINDING_MAX_PATHS, Math.max(MIN_PATHFINDING_MAX_PATHS, Math.round(value)));
}

export function swapPathfindingEndpoints(state: PathfindingUiState): PathfindingUiState {
  return {
    ...state,
    sourceEntityId: state.targetEntityId,
    targetEntityId: state.sourceEntityId,
  };
}

export function toggleListValue(values: readonly string[], value: string): string[] {
  if (values.includes(value)) {
    return values.filter((item) => item !== value);
  }
  return [...values, value].sort();
}

export const PATHFINDING_LABEL_MAX_CHARS = 22;

export function truncatePathfindingLabel(label: string, maxChars = PATHFINDING_LABEL_MAX_CHARS): string {
  const trimmed = label.trim();
  if (trimmed.length <= maxChars) {
    return trimmed;
  }
  return `${trimmed.slice(0, Math.max(1, maxChars - 1))}…`;
}

export function pathfindingEntityLabel(
  entityId: string,
  view: PathfindingView | null,
  entities: ReadonlyArray<{ id: string; label: string; value: string }>,
): string {
  const fromView = [
    view?.source,
    view?.target,
    ...(view?.visible_entities ?? []),
    ...(view?.mandatory_cut_vertices ?? []),
    ...(view?.chokepoints.map((row) => row.entity) ?? []),
    ...(view?.paths.flatMap((path) => path.nodes) ?? []),
  ].find((entity) => entity?.id === entityId);
  if (fromView) {
    return fromView.label.trim() || fromView.value.trim() || entityId;
  }
  const fromCase = entities.find((entity) => entity.id === entityId);
  if (fromCase) {
    return fromCase.label.trim() || fromCase.value.trim() || entityId;
  }
  return entityId;
}

export function pathfindingSelectorOptions(
  entities: ReadonlyArray<{ id: string; label: string; value: string; kind: string | { other: string } }>,
  visible: readonly PathfindingEntity[] | null,
): PathfindingSelectorOption[] {
  const source = visible && visible.length > 0 ? visible : entities;
  return source
    .map((entity) => {
      const kind = typeof entity.kind === "string" ? entity.kind : entity.kind.other;
      const name = entity.label.trim() || entity.value.trim() || entity.id;
      return { id: entity.id, label: `${name} · ${kind}` };
    })
    .sort((left, right) => left.label.localeCompare(right.label) || left.id.localeCompare(right.id));
}

export function toPathfindingSpec(
  state: PathfindingUiState,
  options: { markingCeiling?: PathfindingSpec["marking_ceiling"]; asOf?: string; knownAt?: string },
): PathfindingSpec | null {
  if (!state.sourceEntityId || !state.targetEntityId) {
    return null;
  }
  const spec: PathfindingSpec = {
    source_entity_id: state.sourceEntityId,
    target_entity_id: state.targetEntityId,
    max_hops: clampPathfindingHops(state.maxHops),
    max_paths: clampPathfindingPaths(state.maxPaths),
    direction: state.direction,
    weight_mode: state.weightMode,
  };
  if (state.allowedPredicates.length > 0) {
    spec.allowed_predicates = [...state.allowedPredicates];
  }
  if (state.excludeEntityIds.length > 0) {
    spec.exclude_entity_ids = [...state.excludeEntityIds];
  }
  if (options.markingCeiling) {
    spec.marking_ceiling = options.markingCeiling;
  }
  if (options.asOf) {
    spec.as_of = options.asOf;
  }
  if (options.knownAt) {
    spec.known_at = options.knownAt;
  }
  return spec;
}

export function buildLayeredPathDiagram(view: PathfindingView): LayeredPathDiagram {
  const mandatory = new Set(view.chokepoints.filter((row) => row.is_mandatory_chokepoint).map((row) => row.entity.id));
  const layers = new Map<string, number>();
  const labels = new Map<string, string>();
  for (const path of view.paths) {
    path.nodes.forEach((node, index) => {
      labels.set(node.id, node.label || node.value || node.id);
      const previous = layers.get(node.id);
      if (previous === undefined || index < previous) {
        layers.set(node.id, index);
      }
    });
  }
  const grouped = new Map<number, string[]>();
  for (const [id, layer] of layers) {
    const bucket = grouped.get(layer) ?? [];
    bucket.push(id);
    grouped.set(layer, bucket);
  }
  const nodes: LayeredPathNode[] = [];
  const layerKeys = [...grouped.keys()].sort((left, right) => left - right);
  for (const layer of layerKeys) {
    const ids = (grouped.get(layer) ?? []).slice().sort();
    ids.forEach((id, row) => {
      nodes.push({
        id,
        label: truncatePathfindingLabel(labels.get(id) ?? id),
        layer,
        row,
        mandatory: mandatory.has(id),
      });
    });
  }
  const edgeMap = new Map<string, LayeredPathEdge>();
  for (const path of view.paths) {
    for (const edge of path.edges) {
      const key = `${edge.from_id}->${edge.to_id}:${edge.relationship_id}`;
      if (!edgeMap.has(key)) {
        edgeMap.set(key, {
          id: key,
          fromId: edge.from_id,
          toId: edge.to_id,
          predicate: edge.predicate,
          provenanceBadge: edge.provenance_badge,
          aiDependent: edge.provenance_badge === "AI",
        });
      }
    }
  }
  const maxLayer = layerKeys.length === 0 ? 0 : Math.max(...layerKeys);
  const maxRows = Math.max(1, ...[...grouped.values()].map((ids) => ids.length));
  return {
    nodes,
    edges: [...edgeMap.values()].sort((left, right) => left.id.localeCompare(right.id)),
    width: Math.max(720, (maxLayer + 1) * 230 + 140),
    height: Math.max(320, maxRows * 128 + 120),
  };
}

export function layeredNodePosition(node: LayeredPathNode): { x: number; y: number } {
  return {
    x: 90 + node.layer * 230,
    y: 48 + node.row * 128,
  };
}

export function edgeBadgeAnchor(
  from: { x: number; y: number },
  to: { x: number; y: number },
): { x: number; y: number } | null {
  const dx = to.x - from.x;
  const dy = to.y - from.y;
  const length = Math.hypot(dx, dy);
  if (length < 64) {
    return null;
  }
  const along = 0.38;
  const offset = 18;
  const unitX = dx / length;
  const unitY = dy / length;
  return {
    x: from.x + dx * along - unitY * offset,
    y: from.y + dy * along + unitX * offset,
  };
}

export function formatPathfindingJson(view: PathfindingView): string {
  return `${JSON.stringify(view, null, 2)}\n`;
}

export function formatPathfindingCsv(view: PathfindingView): string {
  const header = [
    "rank",
    "hop_count",
    "total_weight",
    "min_confidence",
    "worst_provenance",
    "has_ai_dependency",
    "node_ids",
    "predicates",
  ];
  const rows = view.paths.map((path) =>
    [
      String(path.rank),
      String(path.hop_count),
      String(path.total_weight),
      path.min_confidence,
      path.worst_provenance,
      path.has_ai_dependency ? "true" : "false",
      path.nodes.map((node) => node.id).join("|"),
      path.edges.map((edge) => edge.predicate).join("|"),
    ]
      .map(csvEscape)
      .join(","),
  );
  return `${[header.join(","), ...rows].join("\n")}\n`;
}

export function formatPathfindingMarkdown(view: PathfindingView): string {
  const lines = [
    `# Pathfinding brief — ${view.source.label} → ${view.target.label}`,
    "",
    `- Case: ${view.case_name}`,
    `- Direction: ${view.direction}`,
    `- Weight mode: ${view.weight_mode}`,
    `- Max hops: ${view.max_hops}`,
    `- Paths: ${view.paths.length}`,
    `- Min vertex cut: ${view.min_vertex_cut}`,
    `- Min edge cut: ${view.min_edge_cut}`,
    "",
    "## Ranked paths",
    "",
  ];
  for (const path of view.paths) {
    lines.push(
      `- #${path.rank}: ${path.nodes.map((node) => node.label).join(" → ")} (hops ${path.hop_count}, weight ${path.total_weight}, ${path.worst_provenance})`,
    );
  }
  lines.push("", "## Chokepoints", "");
  for (const row of view.chokepoints) {
    const flag = row.is_mandatory_chokepoint ? " mandatory" : "";
    lines.push(`- ${row.entity.label}: ${row.path_count} paths (${Math.round(row.path_coverage_ratio * 100)}%)${flag}`);
  }
  lines.push("", "## Mandatory cut vertices", "");
  if (view.mandatory_cut_vertices.length === 0) {
    lines.push("- none");
  } else {
    for (const entity of view.mandatory_cut_vertices) {
      lines.push(`- ${entity.label}`);
    }
  }
  return `${lines.join("\n")}\n`;
}

export function pathfindingExportFilename(
  caseId: string,
  sourceId: string,
  targetId: string,
  format: "json" | "csv" | "md",
): string {
  const safe = (value: string) => value.replace(/[^a-zA-Z0-9._-]+/g, "_");
  return `pathfinding-${safe(caseId)}-${safe(sourceId)}-${safe(targetId)}.${format}`;
}

export function downloadPathfindingExport(content: string, filename: string, contentType: string): void {
  triggerBlobDownload({
    blob: new Blob([content], { type: contentType }),
    filename,
    contentType,
  });
}

export function pathNodeSequence(path: PathfindingPath): string {
  return path.nodes.map((node) => node.label || node.value || node.id).join(" → ");
}

function csvEscape(value: string): string {
  if (/[",\n]/.test(value)) {
    return `"${value.replace(/"/g, '""')}"`;
  }
  return value;
}
