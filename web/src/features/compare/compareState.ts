/** Pure helpers for Entity Comparison Studio. No network or storage. */

import { entityKindLabel, triggerBlobDownload } from "../../api/client";
import type {
  CompareEntitiesSpec,
  CompareEntitiesView,
  CompareEntityRef,
  ComparePairwise,
  ComparePropertyDiff,
  Entity,
  Marking,
  Relationship,
} from "../../api/types";

export const MIN_COMPARE_ENTITIES = 2;
export const MAX_COMPARE_ENTITIES = 4;
export const TOP_DEGREE_CHIP_LIMIT = 6;

export type CompareDiffFilter = "all" | "differences" | "shared";

export type CompareUiState = {
  entityIds: string[];
  diffFilter: CompareDiffFilter;
};

export type CompareSelectorOption = {
  id: string;
  label: string;
};

export function createInitialCompareState(seedIds: string[] = []): CompareUiState {
  return {
    entityIds: uniqueIds(seedIds).slice(0, MAX_COMPARE_ENTITIES),
    diffFilter: "all",
  };
}

export function patchCompareState(
  current: CompareUiState,
  partial: Partial<CompareUiState>,
): CompareUiState {
  const nextIds = partial.entityIds ? uniqueIds(partial.entityIds).slice(0, MAX_COMPARE_ENTITIES) : current.entityIds;
  return {
    entityIds: nextIds,
    diffFilter: partial.diffFilter ?? current.diffFilter,
  };
}

export function addCompareEntity(current: CompareUiState, entityId: string): CompareUiState {
  if (!entityId || current.entityIds.includes(entityId) || current.entityIds.length >= MAX_COMPARE_ENTITIES) {
    return current;
  }
  return { ...current, entityIds: [...current.entityIds, entityId] };
}

export function removeCompareEntity(current: CompareUiState, entityId: string): CompareUiState {
  return { ...current, entityIds: current.entityIds.filter((id) => id !== entityId) };
}

export function toCompareSpec(
  state: CompareUiState,
  options: { markingCeiling?: Marking; asOf?: string; knownAt?: string },
): CompareEntitiesSpec | null {
  if (state.entityIds.length < MIN_COMPARE_ENTITIES) {
    return null;
  }
  const spec: CompareEntitiesSpec = { entity_ids: [...state.entityIds] };
  if (options.markingCeiling) {
    spec.marking_ceiling = options.markingCeiling;
  }
  if (options.asOf) {
    spec.as_of = options.asOf;
  }
  if (options.knownAt) {
    spec.known_at = options.knownAt;
  }
  return spec;
}

export function formatCompareDisplayLabel(
  kind: Entity["kind"] | string | undefined,
  label: string,
  value: string,
  id: string,
): string {
  const name = label || value || id;
  if (!kind) {
    return name;
  }
  return `${name} · ${entityKindLabel(kind)}`;
}

export function compareSelectorOptions(
  entities: Entity[],
  visible: CompareEntityRef[] | null,
): CompareSelectorOption[] {
  const source = visible ?? entities;
  return source
    .map((entity) => ({
      id: entity.id,
      label: formatCompareDisplayLabel(entity.kind, entity.label, entity.value, entity.id),
    }))
    .sort((left, right) => left.label.localeCompare(right.label) || left.id.localeCompare(right.id));
}

export function topDegreeEntityIds(
  entities: Entity[],
  relationships: Relationship[],
  limit = TOP_DEGREE_CHIP_LIMIT,
): string[] {
  const degrees = new Map<string, number>();
  for (const entity of entities) {
    degrees.set(entity.id, 0);
  }
  for (const relationship of relationships) {
    degrees.set(relationship.from_id, (degrees.get(relationship.from_id) ?? 0) + 1);
    degrees.set(relationship.to_id, (degrees.get(relationship.to_id) ?? 0) + 1);
  }
  return [...degrees.entries()]
    .sort((left, right) => right[1] - left[1] || left[0].localeCompare(right[0]))
    .slice(0, limit)
    .map(([id]) => id);
}

export function filterPropertyDiffs(
  rows: ComparePropertyDiff[],
  filter: CompareDiffFilter,
): ComparePropertyDiff[] {
  if (filter === "differences") {
    return rows.filter((row) => row.status !== "identical");
  }
  if (filter === "shared") {
    return rows.filter((row) => row.status === "identical" || row.status === "partial_overlap");
  }
  return rows;
}

export function compareEntityLabel(
  entityId: string,
  view: CompareEntitiesView | null,
  entities: Entity[],
): string {
  const fromView = view?.entities.find((entity) => entity.id === entityId)
    ?? view?.visible_entities.find((entity) => entity.id === entityId);
  if (fromView) {
    return formatCompareDisplayLabel(fromView.kind, fromView.label, fromView.value, fromView.id);
  }
  const fromBundle = entities.find((entity) => entity.id === entityId);
  if (fromBundle) {
    return formatCompareDisplayLabel(fromBundle.kind, fromBundle.label, fromBundle.value, fromBundle.id);
  }
  return entityId;
}

export function formatCompareJson(view: CompareEntitiesView): string {
  return `${JSON.stringify(view, null, 2)}\n`;
}

export function formatCompareCsv(view: CompareEntitiesView): string {
  const header = [
    "left_id",
    "right_id",
    "neighbor_jaccard",
    "evidence_jaccard",
    "shortest_hop_distance",
    "composite_similarity",
    "verdict",
  ];
  const rows = view.pairwise.map((pair) =>
    [
      pair.left_id,
      pair.right_id,
      String(pair.neighbor_jaccard),
      String(pair.evidence_jaccard),
      pair.shortest_hop_distance == null ? "" : String(pair.shortest_hop_distance),
      String(pair.composite_similarity),
      pair.verdict,
    ]
      .map(csvEscape)
      .join(","),
  );
  return `${[header.join(","), ...rows].join("\n")}\n`;
}

export function formatCompareMarkdown(view: CompareEntitiesView): string {
  const lines = [
    `# Entity comparison — ${view.entities.map((entity) => entity.label).join(" · ")}`,
    "",
    `- Case: ${view.case_name}`,
    `- Entities: ${view.entities.length}`,
    `- Pairs: ${view.pairwise.length}`,
    "",
    "## Profiles",
    "",
  ];
  for (const entity of view.entities) {
    lines.push(
      `- ${entity.label} (${entity.kind}, ${entity.marking}, ${entity.provenance_badge}, degree ${entity.in_degree + entity.out_degree})`,
    );
  }
  lines.push("", "## Pairwise similarity", "");
  for (const pair of view.pairwise) {
    lines.push(
      `- ${pair.left_id} ↔ ${pair.right_id}: ${pair.verdict} (${pair.composite_similarity}), hops ${pair.shortest_hop_distance ?? "∞"}`,
    );
  }
  lines.push("", "## Property diffs", "");
  for (const row of view.property_diffs) {
    lines.push(`- ${row.key}: ${row.status}`);
  }
  lines.push("", "## Shared neighbors", "");
  if (view.shared_neighbors.length === 0) {
    lines.push("- none");
  } else {
    for (const row of view.shared_neighbors) {
      lines.push(`- ${row.entity.label}: ${row.predicates.join(", ")}`);
    }
  }
  return `${lines.join("\n")}\n`;
}

export function compareExportFilename(
  caseId: string,
  entityIds: string[],
  format: "json" | "csv" | "md",
): string {
  const safe = (value: string) => value.replace(/[^a-zA-Z0-9._-]+/g, "_");
  return `compare-${safe(caseId)}-${entityIds.map(safe).join("-")}.${format}`;
}

export function downloadCompareExport(content: string, filename: string, contentType: string): void {
  triggerBlobDownload({
    blob: new Blob([content], { type: contentType }),
    filename,
    contentType,
  });
}

export function pairKey(pair: ComparePairwise): string {
  return `${pair.left_id}:${pair.right_id}`;
}

function uniqueIds(ids: string[]): string[] {
  const seen = new Set<string>();
  const unique: string[] = [];
  for (const id of ids) {
    if (!id || seen.has(id)) {
      continue;
    }
    seen.add(id);
    unique.push(id);
  }
  return unique;
}

function csvEscape(value: string): string {
  if (/[",\n]/.test(value)) {
    return `"${value.replace(/"/g, '""')}"`;
  }
  return value;
}
