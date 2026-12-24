/** Pure helpers for Data Lineage & Source Reliability Studio. No network or storage. */

import { triggerBlobDownload } from "../../api/client";
import type {
  CorroborationRiskRow,
  LineageCorroborationGrade,
  LineageDag,
  LineageNode,
  LineageStudioView,
} from "../../api/types";

export type LineageStudioTab = "dag" | "triage" | "admiralty";

export type LineageRiskFilter = "all" | LineageCorroborationGrade;

export type LineageStudioUiState = {
  tab: LineageStudioTab;
  riskFilter: LineageRiskFilter;
  query: string;
  selectedNodeId: string | null;
  focusSelected: boolean;
};

export type LineageLayoutNode = LineageNode & {
  x: number;
  y: number;
};

export const LINEAGE_COLUMN_X = [96, 340, 584] as const;
export const LINEAGE_ROW_GAP = 58;
export const LINEAGE_TOP = 36;
export const LINEAGE_NODE_WIDTH = 168;
export const LINEAGE_NODE_HEIGHT = 36;

export const LINEAGE_RISK_FILTERS: ReadonlyArray<{ id: LineageRiskFilter; label: string }> = [
  { id: "all", label: "All" },
  { id: "ai_only", label: "AI-Only" },
  { id: "single_source", label: "Single-Source" },
  { id: "unverified", label: "Unverified" },
  { id: "corroborated", label: "Corroborated" },
];

export function createInitialLineageState(): LineageStudioUiState {
  return {
    tab: "dag",
    riskFilter: "all",
    query: "",
    selectedNodeId: null,
    focusSelected: false,
  };
}

export function patchLineageState(
  current: LineageStudioUiState,
  partial: Partial<LineageStudioUiState>,
): LineageStudioUiState {
  return { ...current, ...partial };
}

export function layoutLineageDag(dag: LineageDag): LineageLayoutNode[] {
  const layers: LineageNode[][] = [[], [], []];
  for (const node of dag.nodes) {
    const layer = node.layer >= 0 && node.layer <= 2 ? node.layer : 2;
    layers[layer]?.push(node);
  }
  const laidOut: LineageLayoutNode[] = [];
  for (let layer = 0; layer < 3; layer += 1) {
    const column = [...(layers[layer] ?? [])].sort((left, right) => left.id.localeCompare(right.id));
    column.forEach((node, index) => {
      laidOut.push({
        ...node,
        x: LINEAGE_COLUMN_X[layer] ?? LINEAGE_COLUMN_X[2],
        y: LINEAGE_TOP + index * LINEAGE_ROW_GAP,
      });
    });
  }
  return laidOut;
}

export function lineageCanvasSize(nodes: readonly LineageLayoutNode[]): { width: number; height: number } {
  const maxY = nodes.reduce((current, node) => Math.max(current, node.y), LINEAGE_TOP);
  return {
    width: 760,
    height: Math.max(280, maxY + LINEAGE_NODE_HEIGHT + 28),
  };
}

export function highlightLineageChain(
  dag: LineageDag,
  selectedNodeId: string | null,
): { nodeIds: Set<string>; edgeKeys: Set<string> } {
  const nodeIds = new Set<string>();
  const edgeKeys = new Set<string>();
  if (!selectedNodeId) {
    return { nodeIds, edgeKeys };
  }
  nodeIds.add(selectedNodeId);
  const outgoing = new Map<string, string[]>();
  const incoming = new Map<string, string[]>();
  for (const edge of dag.edges) {
    const outs = outgoing.get(edge.from_id) ?? [];
    outs.push(edge.to_id);
    outgoing.set(edge.from_id, outs);
    const ins = incoming.get(edge.to_id) ?? [];
    ins.push(edge.from_id);
    incoming.set(edge.to_id, ins);
  }
  const walk = (start: string, adjacency: Map<string, string[]>, reverse: boolean) => {
    const stack = [start];
    while (stack.length > 0) {
      const current = stack.pop();
      if (!current) {
        continue;
      }
      for (const next of adjacency.get(current) ?? []) {
        const from = reverse ? next : current;
        const to = reverse ? current : next;
        edgeKeys.add(`${from}->${to}`);
        if (!nodeIds.has(next)) {
          nodeIds.add(next);
          stack.push(next);
        }
      }
    }
  };
  walk(selectedNodeId, outgoing, false);
  walk(selectedNodeId, incoming, true);
  return { nodeIds, edgeKeys };
}

export function filterVulnerabilityRows(
  rows: readonly CorroborationRiskRow[],
  riskFilter: LineageRiskFilter,
  query: string,
): CorroborationRiskRow[] {
  const needle = query.trim().toLowerCase();
  return rows
    .filter((row) => (riskFilter === "all" ? true : row.corroboration_grade === riskFilter))
    .filter((row) => {
      if (!needle) {
        return true;
      }
      return (
        row.label.toLowerCase().includes(needle) ||
        row.recommendation.toLowerCase().includes(needle) ||
        row.target_kind.toLowerCase().includes(needle) ||
        row.corroboration_grade.toLowerCase().includes(needle)
      );
    })
    .slice()
    .sort((left, right) => {
      const rank = riskRank(left.corroboration_grade) - riskRank(right.corroboration_grade);
      if (rank !== 0) {
        return rank;
      }
      const byLabel = left.label.localeCompare(right.label, undefined, { sensitivity: "accent" });
      if (byLabel !== 0) {
        return byLabel;
      }
      return left.target_id.localeCompare(right.target_id);
    });
}

export function riskRank(grade: string): number {
  if (grade === "ai_only") {
    return 0;
  }
  if (grade === "single_source") {
    return 1;
  }
  if (grade === "unverified") {
    return 2;
  }
  return 3;
}

export function provenanceColor(provenance: string): string {
  const key = provenance.trim().toLowerCase();
  if (key === "collected" || key === "col") {
    return "#3d9b6a";
  }
  if (key === "external" || key === "ext") {
    return "#5b91e0";
  }
  if (key === "agent" || key === "ai") {
    return "#8f79e3";
  }
  return "#d4923c";
}

export function admiraltyHeat(count: number, max: number): string {
  if (count <= 0 || max <= 0) {
    return "rgba(255,255,255,0.03)";
  }
  const intensity = Math.min(1, count / max);
  const alpha = 0.16 + intensity * 0.55;
  return `rgba(45, 114, 210, ${alpha.toFixed(3)})`;
}

export function formatLineageJson(studio: LineageStudioView): string {
  return `${JSON.stringify(studio, null, 2)}\n`;
}

export function escapeCsvField(value: string): string {
  if (/[",\n\r]/.test(value)) {
    return `"${value.replace(/"/g, '""')}"`;
  }
  return value;
}

export function formatLineageCsv(rows: readonly CorroborationRiskRow[]): string {
  const headers = [
    "target_kind",
    "target_id",
    "label",
    "corroboration_grade",
    "distinct_source_count",
    "evidence_count",
    "provenance",
    "marking",
    "has_ai_provenance",
    "recommendation",
  ];
  const lines = [headers.join(",")];
  for (const row of rows) {
    lines.push(
      [
        row.target_kind,
        row.target_id,
        row.label,
        row.corroboration_grade,
        String(row.distinct_source_count),
        String(row.evidence_count),
        row.provenance,
        row.marking,
        row.has_ai_provenance ? "true" : "false",
        row.recommendation,
      ]
        .map((value) => escapeCsvField(value))
        .join(","),
    );
  }
  return `${lines.join("\r\n")}\r\n`;
}

export function lineageExportFilename(caseId: string, format: "csv" | "json"): string {
  const safe = caseId.replace(/[^a-zA-Z0-9._-]+/g, "_");
  return `lineage-studio-${safe}.${format}`;
}

export function downloadLineageExport(content: string, filename: string, contentType: string): void {
  triggerBlobDownload({
    blob: new Blob([content], { type: contentType }),
    filename,
    contentType,
  });
}

export function bezierPath(fromX: number, fromY: number, toX: number, toY: number): string {
  const mid = (fromX + toX) / 2;
  return `M ${fromX} ${fromY} C ${mid} ${fromY}, ${mid} ${toY}, ${toX} ${toY}`;
}
