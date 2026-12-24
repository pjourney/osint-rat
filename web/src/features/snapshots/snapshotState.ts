/** Pure deterministic helpers for the Snapshot Delta-Diffing Visual Studio. */

import type {
  CollectorSnapshot,
  DeltaAssertion,
  DeltaAssertionChange,
  DeltaEntity,
  DeltaEntityChange,
  DeltaRelationship,
  Marking,
  Provenance,
  SnapshotDelta,
  SnapshotDeltaCategory,
  SnapshotDeltaKind,
} from "../../api/types";

export type DiffKindFilter = SnapshotDeltaKind | "all";
export type DiffCategoryFilter = SnapshotDeltaCategory | "all";

export type DiffRow = {
  id: string;
  kind: SnapshotDeltaKind;
  category: SnapshotDeltaCategory;
  entityId: string | null;
  label: string;
  detail: string;
  provenance: Provenance | null;
  marking: Marking | null;
};

export type SnapshotStudioState = {
  collectorFilter: string;
  targetFilter: string;
  searchQuery: string;
  baselineId: string | null;
  compareId: string | null;
  kindFilter: DiffKindFilter;
  categoryFilter: DiffCategoryFilter;
  maxMarking: Marking | "";
};

export type SnapshotTelemetry = {
  totalSnapshots: number;
  distinctCollectors: number;
  distinctTargets: number;
  added: number;
  removed: number;
  changed: number;
  hasDelta: boolean;
};

export const SNAPSHOT_CEILING_OPTIONS: Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];

export const KIND_FILTERS: DiffKindFilter[] = [
  "all",
  "added",
  "removed",
  "changed",
];

export const CATEGORY_FILTERS: DiffCategoryFilter[] = [
  "all",
  "entities",
  "relationships",
  "assertions",
];

export function createInitialSnapshotState(
  caseMarking: Marking = "unmarked",
): SnapshotStudioState {
  const maxMarking =
    caseMarking === "unmarked" || caseMarking === "tlp:red" ? "" : caseMarking;
  return {
    collectorFilter: "",
    targetFilter: "",
    searchQuery: "",
    baselineId: null,
    compareId: null,
    kindFilter: "all",
    categoryFilter: "all",
    maxMarking,
  };
}

export function patchSnapshotState(
  state: SnapshotStudioState,
  patch: Partial<SnapshotStudioState>,
): SnapshotStudioState {
  return { ...state, ...patch };
}

/** Client-side search across an already-fetched snapshot ledger. */
export function filterSnapshots(
  snapshots: CollectorSnapshot[],
  query: string,
): CollectorSnapshot[] {
  const needle = query.trim().toLowerCase();
  if (needle === "") {
    return snapshots;
  }
  return snapshots.filter((snapshot) => {
    const haystack = [
      snapshot.collector,
      snapshot.target,
      snapshot.title,
      snapshot.short_ref,
      snapshot.status,
      snapshot.content_hash ?? "",
      snapshot.id,
    ]
      .join(" ")
      .toLowerCase();
    return haystack.includes(needle);
  });
}

/**
 * Previous run for the same collector+target with an older collected_at
 * (or same timestamp with a smaller id). Snapshots are assumed newest-first.
 */
export function findPreviousRun(
  snapshots: CollectorSnapshot[],
  current: CollectorSnapshot,
): CollectorSnapshot | null {
  const collector = current.collector.toLowerCase();
  const target = current.target.toLowerCase();
  for (const candidate of snapshots) {
    if (candidate.id === current.id) {
      continue;
    }
    if (candidate.collector.toLowerCase() !== collector) {
      continue;
    }
    if (candidate.target.toLowerCase() !== target) {
      continue;
    }
    if (candidate.collected_at < current.collected_at) {
      return candidate;
    }
    if (
      candidate.collected_at === current.collected_at &&
      candidate.id < current.id
    ) {
      return candidate;
    }
  }
  return null;
}

/**
 * Latest vs previous pair for a collector/target scope.
 * When filters are empty, uses the newest snapshot's collector+target.
 */
export function resolveLatestVsPrevious(
  snapshots: CollectorSnapshot[],
  options: { collector?: string; target?: string } = {},
): { baseline: CollectorSnapshot; compare: CollectorSnapshot } | null {
  const collectorNeedle = options.collector?.trim().toLowerCase() ?? "";
  const targetNeedle = options.target?.trim().toLowerCase() ?? "";
  const scoped = snapshots.filter((snapshot) => {
    if (
      collectorNeedle !== "" &&
      snapshot.collector.toLowerCase() !== collectorNeedle
    ) {
      return false;
    }
    if (
      targetNeedle !== "" &&
      !snapshot.target.toLowerCase().includes(targetNeedle)
    ) {
      return false;
    }
    return true;
  });
  if (scoped.length < 2) {
    return null;
  }
  const compare = scoped[0]!;
  const baseline = findPreviousRun(scoped, compare);
  if (!baseline) {
    return null;
  }
  return { baseline, compare };
}

export function canCompareLatestVsPrevious(
  snapshots: CollectorSnapshot[],
  options: { collector?: string; target?: string } = {},
): boolean {
  return resolveLatestVsPrevious(snapshots, options) !== null;
}

export function uniqueCollectors(snapshots: CollectorSnapshot[]): string[] {
  const values = new Set<string>();
  for (const snapshot of snapshots) {
    values.add(snapshot.collector);
  }
  return Array.from(values).sort((left, right) => left.localeCompare(right));
}

export function uniqueTargets(snapshots: CollectorSnapshot[]): string[] {
  const values = new Set<string>();
  for (const snapshot of snapshots) {
    if (snapshot.target.trim() !== "") {
      values.add(snapshot.target);
    }
  }
  return Array.from(values).sort((left, right) => left.localeCompare(right));
}

function entityKindLabel(kind: string | { other: string }): string {
  if (typeof kind === "string") {
    return kind;
  }
  return kind.other;
}

function entityLabel(entity: DeltaEntity | DeltaEntityChange): string {
  const label = entity.label.trim();
  if (label !== "") {
    return label;
  }
  return `${entityKindLabel(entity.kind)} ${entity.normalized_value}`;
}

function pushEntity(
  rows: DiffRow[],
  kind: SnapshotDeltaKind,
  entity: DeltaEntity,
): void {
  rows.push({
    id: `entity:${kind}:${entity.id}`,
    kind,
    category: "entities",
    entityId: entity.id,
    label: entityLabel(entity),
    detail: entity.normalized_value,
    provenance: entity.provenance,
    marking: null,
  });
}

function pushEntityChange(rows: DiffRow[], entity: DeltaEntityChange): void {
  rows.push({
    id: `entity:changed:${entity.id}`,
    kind: "changed",
    category: "entities",
    entityId: entity.id,
    label: entityLabel(entity),
    detail: entity.changed_keys.join(", "),
    provenance: entity.provenance,
    marking: null,
  });
}

function pushRelationship(
  rows: DiffRow[],
  kind: SnapshotDeltaKind,
  relationship: DeltaRelationship,
): void {
  rows.push({
    id: `relationship:${kind}:${relationship.id}`,
    kind,
    category: "relationships",
    entityId: relationship.from_id,
    label: relationship.kind,
    detail: `${relationship.from_id.slice(0, 8)} → ${relationship.to_id.slice(0, 8)}`,
    provenance: relationship.provenance,
    marking: null,
  });
}

function pushAssertion(
  rows: DiffRow[],
  kind: SnapshotDeltaKind,
  assertion: DeltaAssertion,
): void {
  rows.push({
    id: `assertion:${kind}:${assertion.id}`,
    kind,
    category: "assertions",
    entityId: assertion.entity_id,
    label: assertion.key,
    detail: assertion.value,
    provenance: assertion.provenance,
    marking: null,
  });
}

function pushAssertionChange(
  rows: DiffRow[],
  change: DeltaAssertionChange,
): void {
  rows.push({
    id: `assertion:changed:${change.entity_id}:${change.key}`,
    kind: "changed",
    category: "assertions",
    entityId: change.entity_id,
    label: change.key,
    detail: `${change.base_values.join("|")} → ${change.head_values.join("|")}`,
    provenance: change.head_provenance ?? change.base_provenance ?? null,
    marking: null,
  });
}

export function buildDiffRows(delta: SnapshotDelta): DiffRow[] {
  const rows: DiffRow[] = [];
  for (const entity of delta.appeared_entities) {
    pushEntity(rows, "added", entity);
  }
  for (const entity of delta.disappeared_entities) {
    pushEntity(rows, "removed", entity);
  }
  for (const entity of delta.changed_entities) {
    pushEntityChange(rows, entity);
  }
  for (const relationship of delta.appeared_relationships) {
    pushRelationship(rows, "added", relationship);
  }
  for (const relationship of delta.disappeared_relationships) {
    pushRelationship(rows, "removed", relationship);
  }
  for (const assertion of delta.added_assertions) {
    pushAssertion(rows, "added", assertion);
  }
  for (const assertion of delta.removed_assertions) {
    pushAssertion(rows, "removed", assertion);
  }
  for (const assertion of delta.changed_assertions) {
    pushAssertionChange(rows, assertion);
  }
  return rows;
}

export function filterDiffRows(
  rows: DiffRow[],
  kind: DiffKindFilter,
  category: DiffCategoryFilter,
): DiffRow[] {
  return rows.filter((row) => {
    if (kind !== "all" && row.kind !== kind) {
      return false;
    }
    if (category !== "all" && row.category !== category) {
      return false;
    }
    return true;
  });
}

export function metricTotals(delta: SnapshotDelta): {
  added: number;
  removed: number;
  changed: number;
} {
  const added =
    delta.counts.appeared_entities +
    delta.counts.appeared_relationships +
    delta.counts.added_assertions;
  const removed =
    delta.counts.disappeared_entities +
    delta.counts.disappeared_relationships +
    delta.counts.removed_assertions;
  const changed =
    delta.counts.changed_entities + delta.counts.changed_assertions;
  return { added, removed, changed };
}

export function computeSnapshotTelemetry(
  snapshots: CollectorSnapshot[],
  delta: SnapshotDelta | null,
): SnapshotTelemetry {
  const metrics = delta ? metricTotals(delta) : { added: 0, removed: 0, changed: 0 };
  return {
    totalSnapshots: snapshots.length,
    distinctCollectors: uniqueCollectors(snapshots).length,
    distinctTargets: uniqueTargets(snapshots).length,
    added: metrics.added,
    removed: metrics.removed,
    changed: metrics.changed,
    hasDelta: delta !== null,
  };
}

export function emptyLedgerMessage(snapshotCount: number): string {
  if (snapshotCount === 0) {
    return "No passive collector snapshots yet. Run a passive collector (DNS, RDAP, HTTP, CT, …) on this case — each successful run records a content-addressed snapshot you can diff here.";
  }
  if (snapshotCount === 1) {
    return "Only one passive snapshot is recorded. Run the same collector again against the same target to unlock Latest vs Previous and side-by-side deltas.";
  }
  return "No snapshots match these filters.";
}

export function formatSnapshotPairLabel(
  baselineId: string | null,
  compareId: string | null,
): string {
  const base = baselineId ? `A ${baselineId.slice(0, 8)}` : "A —";
  const head = compareId ? `B ${compareId.slice(0, 8)}` : "B —";
  return `${base} → ${head}`;
}
