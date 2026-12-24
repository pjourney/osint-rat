/** Deterministic JSON / CSV export of the currently visible graph slice. */

import type { Entity, Relationship } from "../../api/types";
import { kindOf } from "../../lib/format";
import { provenanceBadge } from "../../api/client";

export type SubgraphExportNode = {
  id: string;
  reference: string;
  kind: string;
  value: string;
  label: string;
  provenance: string;
};

export type SubgraphExportEdge = {
  id: string;
  reference: string;
  kind: string;
  from_id: string;
  to_id: string;
  provenance: string;
};

export function buildSubgraphExport(
  entities: Entity[],
  relationships: Relationship[],
): { nodes: SubgraphExportNode[]; edges: SubgraphExportEdge[] } {
  const nodes = [...entities]
    .sort((left, right) => left.seq - right.seq || left.id.localeCompare(right.id))
    .map((entity) => ({
      id: entity.id,
      reference: `E-${entity.seq}`,
      kind: kindOf(entity),
      value: entity.value,
      label: entity.label || entity.value,
      provenance: provenanceBadge(entity.provenance),
    }));
  const visible = new Set(nodes.map((node) => node.id));
  const edges = [...relationships]
    .filter((rel) => visible.has(rel.from_id) && visible.has(rel.to_id))
    .sort((left, right) => left.seq - right.seq || left.id.localeCompare(right.id))
    .map((rel) => ({
      id: rel.id,
      reference: `R-${rel.seq}`,
      kind: rel.kind,
      from_id: rel.from_id,
      to_id: rel.to_id,
      provenance: provenanceBadge(rel.provenance),
    }));
  return { nodes, edges };
}

export function subgraphToJson(entities: Entity[], relationships: Relationship[]): string {
  return `${JSON.stringify(buildSubgraphExport(entities, relationships), null, 2)}\n`;
}

function csvCell(value: string): string {
  if (/[",\n]/.test(value)) {
    return `"${value.replace(/"/g, '""')}"`;
  }
  return value;
}

export function subgraphToCsv(entities: Entity[], relationships: Relationship[]): string {
  const exported = buildSubgraphExport(entities, relationships);
  const lines = ["record,id,reference,kind,value_or_from,label_or_to,provenance"];
  for (const node of exported.nodes) {
    lines.push(
      ["node", node.id, node.reference, node.kind, node.value, node.label, node.provenance]
        .map(csvCell)
        .join(","),
    );
  }
  for (const edge of exported.edges) {
    lines.push(
      ["edge", edge.id, edge.reference, edge.kind, edge.from_id, edge.to_id, edge.provenance]
        .map(csvCell)
        .join(","),
    );
  }
  return `${lines.join("\n")}\n`;
}
