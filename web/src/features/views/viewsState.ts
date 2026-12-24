/** Pure helpers for Saved Views, Analytical Workspaces & Investigation Bookmarks Studio. */

import { triggerBlobDownload } from "../../api/client";
import type {
  Marking,
  SavedViewStudioRow,
  ViewsStudioKind,
  ViewsStudioPreview,
  ViewsStudioView,
} from "../../api/types";

export type ViewsStudioTab = "library" | "preview" | "editor";

export type ViewsStudioUiState = {
  tab: ViewsStudioTab;
  maxMarking: Marking;
  kindFilter: "" | ViewsStudioKind;
  query: string;
  selectedViewId: string | null;
  editorName: string;
  editorDescription: string;
  editorQuery: string;
  editorMarking: Marking | "";
  confirmDeleteId: string | null;
  confirmSave: boolean;
};

export const VIEWS_CEILING_OPTIONS: Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];

export const VIEWS_OQL_PRESETS: ReadonlyArray<{ id: string; label: string; query: string }> = [
  { id: "domains", label: "Domains", query: "kind = domain LIMIT 25" },
  { id: "ips", label: "IPs", query: "kind = ip ORDER BY degree DESC LIMIT 25" },
  { id: "infra", label: "Domains & IPs", query: "kind in (domain, ip) ORDER BY degree DESC LIMIT 40" },
  { id: "collected", label: "Collected", query: "provenance = COL LIMIT 50" },
  { id: "recent", label: "Recently observed", query: "degree >= 0 ORDER BY created_at DESC LIMIT 25" },
];

export function createInitialViewsState(caseMarking: Marking = "tlp:clear"): ViewsStudioUiState {
  return {
    tab: "library",
    maxMarking: caseMarking === "unmarked" ? "tlp:clear" : caseMarking,
    kindFilter: "",
    query: "",
    selectedViewId: null,
    editorName: "",
    editorDescription: "",
    editorQuery: VIEWS_OQL_PRESETS[0]?.query ?? "kind = domain LIMIT 25",
    editorMarking: "",
    confirmDeleteId: null,
    confirmSave: false,
  };
}

export function patchViewsState(
  current: ViewsStudioUiState,
  partial: Partial<ViewsStudioUiState>,
): ViewsStudioUiState {
  return { ...current, ...partial };
}

export function syncViewsMarkingCeiling(
  current: ViewsStudioUiState,
  caseMarking: Marking,
): ViewsStudioUiState {
  if (current.maxMarking === caseMarking || caseMarking === "unmarked") {
    return current;
  }
  return { ...current, maxMarking: caseMarking };
}

export function filterStudioRows(
  rows: readonly SavedViewStudioRow[],
  query: string,
  kind: "" | ViewsStudioKind,
): SavedViewStudioRow[] {
  const needle = query.trim().toLowerCase();
  return rows
    .filter((row) => (kind ? row.kind === kind : true))
    .filter((row) => {
      if (!needle) {
        return true;
      }
      return (
        row.name.toLowerCase().includes(needle) ||
        row.description.toLowerCase().includes(needle) ||
        row.query.toLowerCase().includes(needle)
      );
    })
    .slice()
    .sort((left, right) => {
      const byName = left.name.localeCompare(right.name, undefined, { sensitivity: "accent" });
      if (byName !== 0) {
        return byName;
      }
      return left.id.localeCompare(right.id);
    });
}

export function canSaveWorkspaceView(name: string, query: string, confirmed: boolean): boolean {
  return confirmed && name.trim().length > 0 && query.trim().length > 0;
}

export function looksLikeOql(query: string): boolean {
  const trimmed = query.trim();
  if (!trimmed) {
    return false;
  }
  return /[a-zA-Z]/.test(trimmed);
}

export function selectedStudioRow(
  studio: ViewsStudioView | null,
  selectedViewId: string | null,
): SavedViewStudioRow | null {
  if (!studio || !selectedViewId) {
    return null;
  }
  return studio.views.find((row) => row.id === selectedViewId) ?? null;
}

export function formatViewsStudioJson(studio: ViewsStudioView): string {
  return `${JSON.stringify(studio.views, null, 2)}\n`;
}

export function escapeCsvField(value: string): string {
  if (/[",\n\r]/.test(value)) {
    return `"${value.replace(/"/g, '""')}"`;
  }
  return value;
}

export function formatViewsStudioCsv(rows: readonly SavedViewStudioRow[]): string {
  const headers = [
    "id",
    "name",
    "kind",
    "query",
    "match_count",
    "validation_status",
    "marking",
    "updated_at",
  ];
  const lines = [headers.join(",")];
  for (const row of rows) {
    lines.push(
      [
        row.id,
        row.name,
        row.kind,
        row.query,
        String(row.match_count),
        row.validation_status,
        row.default_max_marking ?? "",
        row.updated_at,
      ]
        .map((value) => escapeCsvField(value))
        .join(","),
    );
  }
  return `${lines.join("\r\n")}\r\n`;
}

export function viewsExportFilename(caseId: string, format: "csv" | "json"): string {
  const safe = caseId.replace(/[^a-zA-Z0-9._-]+/g, "_");
  return `saved-views-${safe}.${format}`;
}

export function downloadViewsExport(content: string, filename: string, contentType: string): void {
  triggerBlobDownload({
    blob: new Blob([content], { type: contentType }),
    filename,
    contentType,
  });
}

export function previewMatchIds(preview: ViewsStudioPreview | null): string[] {
  if (!preview) {
    return [];
  }
  return preview.matches.map((row) => row.entity_id);
}
