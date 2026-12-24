/** Pure helpers for Bulk Triage Studio. No network or storage. */

import { entityKindLabel, triggerBlobDownload } from "../../api/client";
import type {
  BulkTriageOperation,
  BulkTriageRequest,
  BulkTriageView,
  Entity,
  Marking,
  Provenance,
} from "../../api/types";

export const MAX_BULK_TRIAGE_ENTITIES = 100;
export const MAX_BULK_TRIAGE_TAGS = 20;
export const MAX_BULK_TRIAGE_TAG_LEN = 64;
export const MAX_BULK_TRIAGE_NOTE_LEN = 1000;
export const MAX_BULK_TRIAGE_REASON_LEN = 300;

export const BULK_TRIAGE_OPERATIONS = [
  "set_marking",
  "add_tags",
  "remove_tags",
  "set_confidence",
  "append_analyst_note",
  "add_to_watchlist",
] as const;

export type BulkTriageOperationKind = (typeof BULK_TRIAGE_OPERATIONS)[number];

export const OPERATION_LABELS: Record<BulkTriageOperationKind, string> = {
  set_marking: "Set TLP Marking",
  add_tags: "Add Tags",
  remove_tags: "Remove Tags",
  set_confidence: "Set Confidence",
  append_analyst_note: "Append Analyst Note",
  add_to_watchlist: "Add to Watchlist",
};

export const TLP_OPTIONS: readonly Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];

export type BulkTriageUiState = {
  search: string;
  kind: string;
  provenance: Provenance | "";
  marking: Marking | "";
  tag: string;
  selectedIds: string[];
  operation: BulkTriageOperationKind;
  markingValue: Marking;
  tagsText: string;
  confidence: string;
  note: string;
  watchlistName: string;
  rationale: string;
  reason: string;
};

export function createInitialBulkTriageState(): BulkTriageUiState {
  return {
    search: "",
    kind: "",
    provenance: "",
    marking: "",
    tag: "",
    selectedIds: [],
    operation: "add_tags",
    markingValue: "tlp:green",
    tagsText: "",
    confidence: "0.8",
    note: "",
    watchlistName: "",
    rationale: "",
    reason: "",
  };
}

export function patchBulkTriageState(
  current: BulkTriageUiState,
  partial: Partial<BulkTriageUiState>,
): BulkTriageUiState {
  return { ...current, ...partial };
}

export function entityFields(entity: Entity): Array<[string, string]> {
  if (Array.isArray(entity.fields)) {
    return entity.fields;
  }
  return Object.entries(entity.fields);
}

export function entityField(entity: Entity, key: string): string {
  const match = entityFields(entity).find(([candidate]) => candidate === key);
  return match?.[1] ?? "";
}

export function entityMarking(entity: Entity): Marking {
  const raw = entityField(entity, "marking");
  if (
    raw === "tlp:clear" ||
    raw === "tlp:green" ||
    raw === "tlp:amber" ||
    raw === "tlp:amber+strict" ||
    raw === "tlp:red" ||
    raw === "unmarked"
  ) {
    return raw;
  }
  return "unmarked";
}

export function entityTags(entity: Entity): string[] {
  const tokens = new Set<string>();
  for (const [key, value] of entityFields(entity)) {
    if (key.toLowerCase() !== "tag" && key.toLowerCase() !== "tags") {
      continue;
    }
    for (const part of value.split(/[,;|]/)) {
      const trimmed = part.trim().toLowerCase();
      if (trimmed) {
        tokens.add(trimmed);
      }
    }
  }
  return [...tokens].sort();
}

export function entityDisplayName(entity: Entity): string {
  return entity.label.trim() || entity.value;
}

export function filterBulkTriageEntities(
  entities: Entity[],
  state: BulkTriageUiState,
): Entity[] {
  const needle = state.search.trim().toLowerCase();
  return entities
    .filter((entity) => {
      if (state.kind && entityKindLabel(entity.kind) !== state.kind && String(entity.kind) !== state.kind) {
        return false;
      }
      if (state.provenance && entity.provenance !== state.provenance) {
        return false;
      }
      if (state.marking && entityMarking(entity) !== state.marking) {
        return false;
      }
      if (state.tag && !entityTags(entity).includes(state.tag.trim().toLowerCase())) {
        return false;
      }
      if (!needle) {
        return true;
      }
      const haystack = `${entityDisplayName(entity)} ${entity.value} ${entityKindLabel(entity.kind)} ${entityTags(entity).join(" ")}`.toLowerCase();
      return haystack.includes(needle);
    })
    .slice()
    .sort((left, right) => entityDisplayName(left).localeCompare(entityDisplayName(right)));
}

export function uniqueKinds(entities: Entity[]): string[] {
  return [...new Set(entities.map((entity) => entityKindLabel(entity.kind)))].sort();
}

export function uniqueTags(entities: Entity[]): string[] {
  const tags = new Set<string>();
  for (const entity of entities) {
    for (const tag of entityTags(entity)) {
      tags.add(tag);
    }
  }
  return [...tags].sort();
}

export function selectAllVisible(selectedIds: string[], visible: Entity[]): string[] {
  const next = new Set(selectedIds);
  for (const entity of visible) {
    next.add(entity.id);
  }
  return [...next].slice(0, MAX_BULK_TRIAGE_ENTITIES);
}

export function invertVisibleSelection(selectedIds: string[], visible: Entity[]): string[] {
  const selected = new Set(selectedIds);
  for (const entity of visible) {
    if (selected.has(entity.id)) {
      selected.delete(entity.id);
    } else {
      selected.add(entity.id);
    }
  }
  return [...selected].slice(0, MAX_BULK_TRIAGE_ENTITIES);
}

export function toggleSelected(selectedIds: string[], entityId: string): string[] {
  if (selectedIds.includes(entityId)) {
    return selectedIds.filter((id) => id !== entityId);
  }
  if (selectedIds.length >= MAX_BULK_TRIAGE_ENTITIES) {
    return selectedIds;
  }
  return [...selectedIds, entityId];
}

export function parseTagsText(raw: string): string[] {
  return raw
    .split(/[,;|]/)
    .map((part) => part.trim().toLowerCase())
    .filter((part) => part.length > 0)
    .slice(0, MAX_BULK_TRIAGE_TAGS);
}

export function buildBulkTriageOperation(state: BulkTriageUiState): BulkTriageOperation | null {
  switch (state.operation) {
    case "set_marking":
      return { type: "set_marking", marking: state.markingValue };
    case "add_tags": {
      const tags = parseTagsText(state.tagsText);
      return tags.length > 0 ? { type: "add_tags", tags } : null;
    }
    case "remove_tags": {
      const tags = parseTagsText(state.tagsText);
      return tags.length > 0 ? { type: "remove_tags", tags } : null;
    }
    case "set_confidence": {
      const confidence = Number(state.confidence);
      if (!Number.isFinite(confidence) || confidence < 0 || confidence > 1) {
        return null;
      }
      return { type: "set_confidence", confidence };
    }
    case "append_analyst_note": {
      const note = state.note.trim();
      return note ? { type: "append_analyst_note", note } : null;
    }
    case "add_to_watchlist": {
      const watchlist_name = state.watchlistName.trim();
      if (!watchlist_name) {
        return null;
      }
      const rationale = state.rationale.trim();
      return {
        type: "add_to_watchlist",
        watchlist_name,
        rationale: rationale || undefined,
      };
    }
  }
}

export function previewFingerprint(state: BulkTriageUiState, caseMarking: Marking): string {
  const operation = buildBulkTriageOperation(state);
  return JSON.stringify({
    ids: [...state.selectedIds].sort(),
    operation,
    marking: caseMarking,
  });
}

export function canPreview(state: BulkTriageUiState): boolean {
  return state.selectedIds.length > 0 && buildBulkTriageOperation(state) !== null;
}

export function canApply(
  state: BulkTriageUiState,
  preview: BulkTriageView | null,
  fingerprint: string,
  currentFingerprint: string,
): boolean {
  return (
    preview !== null &&
    preview.dry_run &&
    fingerprint === currentFingerprint &&
    state.reason.trim().length > 0 &&
    state.reason.trim().length <= MAX_BULK_TRIAGE_REASON_LEN
  );
}

export function toBulkTriageRequest(
  state: BulkTriageUiState,
  caseMarking: Marking,
  dryRun: boolean,
): BulkTriageRequest | null {
  const operation = buildBulkTriageOperation(state);
  if (!operation || state.selectedIds.length === 0) {
    return null;
  }
  return {
    entity_ids: state.selectedIds,
    operation,
    dry_run: dryRun,
    reason: state.reason.trim() || undefined,
    marking_ceiling: caseMarking,
  };
}

export function formatBulkTriageJson(view: BulkTriageView): string {
  return `${JSON.stringify(view, null, 2)}\n`;
}

export function formatBulkTriageCsv(view: BulkTriageView): string {
  const rows = [
    "entity_id,label,kind,provenance,changed,before_summary,after_summary,field,before,after",
  ];
  for (const item of view.items) {
    if (item.field_diffs.length === 0) {
      rows.push(
        [
          item.entity_id,
          csvEscape(item.label),
          item.kind,
          item.provenance,
          String(item.changed),
          csvEscape(item.before_summary),
          csvEscape(item.after_summary),
          "",
          "",
          "",
        ].join(","),
      );
      continue;
    }
    for (const diff of item.field_diffs) {
      rows.push(
        [
          item.entity_id,
          csvEscape(item.label),
          item.kind,
          item.provenance,
          String(item.changed),
          csvEscape(item.before_summary),
          csvEscape(item.after_summary),
          diff.field,
          csvEscape(diff.before),
          csvEscape(diff.after),
        ].join(","),
      );
    }
  }
  return `${rows.join("\n")}\n`;
}

export function bulkTriageExportFilename(caseId: string, format: "json" | "csv"): string {
  const safe = caseId.replace(/[^a-zA-Z0-9._-]+/g, "_");
  return `bulk-triage-${safe}.${format}`;
}

export function downloadBulkTriageExport(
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
