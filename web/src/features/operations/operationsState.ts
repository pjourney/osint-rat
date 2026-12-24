/** Pure Mission Control filter / sort helpers (zero side effects). */

import type {
  CaseOperationalSummary,
  Marking,
  OperationsOverviewView,
  RecentAuditActivityItem,
} from "../../api/types";

export type OperationsSortKey =
  | "recent_activity"
  | "attention_priority"
  | "entity_scale"
  | "name";

export type OperationsFilters = {
  search: string;
  marking: Marking | "all";
  needsAttentionOnly: boolean;
};

export const OPERATIONS_SORT_KEYS: readonly OperationsSortKey[] = [
  "recent_activity",
  "attention_priority",
  "entity_scale",
  "name",
] as const;

export const OPERATIONS_CEILINGS: readonly Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
] as const;

export const DEFAULT_OPERATIONS_FILTERS: OperationsFilters = {
  search: "",
  marking: "all",
  needsAttentionOnly: false,
};

/** True when the case has pending proposals, conflicts, watch alerts, or schema violations. */
export function caseNeedsAttention(summary: CaseOperationalSummary): boolean {
  return (
    summary.pending_proposal_count > 0 ||
    summary.open_conflict_count > 0 ||
    summary.triggered_watch_count > 0 ||
    summary.schema_violation_count > 0
  );
}

/** Composite attention score for deterministic priority sorting (higher first). */
export function attentionScore(summary: CaseOperationalSummary): number {
  return (
    summary.triggered_watch_count * 1000 +
    summary.open_conflict_count * 100 +
    summary.pending_proposal_count * 10 +
    summary.schema_violation_count
  );
}

export function filterCases(
  cases: CaseOperationalSummary[],
  filters: OperationsFilters,
): CaseOperationalSummary[] {
  const needle = filters.search.trim().toLocaleLowerCase();
  return cases.filter((summary) => {
    if (filters.marking !== "all" && summary.marking !== filters.marking) {
      return false;
    }
    if (filters.needsAttentionOnly && !caseNeedsAttention(summary)) {
      return false;
    }
    if (!needle) {
      return true;
    }
    const haystack = `${summary.name} ${summary.description}`.toLocaleLowerCase();
    return haystack.includes(needle);
  });
}

export function sortCases(
  cases: CaseOperationalSummary[],
  sortKey: OperationsSortKey,
): CaseOperationalSummary[] {
  const sorted = [...cases];
  sorted.sort((left, right) => {
    switch (sortKey) {
      case "recent_activity": {
        const leftStamp = left.latest_activity_at ?? left.updated_at;
        const rightStamp = right.latest_activity_at ?? right.updated_at;
        const byStamp = rightStamp.localeCompare(leftStamp);
        if (byStamp !== 0) {
          return byStamp;
        }
        break;
      }
      case "attention_priority": {
        const byAttention = attentionScore(right) - attentionScore(left);
        if (byAttention !== 0) {
          return byAttention;
        }
        break;
      }
      case "entity_scale": {
        const byEntities = right.entity_count - left.entity_count;
        if (byEntities !== 0) {
          return byEntities;
        }
        const byLinks = right.relationship_count - left.relationship_count;
        if (byLinks !== 0) {
          return byLinks;
        }
        break;
      }
      case "name":
        break;
    }
    const byName = left.name.toLocaleLowerCase().localeCompare(right.name.toLocaleLowerCase());
    if (byName !== 0) {
      return byName;
    }
    return left.investigation_id.localeCompare(right.investigation_id);
  });
  return sorted;
}

export function prepareCasePortfolio(
  overview: OperationsOverviewView,
  filters: OperationsFilters,
  sortKey: OperationsSortKey,
): CaseOperationalSummary[] {
  return sortCases(filterCases(overview.cases, filters), sortKey);
}

export function filterRecentActivity(
  activity: RecentAuditActivityItem[],
  visibleCaseIds: ReadonlySet<string>,
): RecentAuditActivityItem[] {
  return activity.filter((item) => visibleCaseIds.has(item.investigation_id));
}

export function attentionQueueTotal(overview: OperationsOverviewView): number {
  return (
    overview.kpis.total_pending_proposals +
    overview.kpis.total_open_conflicts +
    overview.kpis.total_triggered_watches
  );
}
