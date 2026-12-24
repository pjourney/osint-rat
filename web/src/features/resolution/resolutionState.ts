/** Pure deterministic helpers for the Entity Resolution & Conflict Triage Studio. */

import { triggerBlobDownload } from "../../api/client";
import type {
  Marking,
  ResolutionStudioCandidate,
  ResolutionStudioPropertyConflict,
  ResolutionStudioRejection,
  ResolutionStudioView,
} from "../../api/types";

export type ResolutionStudioTab = "candidates" | "conflicts" | "registry";

export type ResolutionStudioState = {
  tab: ResolutionStudioTab;
  minScore: number;
  entityKind: string;
  searchQuery: string;
  maxMarking: Marking | "";
  selectedPairId: string | null;
  survivorId: string | null;
  rationale: string;
  confirmMerge: boolean;
};

export const RESOLUTION_CEILING_OPTIONS: Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];

export const RESOLUTION_KIND_OPTIONS = [
  "all",
  "person",
  "organization",
  "domain",
  "hostname",
  "ip",
  "email",
  "username",
  "url",
] as const;

export const RESOLUTION_SCORE_STEPS = [0, 0.5, 0.65, 0.8, 0.9] as const;

export function createInitialResolutionState(
  caseMarking: Marking = "unmarked",
): ResolutionStudioState {
  const maxMarking =
    caseMarking === "unmarked" || caseMarking === "tlp:red" ? "" : caseMarking;
  return {
    tab: "candidates",
    minScore: 0,
    entityKind: "all",
    searchQuery: "",
    maxMarking,
    selectedPairId: null,
    survivorId: null,
    rationale: "",
    confirmMerge: false,
  };
}

export function patchResolutionState(
  state: ResolutionStudioState,
  patch: Partial<ResolutionStudioState>,
): ResolutionStudioState {
  return { ...state, ...patch };
}

export function syncResolutionMarkingCeiling(
  state: ResolutionStudioState,
  caseMarking: Marking,
): ResolutionStudioState {
  if (state.maxMarking !== "") {
    return state;
  }
  return patchResolutionState(state, {
    maxMarking:
      caseMarking === "unmarked" || caseMarking === "tlp:red" ? "" : caseMarking,
  });
}

export function filterResolutionCandidates(
  candidates: readonly ResolutionStudioCandidate[],
  query: string,
): ResolutionStudioCandidate[] {
  const needle = query.trim().toLowerCase();
  if (!needle) {
    return [...candidates];
  }
  return candidates.filter((candidate) => {
    const haystack = [
      candidate.pair_id,
      candidate.rule,
      candidate.reason,
      candidate.left.label,
      candidate.left.value,
      candidate.left.kind,
      candidate.left.short_ref,
      candidate.right.label,
      candidate.right.value,
      candidate.right.kind,
      candidate.right.short_ref,
    ]
      .join(" ")
      .toLowerCase();
    return haystack.includes(needle);
  });
}

export function filterResolutionConflicts(
  rows: readonly ResolutionStudioPropertyConflict[],
  query: string,
): ResolutionStudioPropertyConflict[] {
  const needle = query.trim().toLowerCase();
  if (!needle) {
    return [...rows];
  }
  return rows.filter((row) => {
    const values = row.assertions.map((item) => item.value).join(" ");
    const haystack = [row.entity_label, row.entity_kind, row.key, values]
      .join(" ")
      .toLowerCase();
    return haystack.includes(needle);
  });
}

export function filterResolutionRejections(
  rows: readonly ResolutionStudioRejection[],
  query: string,
): ResolutionStudioRejection[] {
  const needle = query.trim().toLowerCase();
  if (!needle) {
    return [...rows];
  }
  return rows.filter((row) => {
    const haystack = [
      row.label_a,
      row.label_b,
      row.kind_a,
      row.kind_b,
      row.reason ?? "",
      row.entity_a,
      row.entity_b,
    ]
      .join(" ")
      .toLowerCase();
    return haystack.includes(needle);
  });
}

export function findResolutionCandidate(
  candidates: readonly ResolutionStudioCandidate[],
  pairId: string | null,
): ResolutionStudioCandidate | null {
  if (!pairId) {
    return null;
  }
  return candidates.find((candidate) => candidate.pair_id === pairId) ?? null;
}

export function defaultSurvivorId(candidate: ResolutionStudioCandidate): string {
  return candidate.left.id;
}

export function absorbedIdForSurvivor(
  candidate: ResolutionStudioCandidate,
  survivorId: string,
): string | null {
  if (survivorId === candidate.left.id) {
    return candidate.right.id;
  }
  if (survivorId === candidate.right.id) {
    return candidate.left.id;
  }
  return null;
}

export function canConfirmMerge(
  survivorId: string | null,
  rationale: string,
  confirmed: boolean,
): boolean {
  return Boolean(survivorId) && rationale.trim().length > 0 && confirmed;
}

export function canMarkNotSame(rationale: string): boolean {
  return rationale.trim().length > 0;
}

export function scoreBarWidth(score: number): string {
  const clamped = Math.min(1, Math.max(0, score));
  return `${Math.round(clamped * 100)}%`;
}

/** RFC 4180 CSV field escaping (quotes, commas, CR/LF). */
export function escapeCsvField(value: string | number): string {
  const text = String(value);
  if (/[",\r\n]/.test(text)) {
    return `"${text.replace(/"/g, '""')}"`;
  }
  return text;
}

export function formatResolutionQueueCsv(view: ResolutionStudioView): string {
  const headers = [
    "pair_id",
    "score",
    "rule",
    "left_id",
    "left_label",
    "right_id",
    "right_label",
    "reason",
  ];
  const lines = [headers.join(",")];
  for (const candidate of view.candidates) {
    lines.push(
      [
        candidate.pair_id,
        candidate.score,
        candidate.rule,
        candidate.left.id,
        candidate.left.label,
        candidate.right.id,
        candidate.right.label,
        candidate.reason,
      ]
        .map(escapeCsvField)
        .join(","),
    );
  }
  return `${lines.join("\r\n")}\r\n`;
}

export function formatResolutionQueueJson(view: ResolutionStudioView): string {
  return `${JSON.stringify(view, null, 2)}\n`;
}

export function resolutionExportFilename(
  caseId: string,
  format: "csv" | "json",
): string {
  const safe =
    caseId
      .trim()
      .replace(/[^a-zA-Z0-9._-]+/g, "-")
      .replace(/^-+|-+$/g, "")
      .slice(0, 48) || "case";
  return `resolution-studio-${safe}.${format}`;
}

export function downloadResolutionExport(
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
