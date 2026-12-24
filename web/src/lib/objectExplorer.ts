/** Pure Object Explorer helpers for the Gotham Entity Inspector. */

import type {
  CorroborationClaim,
  CorroborationReport,
  Entity,
  PredictedLink,
  PropertyAssertion,
  PropertyConflict,
  Source,
} from "../api/types";
import { provenanceBadge } from "../api/client";

export type ExplorerTab = "properties" | "connections" | "evidence";

export type PropertyAssertionHistoryRow = {
  id: string;
  key: string;
  value: string;
  provenanceBadge: "COL" | "EXT" | "ANL" | "AI";
  provenance: string;
  sourceId: string | null;
  observedAt: string;
  validFrom: string | null;
  isActive: boolean;
  admiralty: string | null;
};

export type PropertyAssertionHistoryGroup = {
  key: string;
  hasConflict: boolean;
  assertions: PropertyAssertionHistoryRow[];
};

export type AdmiraltySummary = {
  grades: Array<{ sourceId: string; reference: string; title: string; grade: string | null }>;
  strongest: string | null;
};

const GRADE_RE = /^[A-F][1-6]$/i;

function gradeRank(grade: string): number {
  const normalized = grade.trim().toUpperCase();
  const reliability = "ABCDEF".indexOf(normalized.charAt(0));
  const credibility = Number(normalized.charAt(1));
  if (reliability < 0 || Number.isNaN(credibility)) {
    return -1;
  }
  return (5 - reliability) * 10 + (6 - credibility);
}

/** Group assertions by key with conflict flags (active value disagreement). */
export function groupPropertyAssertionHistory(
  assertions: PropertyAssertion[],
  conflicts: PropertyConflict[] = [],
): PropertyAssertionHistoryGroup[] {
  const conflictKeys = new Set(conflicts.map((conflict) => conflict.key));
  if (conflictKeys.size === 0) {
    const activeByKey = new Map<string, Set<string>>();
    for (const assertion of assertions) {
      if (assertion.superseded_at) {
        continue;
      }
      const values = activeByKey.get(assertion.key) ?? new Set<string>();
      values.add(assertion.value);
      activeByKey.set(assertion.key, values);
    }
    for (const [key, values] of activeByKey) {
      if (values.size >= 2) {
        conflictKeys.add(key);
      }
    }
  }
  const byKey = new Map<string, PropertyAssertion[]>();
  for (const assertion of assertions) {
    const list = byKey.get(assertion.key) ?? [];
    list.push(assertion);
    byKey.set(assertion.key, list);
  }
  const keys = Array.from(byKey.keys()).sort((left, right) => left.localeCompare(right));
  return keys.map((key) => {
    const rows = (byKey.get(key) ?? [])
      .slice()
      .sort((left, right) => {
        const byTime = right.asserted_at.localeCompare(left.asserted_at);
        if (byTime !== 0) {
          return byTime;
        }
        return left.id.localeCompare(right.id);
      })
      .map((assertion) => ({
        id: assertion.id,
        key: assertion.key,
        value: assertion.value,
        provenanceBadge: provenanceBadge(assertion.provenance),
        provenance: assertion.provenance,
        sourceId: assertion.source_id ?? null,
        observedAt: assertion.asserted_at,
        validFrom: assertion.valid_from ?? null,
        isActive: !assertion.superseded_at,
        admiralty: assertion.admiralty ?? null,
      }));
    return {
      key,
      hasConflict: conflictKeys.has(key),
      assertions: rows,
    };
  });
}

/** Summarize entity-linked Admiralty grades from sources (and assertion source_ids). */
export function summarizeAdmiralty(
  entity: Entity,
  sources: Source[],
  assertions: PropertyAssertion[] = [],
): AdmiraltySummary {
  const sourceIds = new Set(entity.source_ids);
  for (const assertion of assertions) {
    if (assertion.source_id) {
      sourceIds.add(assertion.source_id);
    }
  }
  const byId = new Map(sources.map((source) => [source.id, source]));
  const grades: AdmiraltySummary["grades"] = [];
  let strongest: string | null = null;
  let strongestRank = -1;
  for (const sourceId of Array.from(sourceIds).sort()) {
    const source = byId.get(sourceId);
    if (!source) {
      continue;
    }
    const grade =
      source.admiralty && GRADE_RE.test(source.admiralty.trim())
        ? source.admiralty.trim().toUpperCase()
        : null;
    grades.push({
      sourceId: source.id,
      reference: `S-${source.seq}`,
      title: source.title,
      grade,
    });
    if (grade) {
      const rank = gradeRank(grade);
      if (rank > strongestRank) {
        strongestRank = rank;
        strongest = grade;
      }
    }
  }
  grades.sort((left, right) => left.reference.localeCompare(right.reference));
  return { grades, strongest };
}

/** Filter case corroboration down to claims for one entity. */
export function filterEntityCorroboration(
  report: CorroborationReport | null,
  entityId: string,
): {
  claims: CorroborationClaim[];
  corroborated: number;
  singleOriginEcho: number;
  uncorroborated: number;
  circularWarningCount: number;
} {
  if (!report) {
    return {
      claims: [],
      corroborated: 0,
      singleOriginEcho: 0,
      uncorroborated: 0,
      circularWarningCount: 0,
    };
  }
  const claims = report.claims.filter((claim) => claim.entity_id === entityId);
  let corroborated = 0;
  let singleOriginEcho = 0;
  let uncorroborated = 0;
  let circularWarningCount = 0;
  for (const claim of claims) {
    if (claim.status === "corroborated") {
      corroborated += 1;
    } else if (claim.status === "single_origin_echo") {
      singleOriginEcho += 1;
    } else {
      uncorroborated += 1;
    }
    circularWarningCount += claim.circular_warnings.length;
  }
  return {
    claims,
    corroborated,
    singleOriginEcho,
    uncorroborated,
    circularWarningCount,
  };
}

/** Normalize a predicted lead so the "other" endpoint is relative to `entityId`. */
export function predictedLeadCounterpart(
  lead: PredictedLink,
  entityId: string,
): { id: string; label: string; kind: string } {
  if (lead.from_id === entityId) {
    return { id: lead.to_id, label: lead.to_label, kind: lead.to_kind };
  }
  return { id: lead.from_id, label: lead.from_label, kind: lead.from_kind };
}

export function copyTextToClipboard(text: string): Promise<boolean> {
  if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
    return navigator.clipboard
      .writeText(text)
      .then(() => true)
      .catch(() => fallbackCopy(text));
  }
  return Promise.resolve(fallbackCopy(text));
}

function fallbackCopy(text: string): boolean {
  if (typeof document === "undefined") {
    return false;
  }
  const area = document.createElement("textarea");
  area.value = text;
  area.setAttribute("readonly", "true");
  area.style.position = "fixed";
  area.style.left = "-9999px";
  document.body.appendChild(area);
  area.select();
  let ok = false;
  try {
    ok = document.execCommand("copy");
  } catch {
    ok = false;
  }
  document.body.removeChild(area);
  return ok;
}
