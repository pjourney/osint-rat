/** Pure helpers for Ego-Network & N-Hop Subgraph Extraction Studio. No network or storage. */

import { triggerBlobDownload } from "../../api/client";
import type {
  EgoNetworkDirection,
  EgoNetworkNode,
  EgoNetworkQuery,
  EgoNetworkView,
  Entity,
  Relationship,
} from "../../api/types";

export const DEFAULT_EGO_NETWORK_HOPS = 2;
export const MIN_EGO_NETWORK_HOPS = 1;
export const MAX_EGO_NETWORK_HOPS = 4;
export const DEFAULT_EGO_NETWORK_NODES = 100;
export const MIN_EGO_NETWORK_NODES = 1;
export const MAX_EGO_NETWORK_NODES = 300;
export const EGO_CANVAS_SIZE = 640;
export const EGO_RING_GAP = 96;
export const EGO_MIN_ARC = 84;
export const EGO_LABEL_PAD = 108;
export const EGO_LABEL_MAX = 18;

export type EgoNetworkUiState = {
  seedEntityId: string | null;
  hops: number;
  direction: EgoNetworkDirection;
  entityKinds: string[];
  relationKinds: string[];
  provenances: string[];
  maxNodes: number;
  selectedNodeId: string | null;
};

export type EgoNetworkSelectorOption = {
  id: string;
  label: string;
};

export type RadialEgoNode = {
  id: string;
  label: string;
  displayLabel: string;
  kind: string;
  hop: number;
  x: number;
  y: number;
  labelX: number;
  labelY: number;
  labelAnchor: "start" | "middle" | "end";
  frontier: boolean;
};

export type RadialEgoEdge = {
  id: string;
  fromId: string;
  toId: string;
  kind: string;
};

export type RadialEgoLayout = {
  nodes: RadialEgoNode[];
  edges: RadialEgoEdge[];
  rings: Array<{ hop: number; radius: number }>;
  size: number;
  center: number;
};

export function clampEgoHops(value: number): number {
  if (!Number.isFinite(value)) {
    return DEFAULT_EGO_NETWORK_HOPS;
  }
  return Math.min(MAX_EGO_NETWORK_HOPS, Math.max(MIN_EGO_NETWORK_HOPS, Math.round(value)));
}

export function clampEgoMaxNodes(value: number): number {
  if (!Number.isFinite(value)) {
    return DEFAULT_EGO_NETWORK_NODES;
  }
  return Math.min(MAX_EGO_NETWORK_NODES, Math.max(MIN_EGO_NETWORK_NODES, Math.round(value)));
}

export function highestDegreeEntityId(
  entities: Entity[],
  relationships: Relationship[],
): string | null {
  if (entities.length === 0) {
    return null;
  }
  const degrees = new Map<string, number>();
  for (const entity of entities) {
    degrees.set(entity.id, 0);
  }
  for (const relationship of relationships) {
    degrees.set(relationship.from_id, (degrees.get(relationship.from_id) ?? 0) + 1);
    degrees.set(relationship.to_id, (degrees.get(relationship.to_id) ?? 0) + 1);
  }
  const ranked = [...entities].sort((left, right) => {
    const degreeDelta = (degrees.get(right.id) ?? 0) - (degrees.get(left.id) ?? 0);
    if (degreeDelta !== 0) {
      return degreeDelta;
    }
    return left.id.localeCompare(right.id);
  });
  return ranked[0]?.id ?? null;
}

export function createInitialEgoNetworkState(
  selectedEntityId: string | null,
  fallbackEntityId: string | null,
): EgoNetworkUiState {
  return {
    seedEntityId: selectedEntityId ?? fallbackEntityId,
    hops: DEFAULT_EGO_NETWORK_HOPS,
    direction: "both",
    entityKinds: [],
    relationKinds: [],
    provenances: [],
    maxNodes: DEFAULT_EGO_NETWORK_NODES,
    selectedNodeId: selectedEntityId ?? fallbackEntityId,
  };
}

export function patchEgoNetworkState(
  current: EgoNetworkUiState,
  partial: Partial<EgoNetworkUiState>,
): EgoNetworkUiState {
  return {
    ...current,
    ...partial,
    hops: clampEgoHops(partial.hops ?? current.hops),
    maxNodes: clampEgoMaxNodes(partial.maxNodes ?? current.maxNodes),
  };
}

export function recenterEgoNetwork(current: EgoNetworkUiState, entityId: string): EgoNetworkUiState {
  return patchEgoNetworkState(current, {
    seedEntityId: entityId,
    selectedNodeId: entityId,
  });
}

export function inspectEgoNetworkNode(
  current: EgoNetworkUiState,
  entityId: string,
): EgoNetworkUiState {
  return patchEgoNetworkState(current, { selectedNodeId: entityId });
}

export function truncateEgoLabel(label: string, max = EGO_LABEL_MAX): string {
  if (label.length <= max) {
    return label;
  }
  return `${label.slice(0, max)}…`;
}

export function egoNetworkSelectorOptions(
  entities: Entity[],
  visible: EgoNetworkView["visible_entities"] | null,
): EgoNetworkSelectorOption[] {
  if (visible && visible.length > 0) {
    return visible.map((row) => ({
      id: row.entity_id,
      label: `${row.label} · ${row.kind}`,
    }));
  }
  return [...entities]
    .sort((left, right) => left.id.localeCompare(right.id))
    .map((entity) => ({
      id: entity.id,
      label: `${entity.label || entity.value} · ${typeof entity.kind === "string" ? entity.kind : entity.kind.other}`,
    }));
}

export function toEgoNetworkQuery(
  state: EgoNetworkUiState,
  options: { markingCeiling?: string; asOf?: string; knownAt?: string },
): EgoNetworkQuery | null {
  if (!state.seedEntityId) {
    return null;
  }
  return {
    hops: clampEgoHops(state.hops),
    direction: state.direction,
    entity_kinds: state.entityKinds.length > 0 ? state.entityKinds.join(",") : undefined,
    relation_kinds: state.relationKinds.length > 0 ? state.relationKinds.join(",") : undefined,
    provenance: state.provenances.length > 0 ? state.provenances.join(",") : undefined,
    max_nodes: clampEgoMaxNodes(state.maxNodes),
    marking_ceiling: options.markingCeiling as EgoNetworkQuery["marking_ceiling"],
    as_of: options.asOf,
    known_at: options.knownAt,
  };
}

export function buildRadialEgoLayout(view: EgoNetworkView): RadialEgoLayout {
  const byHop = new Map<number, EgoNetworkNode[]>();
  for (const node of view.nodes) {
    const bucket = byHop.get(node.hop_distance) ?? [];
    bucket.push(node);
    byHop.set(node.hop_distance, bucket);
  }
  let maxRingCount = 1;
  for (let hop = 1; hop <= view.hops; hop += 1) {
    maxRingCount = Math.max(maxRingCount, byHop.get(hop)?.length ?? 0);
  }
  const crowdedGap = (maxRingCount * EGO_MIN_ARC) / (2 * Math.PI);
  const ringGap = Math.max(EGO_RING_GAP, crowdedGap);
  const outerRadius = Math.max(view.hops, 1) * ringGap;
  const size = Math.max(EGO_CANVAS_SIZE, Math.ceil(2 * (outerRadius + EGO_LABEL_PAD)));
  const center = size / 2;
  const rings = [];
  for (let hop = 1; hop <= view.hops; hop += 1) {
    rings.push({ hop, radius: hop * ringGap });
  }
  const nodes: RadialEgoNode[] = [];
  for (const node of view.nodes) {
    if (node.hop_distance === 0) {
      nodes.push({
        id: node.entity_id,
        label: node.label,
        displayLabel: truncateEgoLabel(node.label),
        kind: node.kind,
        hop: 0,
        x: center,
        y: center,
        labelX: center,
        labelY: center + 28,
        labelAnchor: "middle",
        frontier: node.is_frontier,
      });
      continue;
    }
    const ring = [...(byHop.get(node.hop_distance) ?? [])].sort((left, right) => {
      const kindDelta = left.kind.localeCompare(right.kind);
      if (kindDelta !== 0) {
        return kindDelta;
      }
      return left.entity_id.localeCompare(right.entity_id);
    });
    const index = ring.findIndex((row) => row.entity_id === node.entity_id);
    const count = Math.max(ring.length, 1);
    const angle = -Math.PI / 2 + (2 * Math.PI * index) / count;
    const radius = node.hop_distance * ringGap;
    const x = center + radius * Math.cos(angle);
    const y = center + radius * Math.sin(angle);
    const outward = 16;
    const labelAnchor = Math.cos(angle) >= 0 ? "start" : "end";
    nodes.push({
      id: node.entity_id,
      label: node.label,
      displayLabel: truncateEgoLabel(node.label),
      kind: node.kind,
      hop: node.hop_distance,
      x,
      y,
      labelX: x + Math.cos(angle) * outward,
      labelY: y + Math.sin(angle) * outward + 3,
      labelAnchor,
      frontier: node.is_frontier,
    });
  }
  nodes.sort((left, right) => left.hop - right.hop || left.id.localeCompare(right.id));
  return {
    nodes,
    edges: view.edges.map((edge) => ({
      id: edge.relationship_id,
      fromId: edge.from_id,
      toId: edge.to_id,
      kind: edge.kind,
    })),
    rings,
    size,
    center,
  };
}

export function formatEgoNetworkJson(view: EgoNetworkView): string {
  return `${JSON.stringify(view, null, 2)}\n`;
}

export function formatEgoNetworkCsv(view: EgoNetworkView): string {
  const header = [
    "entity_id",
    "label",
    "kind",
    "hop_distance",
    "provenance",
    "confidence",
    "in_degree",
    "out_degree",
    "is_frontier",
    "unexplored_degree",
  ];
  const rows = view.nodes.map((node) =>
    [
      node.entity_id,
      node.label,
      node.kind,
      String(node.hop_distance),
      node.provenance,
      node.confidence,
      String(node.in_degree),
      String(node.out_degree),
      String(node.is_frontier),
      String(node.unexplored_degree),
    ]
      .map(csvEscape)
      .join(","),
  );
  return `${header.join(",")}\n${rows.join("\n")}\n`;
}

export function formatEgoNetworkGraphMl(view: EgoNetworkView): string {
  const nodes = view.nodes
    .map(
      (node) =>
        `    <node id="${xmlEscape(node.entity_id)}"><data key="label">${xmlEscape(node.label)}</data><data key="kind">${xmlEscape(node.kind)}</data><data key="hop">${node.hop_distance}</data></node>`,
    )
    .join("\n");
  const edges = view.edges
    .map(
      (edge) =>
        `    <edge id="${xmlEscape(edge.relationship_id)}" source="${xmlEscape(edge.from_id)}" target="${xmlEscape(edge.to_id)}"><data key="kind">${xmlEscape(edge.kind)}</data></edge>`,
    )
    .join("\n");
  return [
    '<?xml version="1.0" encoding="UTF-8"?>',
    "<graphml>",
    '  <key id="label" for="node" attr.name="label" attr.type="string"/>',
    '  <key id="kind" for="all" attr.name="kind" attr.type="string"/>',
    '  <key id="hop" for="node" attr.name="hop" attr.type="int"/>',
    '  <graph id="ego" edgedefault="directed">',
    nodes,
    edges,
    "  </graph>",
    "</graphml>",
    "",
  ].join("\n");
}

export function formatEgoNetworkMermaid(view: EgoNetworkView): string {
  const lines = ["flowchart LR"];
  for (const node of view.nodes) {
    lines.push(`  ${mermaidId(node.entity_id)}["${mermaidLabel(node.label)}"]`);
  }
  for (const edge of view.edges) {
    lines.push(
      `  ${mermaidId(edge.from_id)} -->|"${mermaidLabel(edge.kind)}"| ${mermaidId(edge.to_id)}`,
    );
  }
  return `${lines.join("\n")}\n`;
}

export function egoNetworkExportFilename(
  caseId: string,
  seedId: string,
  format: "json" | "csv" | "graphml" | "mmd",
): string {
  const safe = (value: string) => value.replace(/[^a-zA-Z0-9._-]+/g, "_");
  return `ego-network-${safe(caseId)}-${safe(seedId)}.${format}`;
}

export function downloadEgoNetworkExport(content: string, filename: string, contentType: string): void {
  triggerBlobDownload({
    blob: new Blob([content], { type: contentType }),
    filename,
    contentType,
  });
}

export function toggleListValue(values: string[], value: string): string[] {
  return values.includes(value) ? values.filter((item) => item !== value) : [...values, value].sort();
}

function csvEscape(value: string): string {
  if (/[",\n]/.test(value)) {
    return `"${value.replace(/"/g, '""')}"`;
  }
  return value;
}

function xmlEscape(value: string): string {
  return value
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function mermaidId(value: string): string {
  return `n_${value.replace(/[^a-zA-Z0-9]/g, "_")}`;
}

function mermaidLabel(value: string): string {
  return value.replace(/"/g, "'");
}
