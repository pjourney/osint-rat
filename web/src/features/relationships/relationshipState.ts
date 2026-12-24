/** Pure helpers for Relationship & Link Intelligence Matrix Studio. No network or storage. */

import { triggerBlobDownload } from "../../api/client";
import type {
  Marking,
  RelationshipIntelRow,
  RelationshipStudioQuery,
  RelationshipStudioView,
} from "../../api/types";

export const MIN_LIMIT = 1;
export const MAX_LIMIT = 500;
export const DEFAULT_LIMIT = 200;
export const MAX_QUERY_LEN = 200;

export const PROVENANCE_PILLS = ["COL", "EXT", "ANL", "AI"] as const;
export type ProvenancePill = (typeof PROVENANCE_PILLS)[number];

export const RISK_PILLS = [
  "ai_only",
  "uncorroborated",
  "high_conf_uncorroborated",
  "reciprocal",
  "expired",
] as const;
export type RiskPill = (typeof RISK_PILLS)[number];

export const PROVENANCE_QUERY: Record<ProvenancePill, string> = {
  COL: "collected",
  EXT: "extracted",
  ANL: "analyst",
  AI: "ai",
};

export type RelationshipSortKey =
  | "corroboration"
  | "confidence"
  | "kind"
  | "source"
  | "target";

export type RelationshipUiState = {
  asOf: string;
  knownAt: string;
  search: string;
  kind: string;
  sourceKind: string;
  targetKind: string;
  provenance: ProvenancePill | "";
  minConfidence: string;
  uncorroboratedOnly: boolean;
  risk: RiskPill | "";
  limit: number;
  sortKey: RelationshipSortKey;
  sortDir: "asc" | "desc";
};

export function createInitialRelationshipState(
  asOf = "",
  knownAt = "",
): RelationshipUiState {
  return {
    asOf,
    knownAt,
    search: "",
    kind: "",
    sourceKind: "",
    targetKind: "",
    provenance: "",
    minConfidence: "",
    uncorroboratedOnly: false,
    risk: "",
    limit: DEFAULT_LIMIT,
    sortKey: "corroboration",
    sortDir: "desc",
  };
}

export function clampLimit(value: number): number {
  if (!Number.isFinite(value)) {
    return DEFAULT_LIMIT;
  }
  return Math.min(MAX_LIMIT, Math.max(MIN_LIMIT, Math.round(value)));
}

export function clampSearch(value: string): string {
  return value.slice(0, MAX_QUERY_LEN);
}

export function toRelationshipStudioQuery(
  state: RelationshipUiState,
  options: { markingCeiling?: Marking },
): RelationshipStudioQuery {
  const query: RelationshipStudioQuery = {
    limit: clampLimit(state.limit),
  };
  if (options.markingCeiling) {
    query.marking_ceiling = options.markingCeiling;
  }
  if (state.asOf.trim()) {
    query.as_of = state.asOf.trim();
  }
  if (state.knownAt.trim()) {
    query.known_at = state.knownAt.trim();
  }
  if (state.search.trim()) {
    query.q = clampSearch(state.search.trim());
  }
  if (state.kind.trim()) {
    query.kind = state.kind.trim();
  }
  if (state.sourceKind.trim()) {
    query.source_kind = state.sourceKind.trim();
  }
  if (state.targetKind.trim()) {
    query.target_kind = state.targetKind.trim();
  }
  if (state.provenance) {
    query.provenance = PROVENANCE_QUERY[state.provenance];
  }
  if (state.minConfidence.trim()) {
    query.min_confidence = state.minConfidence.trim();
  }
  if (state.uncorroboratedOnly) {
    query.uncorroborated_only = true;
  }
  if (state.risk) {
    query.risk = state.risk;
  }
  return query;
}

export function toggleHeatmapCell(
  state: RelationshipUiState,
  sourceKind: string,
  targetKind: string,
): RelationshipUiState {
  const same = state.sourceKind === sourceKind && state.targetKind === targetKind;
  if (same) {
    return { ...state, sourceKind: "", targetKind: "" };
  }
  return { ...state, sourceKind, targetKind };
}

export function corroborationRate(view: RelationshipStudioView): number {
  if (view.summary.total_relationships === 0) {
    return 0;
  }
  return view.summary.corroborated_count / view.summary.total_relationships;
}

export function formatPercent(ratio: number): string {
  if (!Number.isFinite(ratio)) {
    return "0%";
  }
  return `${Math.round(ratio * 100)}%`;
}

export function heatmapIntensity(count: number, maxCount: number): number {
  if (maxCount <= 0 || count <= 0) {
    return 0;
  }
  return Math.min(1, count / maxCount);
}

export function maxHeatmapCount(view: RelationshipStudioView): number {
  return view.adjacency_matrix.cells.reduce(
    (max, cell) => Math.max(max, cell.count),
    0,
  );
}

export function cellForKinds(
  view: RelationshipStudioView,
  sourceKind: string,
  targetKind: string,
) {
  return (
    view.adjacency_matrix.cells.find(
      (cell) => cell.source_kind === sourceKind && cell.target_kind === targetKind,
    ) ?? null
  );
}

export function sortRelationshipRows(
  rows: readonly RelationshipIntelRow[],
  sortKey: RelationshipSortKey,
  sortDir: "asc" | "desc",
): RelationshipIntelRow[] {
  const direction = sortDir === "asc" ? 1 : -1;
  return [...rows].sort((left, right) => {
    const compared = compareRows(left, right, sortKey);
    if (compared !== 0) {
      return compared * direction;
    }
    return left.id.localeCompare(right.id);
  });
}

function compareRows(
  left: RelationshipIntelRow,
  right: RelationshipIntelRow,
  sortKey: RelationshipSortKey,
): number {
  if (sortKey === "confidence") {
    return left.confidence - right.confidence;
  }
  if (sortKey === "kind") {
    return left.kind.localeCompare(right.kind);
  }
  if (sortKey === "source") {
    return left.source_label.localeCompare(right.source_label);
  }
  if (sortKey === "target") {
    return left.target_label.localeCompare(right.target_label);
  }
  return left.corroborating_evidence_count - right.corroborating_evidence_count;
}

export function formatRelationshipJson(view: RelationshipStudioView): string {
  return `${JSON.stringify(view.relationships, null, 2)}\n`;
}

export function formatRelationshipCsv(view: RelationshipStudioView): string {
  const header = [
    "id",
    "kind",
    "source_id",
    "source_label",
    "source_kind",
    "target_id",
    "target_label",
    "target_kind",
    "provenance",
    "confidence",
    "marking",
    "corroborating_evidence_count",
    "has_reciprocal",
    "risk_flags",
    "rationale",
  ];
  const rows = view.relationships.map((row) =>
    [
      row.id,
      row.kind,
      row.source_id,
      row.source_label,
      row.source_kind,
      row.target_id,
      row.target_label,
      row.target_kind,
      row.provenance_badge,
      String(row.confidence),
      row.marking,
      String(row.corroborating_evidence_count),
      row.has_reciprocal ? "true" : "false",
      row.risk_flags.join("|"),
      row.rationale ?? "",
    ]
      .map(csvEscape)
      .join(","),
  );
  return `${[header.join(","), ...rows].join("\n")}\n`;
}

export function relationshipExportFilename(
  caseId: string,
  format: "json" | "csv",
): string {
  const safe = caseId.replace(/[^a-zA-Z0-9._-]+/g, "_");
  return `relationships-${safe}.${format}`;
}

export function downloadRelationshipExport(
  content: string,
  filename: string,
  contentType: string,
): void {
  triggerBlobDownload({
    blob: new Blob([content], { type: contentType }),
    filename,
    contentType,
  });
}

function csvEscape(value: string): string {
  if (/[",\n]/.test(value)) {
    return `"${value.replace(/"/g, '""')}"`;
  }
  return value;
}
