/** Pure helpers for Evidence Vault & Forensic Artifact Explorer Studio. No network or storage. */

import { triggerBlobDownload } from "../../api/client";
import type {
  EvidenceVaultItem,
  EvidenceVaultQuery,
  EvidenceVaultView,
  Marking,
} from "../../api/types";

export const MIN_LIMIT = 1;
export const MAX_LIMIT = 500;
export const DEFAULT_LIMIT = 200;
export const MAX_QUERY_LEN = 200;
export const MIN_STALE_DAYS = 1;
export const MAX_STALE_DAYS = 3650;
export const DEFAULT_STALE_DAYS = 90;

export const PROVENANCE_PILLS = ["COL", "EXT", "ANL", "AI"] as const;
export type ProvenancePill = (typeof PROVENANCE_PILLS)[number];

export const FLAG_PILLS = [
  "unlinked",
  "duplicate_hash",
  "unrated_nato",
  "weak_nato",
  "stale",
] as const;
export type FlagPill = (typeof FLAG_PILLS)[number];

export const NATO_RELIABILITY_ROWS = ["A", "B", "C", "D", "E", "F"] as const;
export const NATO_CREDIBILITY_COLS = ["1", "2", "3", "4", "5", "6"] as const;

export const PROVENANCE_QUERY: Record<ProvenancePill, string> = {
  COL: "collected",
  EXT: "extracted",
  ANL: "analyst",
  AI: "ai",
};

export const STALE_DAY_OPTIONS = [30, 90, 180, 365] as const;

export type EvidenceVaultUiState = {
  asOf: string;
  knownAt: string;
  search: string;
  provenance: ProvenancePill | "";
  flag: FlagPill | "";
  source: string;
  natoReliability: string;
  staleDays: number;
  limit: number;
  selectedItemId: string | null;
};

export function createInitialEvidenceVaultState(
  asOf = "",
  knownAt = "",
): EvidenceVaultUiState {
  return {
    asOf,
    knownAt,
    search: "",
    provenance: "",
    flag: "",
    source: "",
    natoReliability: "",
    staleDays: DEFAULT_STALE_DAYS,
    limit: DEFAULT_LIMIT,
    selectedItemId: null,
  };
}

export function clampLimit(value: number): number {
  if (!Number.isFinite(value)) {
    return DEFAULT_LIMIT;
  }
  return Math.min(MAX_LIMIT, Math.max(MIN_LIMIT, Math.round(value)));
}

export function clampStaleDays(value: number): number {
  if (!Number.isFinite(value)) {
    return DEFAULT_STALE_DAYS;
  }
  return Math.min(MAX_STALE_DAYS, Math.max(MIN_STALE_DAYS, Math.round(value)));
}

export function clampSearch(value: string): string {
  return value.slice(0, MAX_QUERY_LEN);
}

export function toEvidenceVaultQuery(
  state: EvidenceVaultUiState,
  options: { markingCeiling?: Marking },
): EvidenceVaultQuery {
  const query: EvidenceVaultQuery = {
    limit: clampLimit(state.limit),
    stale_days: clampStaleDays(state.staleDays),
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
  if (state.provenance) {
    query.provenance = PROVENANCE_QUERY[state.provenance];
  }
  if (state.flag) {
    query.flag = state.flag;
  }
  if (state.source.trim()) {
    query.source = state.source.trim();
  }
  if (state.natoReliability.trim()) {
    query.nato_reliability = state.natoReliability.trim();
  }
  return query;
}

export function toggleNatoReliability(
  state: EvidenceVaultUiState,
  reliability: string,
): EvidenceVaultUiState {
  if (state.natoReliability === reliability) {
    return { ...state, natoReliability: "" };
  }
  return { ...state, natoReliability: reliability };
}

export function toggleSourceFilter(
  state: EvidenceVaultUiState,
  source: string,
): EvidenceVaultUiState {
  if (state.source === source) {
    return { ...state, source: "" };
  }
  return { ...state, source };
}

export function hashedPercent(view: EvidenceVaultView): number {
  if (view.summary.total_evidence === 0) {
    return 0;
  }
  return view.summary.hashed_count / view.summary.total_evidence;
}

export function natoGradedPercent(view: EvidenceVaultView): number {
  if (view.summary.total_evidence === 0) {
    return 0;
  }
  return view.summary.nato_graded_count / view.summary.total_evidence;
}

export function formatPercent(ratio: number): string {
  if (!Number.isFinite(ratio)) {
    return "0%";
  }
  return `${Math.round(ratio * 100)}%`;
}

export function shortDigest(hash: string | null | undefined): string {
  if (!hash) {
    return "—";
  }
  if (hash.length <= 12) {
    return hash;
  }
  return `${hash.slice(0, 8)}…${hash.slice(-4)}`;
}

export function natoCellCount(
  view: EvidenceVaultView,
  reliability: string,
  credibility: string,
): number {
  return (
    view.summary.nato_matrix.find(
      (cell) => cell.reliability === reliability && cell.credibility === credibility,
    )?.count ?? 0
  );
}

export function maxNatoCount(view: EvidenceVaultView): number {
  return view.summary.nato_matrix.reduce((max, cell) => Math.max(max, cell.count), 0);
}

export function heatmapIntensity(count: number, maxCount: number): number {
  if (maxCount <= 0 || count <= 0) {
    return 0;
  }
  return Math.min(1, count / maxCount);
}

export function formatEvidenceVaultJson(view: EvidenceVaultView): string {
  return `${JSON.stringify(
    {
      investigation_id: view.investigation_id,
      marking_ceiling: view.marking_ceiling ?? null,
      as_of: view.as_of ?? null,
      known_at: view.known_at ?? null,
      stale_days: view.stale_days,
      summary: view.summary,
      duplicate_groups: view.duplicate_groups,
      items: view.items,
    },
    null,
    2,
  )}\n`;
}

export function formatEvidenceVaultCsv(view: EvidenceVaultView): string {
  const header = [
    "id",
    "source",
    "title",
    "provenance",
    "marking",
    "collected_at",
    "content_hash",
    "content_bytes",
    "locator",
    "nato_code",
    "linked_entity_count",
    "linked_relationship_count",
    "linked_hypothesis_count",
    "flags",
  ];
  const rows = view.items.map((item) =>
    [
      item.id,
      item.source,
      item.title,
      item.provenance_badge,
      String(item.marking),
      item.collected_at,
      item.content_hash ?? "",
      String(item.content_bytes),
      item.locator ?? "",
      item.nato_code ?? "",
      String(item.linked_entities.length),
      String(item.linked_relationship_count),
      String(item.linked_hypothesis_count),
      item.flags.join("|"),
    ]
      .map(csvEscape)
      .join(","),
  );
  return `${[header.join(","), ...rows].join("\n")}\n`;
}

export function formatEvidenceVaultMarkdown(view: EvidenceVaultView): string {
  const lines = [
    "# Evidence Custody Manifest",
    "",
    `- Investigation: ${view.investigation_id}`,
    `- Marking ceiling: ${view.marking_ceiling ?? "none"}`,
    `- Visible artifacts: ${view.summary.total_evidence}`,
    `- SHA-256 hashed: ${view.summary.hashed_count}`,
    `- Duplicate hash clusters: ${view.summary.duplicate_hash_group_count}`,
    `- NATO graded: ${view.summary.nato_graded_count}`,
    `- Unlinked orphans: ${view.summary.unlinked_count}`,
    `- Stale artifacts: ${view.summary.stale_count}`,
    "",
    "## Artifacts",
    "",
  ];
  for (const item of view.items) {
    lines.push(`### ${item.title}`);
    lines.push(`- Id: ${item.id}`);
    lines.push(`- Source: ${item.source}`);
    lines.push(`- Provenance: ${item.provenance_badge}`);
    lines.push(`- SHA-256: ${item.content_hash ?? "unhashed"}`);
    lines.push(`- NATO: ${item.nato_code ?? "unrated"}`);
    lines.push(`- Flags: ${item.flags.join(", ") || "none"}`);
    lines.push("");
  }
  return `${lines.join("\n")}\n`;
}

export function evidenceVaultExportFilename(
  caseId: string,
  format: "json" | "csv" | "md",
): string {
  const safe = caseId.replace(/[^a-zA-Z0-9._-]+/g, "_");
  return `evidence-custody-${safe}.${format}`;
}

export function downloadEvidenceVaultExport(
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

export function selectedEvidenceItem(
  view: EvidenceVaultView | null,
  selectedItemId: string | null,
): EvidenceVaultItem | null {
  if (!view || !selectedItemId) {
    return null;
  }
  return view.items.find((item) => item.id === selectedItemId) ?? null;
}

function csvEscape(value: string): string {
  if (/[",\n]/.test(value)) {
    return `"${value.replace(/"/g, '""')}"`;
  }
  return value;
}
