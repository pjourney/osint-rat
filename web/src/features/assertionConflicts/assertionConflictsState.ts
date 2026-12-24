/** Pure helpers for Property Assertions & Conflict Resolution Studio. No network or storage. */

import { triggerBlobDownload } from "../../api/client";
import type {
  AssertionConflictGroup,
  AssertionConflictResolveRequest,
  AssertionConflictStudioQuery,
  AssertionConflictStudioView,
  Marking,
} from "../../api/types";

export const MIN_LIMIT = 1;
export const MAX_LIMIT = 500;
export const DEFAULT_LIMIT = 200;
export const MAX_QUERY_LEN = 200;
export const MAX_RATIONALE_LEN = 1000;

export const SEVERITY_PILLS = ["high", "medium", "low"] as const;
export type SeverityPill = (typeof SEVERITY_PILLS)[number];

export const CONFLICT_KIND_PILLS = [
  "ai_vs_collected",
  "multi_collected",
  "analyst_vs_collected",
  "multi_ai",
  "mixed",
] as const;
export type ConflictKindPill = (typeof CONFLICT_KIND_PILLS)[number];

export const PROVENANCE_PILLS = ["COL", "EXT", "ANL", "AI"] as const;
export type ProvenancePill = (typeof PROVENANCE_PILLS)[number];

export const PROVENANCE_QUERY: Record<ProvenancePill, string> = {
  COL: "collected",
  EXT: "extracted",
  ANL: "analyst",
  AI: "ai",
};

export type ResolveOperationKind = "confirm_winner" | "retire_assertion";

export type AssertionConflictsUiState = {
  asOf: string;
  knownAt: string;
  search: string;
  severity: SeverityPill | "";
  conflictKind: ConflictKindPill | "";
  entityKind: string;
  key: string;
  provenance: ProvenancePill | "";
  includeResolved: boolean;
  limit: number;
  selectedGroupId: string | null;
  selectedAssertionId: string | null;
  operation: ResolveOperationKind;
  supersedeCompeting: boolean;
  rationale: string;
};

export function createInitialAssertionConflictsState(
  asOf = "",
  knownAt = "",
): AssertionConflictsUiState {
  return {
    asOf,
    knownAt,
    search: "",
    severity: "",
    conflictKind: "",
    entityKind: "",
    key: "",
    provenance: "",
    includeResolved: false,
    limit: DEFAULT_LIMIT,
    selectedGroupId: null,
    selectedAssertionId: null,
    operation: "confirm_winner",
    supersedeCompeting: true,
    rationale: "",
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

export function clampRationale(value: string): string {
  return value.slice(0, MAX_RATIONALE_LEN);
}

export function toAssertionConflictStudioQuery(
  state: AssertionConflictsUiState,
  options: { markingCeiling?: Marking },
): AssertionConflictStudioQuery {
  const query: AssertionConflictStudioQuery = {
    limit: clampLimit(state.limit),
    include_resolved: state.includeResolved,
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
  if (state.severity) {
    query.severity = state.severity;
  }
  if (state.conflictKind) {
    query.conflict_kind = state.conflictKind;
  }
  if (state.entityKind.trim()) {
    query.entity_kind = state.entityKind.trim();
  }
  if (state.key.trim()) {
    query.key = state.key.trim();
  }
  if (state.provenance) {
    query.provenance = PROVENANCE_QUERY[state.provenance];
  }
  return query;
}

export function selectedConflictGroup(
  view: AssertionConflictStudioView | null,
  groupId: string | null,
): AssertionConflictGroup | null {
  if (!view || !groupId) {
    return view?.conflicts[0] ?? null;
  }
  return view.conflicts.find((group) => group.group_id === groupId) ?? view.conflicts[0] ?? null;
}

export function previewFingerprint(
  state: AssertionConflictsUiState,
  group: AssertionConflictGroup | null,
  markingCeiling: Marking,
): string {
  return [
    state.operation,
    state.selectedAssertionId ?? "",
    state.supersedeCompeting ? "1" : "0",
    state.rationale.trim(),
    group?.group_id ?? "",
    markingCeiling,
  ].join("|");
}

export function canPreview(
  state: AssertionConflictsUiState,
  group: AssertionConflictGroup | null,
): boolean {
  if (!group || !state.selectedAssertionId) {
    return false;
  }
  if (!state.rationale.trim()) {
    return false;
  }
  return group.candidates.some((candidate) => candidate.assertion_id === state.selectedAssertionId);
}

export function canApply(
  state: AssertionConflictsUiState,
  previewKey: string,
  fingerprint: string,
  previewed: boolean,
): boolean {
  return previewed && previewKey === fingerprint && Boolean(state.rationale.trim());
}

export function toResolveRequest(
  state: AssertionConflictsUiState,
  group: AssertionConflictGroup,
  markingCeiling: Marking,
  dryRun: boolean,
): AssertionConflictResolveRequest {
  const rationale = clampRationale(state.rationale.trim());
  if (state.operation === "retire_assertion") {
    return {
      dry_run: dryRun,
      marking_ceiling: markingCeiling,
      operation: {
        type: "retire_assertion",
        entity_id: group.entity_id,
        assertion_id: state.selectedAssertionId ?? "",
        rationale,
      },
    };
  }
  return {
    dry_run: dryRun,
    marking_ceiling: markingCeiling,
    operation: {
      type: "confirm_winner",
      entity_id: group.entity_id,
      key: group.key,
      winning_assertion_id: state.selectedAssertionId ?? "",
      supersede_competing: state.supersedeCompeting,
      rationale,
    },
  };
}

export function formatAssertionConflictsJson(view: AssertionConflictStudioView): string {
  return `${JSON.stringify(view, null, 2)}\n`;
}

export function formatAssertionConflictsCsv(view: AssertionConflictStudioView): string {
  const header = [
    "group_id",
    "entity_id",
    "entity_label",
    "key",
    "conflict_kind",
    "severity",
    "resolved",
    "assertion_id",
    "value",
    "provenance_badge",
    "nato_grade",
    "confidence",
    "evidence_count",
    "advisory_winner",
  ];
  const rows = [header.join(",")];
  for (const group of view.conflicts) {
    for (const candidate of group.candidates) {
      rows.push(
        [
          csvCell(group.group_id),
          csvCell(group.entity_id),
          csvCell(group.entity_label),
          csvCell(group.key),
          csvCell(group.conflict_kind),
          csvCell(group.severity),
          csvCell(group.resolved ? "true" : "false"),
          csvCell(candidate.assertion_id),
          csvCell(candidate.value),
          csvCell(candidate.provenance_badge),
          csvCell(candidate.nato_grade ?? ""),
          csvCell(candidate.confidence),
          csvCell(String(candidate.evidence_count)),
          csvCell(
            candidate.assertion_id === group.recommended_winner.assertion_id ? "advisory" : "",
          ),
        ].join(","),
      );
    }
  }
  return `${rows.join("\n")}\n`;
}

export function formatAssertionConflictsMarkdown(view: AssertionConflictStudioView): string {
  const lines = [
    "# Property Assertion Conflict Report",
    "",
    `- Active conflicts: ${view.summary.active_conflicts}`,
    `- High severity: ${view.summary.high_severity_conflicts}`,
    `- AI vs Collected: ${view.summary.ai_vs_collected_conflicts}`,
    `- Affected entities: ${view.summary.affected_entities}`,
    `- Recommended winners are advisory only and never auto-applied.`,
    "",
  ];
  for (const group of view.conflicts) {
    lines.push(`## ${group.entity_label} · ${group.key}`);
    lines.push("");
    lines.push(
      `- Kind: ${group.conflict_kind}; severity: ${group.severity}; resolved: ${group.resolved}`,
    );
    lines.push(
      `- Advisory winner: ${group.recommended_winner.value} (${group.recommended_winner.provenance_badge})`,
    );
    for (const candidate of group.candidates) {
      lines.push(
        `- ${candidate.provenance_badge} ${candidate.value} · ${candidate.confidence} · NATO ${candidate.nato_grade ?? "ungraded"} · evidence ${candidate.evidence_count}`,
      );
    }
    lines.push("");
  }
  return `${lines.join("\n")}\n`;
}

export function assertionConflictsExportFilename(
  caseId: string,
  format: "json" | "csv" | "md",
): string {
  return `assertion-conflicts-${caseId}.${format}`;
}

export function downloadAssertionConflictsExport(
  view: AssertionConflictStudioView,
  caseId: string,
  format: "json" | "csv" | "md",
): void {
  const body =
    format === "json"
      ? formatAssertionConflictsJson(view)
      : format === "csv"
        ? formatAssertionConflictsCsv(view)
        : formatAssertionConflictsMarkdown(view);
  const mime =
    format === "json" ? "application/json" : format === "csv" ? "text/csv" : "text/markdown";
  triggerBlobDownload({
    blob: new Blob([body], { type: mime }),
    filename: assertionConflictsExportFilename(caseId, format),
    contentType: mime,
  });
}

function csvCell(value: string): string {
  if (/[",\n]/.test(value)) {
    return `"${value.replaceAll('"', '""')}"`;
  }
  return value;
}
