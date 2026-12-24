import type {
  AbsorbedEntitySnapshot,
  Entity,
  EntityMergeRecord,
  EntityMergeStatus,
  ObjectSummary,
  Provenance,
} from "../../api/types";
import { deriveEntityMergeStatus } from "../../api/types";

export type MergeStatusFilter = "all" | EntityMergeStatus;

export type MergeCompareCandidate = {
  id: string;
  reference: string;
  kind: string;
  value: string;
  label: string;
  provenance: string;
  notes: string;
  marking: string;
};

export type MergeCompareField = {
  key: string;
  label: string;
  survivor: string;
  absorbed: string;
  differs: boolean;
};

export type MergeCompareDraft = {
  survivorId: string;
  absorbedId: string;
  reason: string;
};

export type MergeComparePrefill = {
  survivorId: string;
  absorbedId: string;
  reason?: string;
};

export function entityKindLabel(kind: string | { other: string }): string {
  return typeof kind === "string" ? kind : kind.other;
}

export function formatEntityId(id: string): string {
  return id.length > 8 ? `${id.slice(0, 8)}…` : id;
}

export function snapshotKindLabel(snapshot: AbsorbedEntitySnapshot): string {
  return entityKindLabel(snapshot.kind);
}

export function absorbedSnapshotSummary(snapshot: AbsorbedEntitySnapshot): string {
  const value = snapshot.canonical_value || snapshot.label || formatEntityId(snapshot.id);
  return `${snapshotKindLabel(snapshot)} · ${value}`;
}

export function filterMergesByStatus(
  merges: EntityMergeRecord[],
  filter: MergeStatusFilter,
): EntityMergeRecord[] {
  if (filter === "all") {
    return merges;
  }
  return merges.filter((record) => deriveEntityMergeStatus(record) === filter);
}

export function canSubmitMerge(draft: MergeCompareDraft): boolean {
  return (
    draft.survivorId.trim().length > 0 &&
    draft.absorbedId.trim().length > 0 &&
    draft.survivorId !== draft.absorbedId &&
    draft.reason.trim().length > 0
  );
}

export function canSubmitUnmerge(reason: string): boolean {
  return reason.trim().length > 0;
}

export function entityToCompareCandidate(entity: Entity): MergeCompareCandidate {
  return {
    id: entity.id,
    reference: `E-${entity.seq}`,
    kind: entityKindLabel(entity.kind),
    value: entity.value,
    label: entity.label,
    provenance: entity.provenance,
    notes: entity.notes,
    marking: "unmarked",
  };
}

export function objectSummaryToCompareCandidate(
  summary: ObjectSummary,
  extras?: { notes?: string; marking?: string },
): MergeCompareCandidate {
  return {
    id: summary.id,
    reference: summary.reference,
    kind: summary.kind,
    value: summary.value,
    label: summary.label,
    provenance: summary.provenance,
    notes: extras?.notes ?? "",
    marking: extras?.marking ?? "unmarked",
  };
}

export function snapshotToCompareCandidate(
  snapshot: AbsorbedEntitySnapshot,
): MergeCompareCandidate {
  return {
    id: snapshot.id,
    reference: `E-${snapshot.seq}`,
    kind: snapshotKindLabel(snapshot),
    value: snapshot.canonical_value,
    label: snapshot.label,
    provenance: snapshot.provenance,
    notes: snapshot.notes,
    marking: snapshot.marking,
  };
}

export function buildCompareFields(
  survivor: MergeCompareCandidate,
  absorbed: MergeCompareCandidate,
): MergeCompareField[] {
  const rows: Array<{ key: string; label: string; left: string; right: string }> = [
    { key: "kind", label: "Kind", left: survivor.kind, right: absorbed.kind },
    {
      key: "canonical",
      label: "Canonical value",
      left: survivor.value,
      right: absorbed.value,
    },
    {
      key: "label",
      label: "Label",
      left: survivor.label || "—",
      right: absorbed.label || "—",
    },
    {
      key: "marking",
      label: "Marking",
      left: survivor.marking,
      right: absorbed.marking,
    },
    {
      key: "provenance",
      label: "Provenance",
      left: survivor.provenance,
      right: absorbed.provenance,
    },
    {
      key: "notes",
      label: "Notes",
      left: survivor.notes.trim() || "—",
      right: absorbed.notes.trim() || "—",
    },
  ];
  return rows.map((row) => ({
    key: row.key,
    label: row.label,
    survivor: row.left,
    absorbed: row.right,
    differs: row.left !== row.right,
  }));
}

export function survivorChipLabel(record: EntityMergeRecord): string {
  if (record.survivor) {
    return (
      record.survivor.reference ||
      record.survivor.label ||
      record.survivor.value ||
      formatEntityId(record.kept_entity_id)
    );
  }
  return formatEntityId(record.kept_entity_id);
}

export function mergeActor(record: EntityMergeRecord): string {
  return record.actor || record.merged_by;
}

export function mergeCreatedAt(record: EntityMergeRecord): string {
  return record.created_at || record.merged_at;
}

export function provenanceGlyph(provenance: Provenance | string): string {
  switch (provenance) {
    case "collected":
      return "COL";
    case "external":
      return "EXT";
    case "analyst":
      return "ANL";
    case "agent":
      return "AI";
    case "analytical":
      return "ANL";
    default:
      return String(provenance).slice(0, 3).toUpperCase();
  }
}

export function createEmptyCompareDraft(
  prefill?: MergeComparePrefill | null,
): MergeCompareDraft {
  return {
    survivorId: prefill?.survivorId ?? "",
    absorbedId: prefill?.absorbedId ?? "",
    reason: prefill?.reason?.trim() ?? "",
  };
}
