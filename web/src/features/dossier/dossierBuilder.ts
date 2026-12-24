/** Pure marking-ceiling dossier composition (deterministic; no I/O). */

import { entityKindLabel, fieldMap, provenanceBadge } from "../../api/client";
import type {
  AchMatrix,
  AuditVerifyReport,
  CaseEvent,
  Entity,
  Finding,
  Hypothesis,
  Marking,
  Provenance,
  Source,
} from "../../api/types";
import { entityDisplay } from "../../lib/format";

export type DossierSectionKind = "entity" | "finding" | "hypothesis" | "event";

export type DossierPinState = {
  entities: string[];
  findings: string[];
  hypotheses: string[];
  events: string[];
};

export type RedactionEntry = {
  kind: DossierSectionKind;
  id: string;
  shortRef: string;
  reason: string;
};

export type ComposedItem = {
  kind: DossierSectionKind;
  id: string;
  shortRef: string;
  title: string;
  body: string;
  marking: Marking;
  provenance: Provenance;
  provenanceBadge: "COL" | "EXT" | "ANL" | "AI";
  admiralty: string | null;
  achSummary: string | null;
};

export type ComposedDossier = {
  title: string;
  summary: string;
  caseName: string;
  caseId: string;
  caseMarking: Marking;
  ceiling: Marking;
  included: ComposedItem[];
  redacted: RedactionEntry[];
  auditStatus: "VERIFIED" | "TAMPERED" | "UNKNOWN";
  auditHeadHash: string | null;
  auditEntryCount: number;
  /** Deterministic stamp from case `updated_at` (never wall-clock). */
  generatedAt: string;
};

export const EMPTY_PINS: DossierPinState = {
  entities: [],
  findings: [],
  hypotheses: [],
  events: [],
};

/** Composer ceiling options (matches PR brief; ranking still knows amber+strict). */
export const DOSSIER_CEILING_OPTIONS: Marking[] = [
  "unmarked",
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:red",
];

const MARKING_RANK: Record<Marking, number> = {
  unmarked: 0,
  "tlp:clear": 1,
  "tlp:green": 2,
  "tlp:amber": 3,
  "tlp:amber+strict": 4,
  "tlp:red": 5,
};

const MARKING_LABEL: Record<Marking, string> = {
  unmarked: "UNMARKED",
  "tlp:clear": "TLP:CLEAR",
  "tlp:green": "TLP:GREEN",
  "tlp:amber": "TLP:AMBER",
  "tlp:amber+strict": "TLP:AMBER+STRICT",
  "tlp:red": "TLP:RED",
};

export function markingRank(marking: Marking): number {
  return MARKING_RANK[marking];
}

export function markingLabel(marking: Marking): string {
  return MARKING_LABEL[marking];
}

export function parseMarking(value: string | null | undefined): Marking {
  if (!value || !value.trim()) {
    return "unmarked";
  }
  const normalized = value
    .trim()
    .toLowerCase()
    .replace(/[_\s]+/g, "-")
    .replace(/^tlp:/, "")
    .replace(/^tlp-/, "");
  switch (normalized) {
    case "unmarked":
    case "none":
    case "":
      return "unmarked";
    case "clear":
    case "white":
      return "tlp:clear";
    case "green":
      return "tlp:green";
    case "amber":
    case "yellow":
      return "tlp:amber";
    case "amber+strict":
    case "amber-strict":
    case "amberstrict":
      return "tlp:amber+strict";
    case "red":
      return "tlp:red";
    default:
      return "unmarked";
  }
}

/** Rust `Marking::restrict` — take the more sensitive of the two. */
export function restrictMarking(left: Marking, right: Marking): Marking {
  return markingRank(right) > markingRank(left) ? right : left;
}

export function effectiveMarking(caseMarking: Marking, objectMarking: Marking): Marking {
  return restrictMarking(caseMarking, objectMarking);
}

export function markingExceeds(marking: Marking, ceiling: Marking): boolean {
  return markingRank(marking) > markingRank(ceiling);
}

export function markingFromFields(
  fields: Entity["fields"] | CaseEvent["fields"] | undefined,
): Marking {
  const map = fieldMap(fields);
  return parseMarking(map.marking);
}

export function entityObjectMarking(entity: Entity): Marking {
  return markingFromFields(entity.fields);
}

export function eventObjectMarking(event: CaseEvent): Marking {
  return markingFromFields(event.fields);
}

export function pinKey(kind: DossierSectionKind): keyof DossierPinState {
  switch (kind) {
    case "entity":
      return "entities";
    case "finding":
      return "findings";
    case "hypothesis":
      return "hypotheses";
    case "event":
      return "events";
  }
}

export function isPinned(
  pins: DossierPinState,
  kind: DossierSectionKind,
  id: string,
): boolean {
  return pins[pinKey(kind)].includes(id);
}

export function pinItem(
  pins: DossierPinState,
  kind: DossierSectionKind,
  id: string,
): DossierPinState {
  const key = pinKey(kind);
  if (pins[key].includes(id)) {
    return pins;
  }
  return { ...pins, [key]: [...pins[key], id] };
}

export function unpinItem(
  pins: DossierPinState,
  kind: DossierSectionKind,
  id: string,
): DossierPinState {
  const key = pinKey(kind);
  return { ...pins, [key]: pins[key].filter((item) => item !== id) };
}

export function clearPins(
  pins: DossierPinState,
  kind?: DossierSectionKind,
): DossierPinState {
  if (!kind) {
    return { ...EMPTY_PINS };
  }
  return { ...pins, [pinKey(kind)]: [] };
}

export function pinAllVisible(
  pins: DossierPinState,
  kind: DossierSectionKind,
  ids: string[],
): DossierPinState {
  const key = pinKey(kind);
  const next: string[] = [...pins[key]];
  for (const id of ids) {
    if (!next.includes(id)) {
      next.push(id);
    }
  }
  return { ...pins, [key]: next };
}

export function movePinned(
  pins: DossierPinState,
  kind: DossierSectionKind,
  id: string,
  direction: "up" | "down",
): DossierPinState {
  const key = pinKey(kind);
  const list = [...pins[key]];
  const index = list.indexOf(id);
  if (index < 0) {
    return pins;
  }
  const target = direction === "up" ? index - 1 : index + 1;
  if (target < 0 || target >= list.length) {
    return pins;
  }
  const swap = list[target]!;
  list[target] = list[index]!;
  list[index] = swap;
  return { ...pins, [key]: list };
}

export type BuildDossierInput = {
  title: string;
  summary: string;
  caseId: string;
  caseName: string;
  caseMarking: Marking;
  caseUpdatedAt: string;
  ceiling: Marking;
  pins: DossierPinState;
  entities: Entity[];
  findings: Finding[];
  hypotheses: Hypothesis[];
  events: CaseEvent[];
  sources?: Source[];
  ach?: AchMatrix | null;
  verify?: AuditVerifyReport | null;
};

function shortRef(kind: DossierSectionKind, seq: number): string {
  switch (kind) {
    case "entity":
      return `E-${seq}`;
    case "finding":
      return `F-${seq}`;
    case "hypothesis":
      return `H-${seq}`;
    case "event":
      return `C-${seq}`;
  }
}

function auditStatus(
  verify: AuditVerifyReport | null | undefined,
): "VERIFIED" | "TAMPERED" | "UNKNOWN" {
  if (!verify) {
    return "UNKNOWN";
  }
  return verify.valid ? "VERIFIED" : "TAMPERED";
}

function achSummaryFor(
  hypothesisId: string,
  ach: AchMatrix | null | undefined,
): string | null {
  if (!ach) {
    return null;
  }
  const row = ach.hypotheses.find((item) => item.hypothesis_id === hypothesisId);
  if (!row) {
    return null;
  }
  return `rank ${row.rank} · support ${row.support_score.toFixed(2)} · inconsistency ${row.inconsistency_score.toFixed(2)} · +${row.supports_count}/−${row.refutes_count}/◦${row.neutral_count}`;
}

function redactReason(effective: Marking, ceiling: Marking): string {
  return `effective marking ${markingLabel(effective)} exceeds ceiling ${markingLabel(ceiling)}`;
}

/**
 * Compose a publication-ready dossier from pinned case records.
 * Redacted pin bodies never appear in `included`.
 */
export function buildComposedDossier(input: BuildDossierInput): ComposedDossier {
  const entityById = new Map(input.entities.map((item) => [item.id, item]));
  const findingById = new Map(input.findings.map((item) => [item.id, item]));
  const hypothesisById = new Map(input.hypotheses.map((item) => [item.id, item]));
  const eventById = new Map(input.events.map((item) => [item.id, item]));
  const included: ComposedItem[] = [];
  const redacted: RedactionEntry[] = [];
  const caseMarking = input.caseMarking;

  for (const id of input.pins.entities) {
    const entity = entityById.get(id);
    if (!entity) {
      continue;
    }
    const object = entityObjectMarking(entity);
    const effective = effectiveMarking(caseMarking, object);
    const ref = shortRef("entity", entity.seq);
    if (markingExceeds(effective, input.ceiling)) {
      redacted.push({
        kind: "entity",
        id: entity.id,
        shortRef: ref,
        reason: redactReason(effective, input.ceiling),
      });
      continue;
    }
    included.push({
      kind: "entity",
      id: entity.id,
      shortRef: ref,
      title: entityDisplay(entity),
      body: `${entityKindLabel(entity.kind)} · ${entity.value}`,
      marking: effective,
      provenance: entity.provenance,
      provenanceBadge: provenanceBadge(entity.provenance),
      admiralty: null,
      achSummary: null,
    });
  }

  for (const id of input.pins.findings) {
    const finding = findingById.get(id);
    if (!finding) {
      continue;
    }
    const effective = effectiveMarking(caseMarking, finding.marking);
    const ref = shortRef("finding", finding.seq);
    if (markingExceeds(effective, input.ceiling)) {
      redacted.push({
        kind: "finding",
        id: finding.id,
        shortRef: ref,
        reason: redactReason(effective, input.ceiling),
      });
      continue;
    }
    included.push({
      kind: "finding",
      id: finding.id,
      shortRef: ref,
      title: finding.title,
      body: finding.details?.trim() || "",
      marking: effective,
      provenance: finding.provenance,
      provenanceBadge: provenanceBadge(finding.provenance),
      admiralty: finding.admiralty?.trim() || null,
      achSummary: null,
    });
  }

  for (const id of input.pins.hypotheses) {
    const hypothesis = hypothesisById.get(id);
    if (!hypothesis) {
      continue;
    }
    const effective = effectiveMarking(caseMarking, hypothesis.marking);
    const ref = shortRef("hypothesis", hypothesis.seq);
    if (markingExceeds(effective, input.ceiling)) {
      redacted.push({
        kind: "hypothesis",
        id: hypothesis.id,
        shortRef: ref,
        reason: redactReason(effective, input.ceiling),
      });
      continue;
    }
    included.push({
      kind: "hypothesis",
      id: hypothesis.id,
      shortRef: ref,
      title: hypothesis.title,
      body: hypothesis.statement?.trim() || "",
      marking: effective,
      provenance: hypothesis.provenance,
      provenanceBadge: provenanceBadge(hypothesis.provenance),
      admiralty: null,
      achSummary: achSummaryFor(hypothesis.id, input.ach),
    });
  }

  for (const id of input.pins.events) {
    const event = eventById.get(id);
    if (!event) {
      continue;
    }
    const object = eventObjectMarking(event);
    const effective = effectiveMarking(caseMarking, object);
    const ref = shortRef("event", event.seq);
    if (markingExceeds(effective, input.ceiling)) {
      redacted.push({
        kind: "event",
        id: event.id,
        shortRef: ref,
        reason: redactReason(effective, input.ceiling),
      });
      continue;
    }
    const when = event.started_at?.trim() || event.created_at;
    const description = event.description?.trim() || "";
    included.push({
      kind: "event",
      id: event.id,
      shortRef: ref,
      title: event.title,
      body: description ? `${when} — ${description}` : when,
      marking: effective,
      provenance: event.provenance,
      provenanceBadge: provenanceBadge(event.provenance),
      admiralty: null,
      achSummary: null,
    });
  }

  return {
    title: input.title.trim() || input.caseName,
    summary: input.summary,
    caseName: input.caseName,
    caseId: input.caseId,
    caseMarking,
    ceiling: input.ceiling,
    included,
    redacted,
    auditStatus: auditStatus(input.verify),
    auditHeadHash: input.verify?.head_hash ?? null,
    auditEntryCount: input.verify?.entry_count ?? 0,
    generatedAt: input.caseUpdatedAt,
  };
}

export function sectionLabel(kind: DossierSectionKind): string {
  switch (kind) {
    case "entity":
      return "Entities";
    case "finding":
      return "Findings";
    case "hypothesis":
      return "Hypotheses";
    case "event":
      return "Timeline";
  }
}

export function includedBySection(
  dossier: ComposedDossier,
): Record<DossierSectionKind, ComposedItem[]> {
  const out: Record<DossierSectionKind, ComposedItem[]> = {
    entity: [],
    finding: [],
    hypothesis: [],
    event: [],
  };
  for (const item of dossier.included) {
    out[item.kind].push(item);
  }
  return out;
}
