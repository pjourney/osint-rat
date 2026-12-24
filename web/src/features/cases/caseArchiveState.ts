/** Pure deterministic helpers for the Case Portfolio & Archive Interop Studio. */

import { triggerBlobDownload } from "../../api/client";
import type {
  ArchiveExportPreview,
  ArchiveImportPreview,
  AuditChainStatus,
  CasePortfolioRow,
  Marking,
} from "../../api/types";

export type CaseArchiveTab = "portfolio" | "export" | "import";

export type CaseArchiveState = {
  tab: CaseArchiveTab;
  search: string;
  maxMarking: Marking | "";
  exportCaseId: string;
  exportPreview: ArchiveExportPreview | null;
  importPayload: string;
  importTargetName: string;
  importPreview: ArchiveImportPreview | null;
  error: string | null;
  busy: boolean;
};

export const CASE_ARCHIVE_MARKING_OPTIONS: Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];

export function createInitialCaseArchiveState(
  activeCaseId: string | null,
  caseMarking: Marking = "tlp:clear",
): CaseArchiveState {
  return {
    tab: "portfolio",
    search: "",
    maxMarking: caseMarking === "unmarked" ? "" : caseMarking,
    exportCaseId: activeCaseId ?? "",
    exportPreview: null,
    importPayload: "",
    importTargetName: "",
    importPreview: null,
    error: null,
    busy: false,
  };
}

export function filterPortfolioRows(
  rows: readonly CasePortfolioRow[],
  search: string,
): CasePortfolioRow[] {
  const needle = search.trim().toLowerCase();
  const filtered = needle
    ? rows.filter((row) => {
        const haystack = `${row.name} ${row.description} ${row.investigation_id}`.toLowerCase();
        return haystack.includes(needle);
      })
    : [...rows];
  return filtered.sort((left, right) => {
    const byName = left.name.toLowerCase().localeCompare(right.name.toLowerCase());
    if (byName !== 0) {
      return byName;
    }
    return left.investigation_id.localeCompare(right.investigation_id);
  });
}

export function auditChainLabel(status: AuditChainStatus): string {
  if (status === "valid") {
    return "valid";
  }
  if (status === "tampered") {
    return "tampered";
  }
  return "empty";
}

export function acceptArchiveFileName(name: string): boolean {
  const lower = name.trim().toLowerCase();
  return lower.endsWith(".json") || lower.endsWith(".osint") || lower.endsWith(".osint.json");
}

export function checkArchiveJsonSyntax(
  text: string,
): { ok: true } | { ok: false; message: string } {
  const trimmed = text.trim();
  if (!trimmed) {
    return { ok: false, message: "Archive JSON is empty" };
  }
  try {
    const parsed: unknown = JSON.parse(trimmed);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      return { ok: false, message: "Archive document must be a JSON object" };
    }
    return { ok: true };
  } catch (error) {
    const message = error instanceof Error ? error.message : "invalid JSON";
    return { ok: false, message: `Archive JSON is invalid: ${message}` };
  }
}

export function canCommitArchiveImport(
  preview: ArchiveImportPreview | null,
  payload: string,
): boolean {
  if (!preview) {
    return false;
  }
  if (!preview.zero_writeback || !preview.never_overwrites_existing) {
    return false;
  }
  return checkArchiveJsonSyntax(payload).ok;
}

export function provenanceBadgeEntries(
  badges: Record<string, number> | undefined,
): Array<[string, number]> {
  const order = ["COL", "EXT", "ANL", "AI"];
  return order.map((key) => [key, badges?.[key] ?? 0]);
}

export function downloadFormat5Archive(preview: ArchiveExportPreview, caseName: string): void {
  const safe = caseName.trim().replace(/[^a-zA-Z0-9._-]+/g, "-") || "case";
  triggerBlobDownload({
    blob: new Blob([preview.archive_json], { type: "application/json" }),
    filename: `${safe}-format5.osint.json`,
    contentType: "application/json",
  });
}

export function formatCountPair(included: number, redacted: number): string {
  return `${included} included · ${redacted} redacted`;
}
