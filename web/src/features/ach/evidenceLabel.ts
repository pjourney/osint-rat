import type {
  CaseEvent,
  EvidenceKind,
  Finding,
  HypothesisEvidence,
  Marking,
  Source,
} from "../../api/types";
import type { Entity } from "../../api/types";

export type EvidenceCatalog = {
  sources: Source[];
  findings: Finding[];
  entities: Entity[];
  events: CaseEvent[];
};

export type EvidenceMeta = {
  label: string;
  seq: number | null;
  provenance: string;
  admiralty: string | null;
  marking: Marking | null;
};

export function evidenceShortRef(kind: EvidenceKind, seq: number | null): string {
  const prefix =
    kind === "source"
      ? "S"
      : kind === "finding"
        ? "F"
        : kind === "entity"
          ? "E"
          : kind === "event"
            ? "C"
            : "N";
  return seq === null ? `${prefix}-?` : `${prefix}-${seq}`;
}

export function resolveEvidenceMeta(
  kind: EvidenceKind,
  evidenceId: string,
  catalog: EvidenceCatalog,
): EvidenceMeta {
  if (kind === "source") {
    const source = catalog.sources.find((item) => item.id === evidenceId);
    return {
      label: source?.title || source?.url || evidenceId.slice(0, 8),
      seq: source?.seq ?? null,
      provenance: source?.provenance ?? "collected",
      admiralty: source?.admiralty ?? null,
      marking: null,
    };
  }
  if (kind === "finding") {
    const finding = catalog.findings.find((item) => item.id === evidenceId);
    return {
      label: finding?.title || evidenceId.slice(0, 8),
      seq: finding?.seq ?? null,
      provenance: finding?.provenance ?? "analyst",
      admiralty: finding?.admiralty ?? null,
      marking: finding?.marking ?? null,
    };
  }
  if (kind === "entity") {
    const entity = catalog.entities.find((item) => item.id === evidenceId);
    return {
      label: entity?.label?.trim() || entity?.value || evidenceId.slice(0, 8),
      seq: entity?.seq ?? null,
      provenance: entity?.provenance ?? "collected",
      admiralty: null,
      marking: null,
    };
  }
  if (kind === "event") {
    const event = catalog.events.find((item) => item.id === evidenceId);
    return {
      label: event?.title || evidenceId.slice(0, 8),
      seq: event?.seq ?? null,
      provenance: event?.provenance ?? "analyst",
      admiralty: null,
      marking: null,
    };
  }
  return {
    label: evidenceId.slice(0, 8),
    seq: null,
    provenance: "analyst",
    admiralty: null,
    marking: null,
  };
}

export function claimWarningsForEvidence(
  evidenceId: string,
  claims: Array<{
    source_ids: string[];
    finding_ids: string[];
    status: string;
    circular_warnings: string[];
  }>,
): { singleSource: boolean; circular: boolean } {
  let singleSource = false;
  let circular = false;
  for (const claim of claims) {
    const touches =
      claim.source_ids.includes(evidenceId) || claim.finding_ids.includes(evidenceId);
    if (!touches) {
      continue;
    }
    if (claim.status === "single_origin_echo" || claim.status === "uncorroborated") {
      singleSource = true;
    }
    if (claim.circular_warnings.length > 0) {
      circular = true;
    }
  }
  return { singleSource, circular };
}

export function linkKey(link: Pick<HypothesisEvidence, "hypothesis_id" | "evidence_kind" | "evidence_id">): string {
  return `${link.hypothesis_id}:${link.evidence_kind}:${link.evidence_id}`;
}
