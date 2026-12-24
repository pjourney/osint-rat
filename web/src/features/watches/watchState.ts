import type {
  Alert,
  AlertStatus,
  WatchCondition,
  WatchConditionKind,
  WatchRule,
  WatchSeverity,
} from "../../api/types";

export type AlertStatusFilter = AlertStatus | "all";
export type AlertSeverityFilter = WatchSeverity | "all";

export type WatchTriageKpis = {
  openAlerts: number;
  acknowledgedAlerts: number;
  resolvedOrDismissed: number;
  activeRules: number;
};

export type WatchConditionDraft = {
  kind: WatchConditionKind;
  query: string;
  threshold: number;
  cycleDirected: boolean;
  maxCycleLen: number;
};

export type WatchConditionValidation =
  | { ok: true; condition: WatchCondition }
  | { ok: false; error: string };

const SEVERITY_RANK: Record<WatchSeverity, number> = {
  critical: 5,
  high: 4,
  medium: 3,
  low: 2,
  info: 1,
};

const STATUS_RANK: Record<AlertStatus, number> = {
  open: 0,
  acknowledged: 1,
  resolved: 2,
  dismissed: 3,
};

export const ALERT_STATUS_FILTERS: AlertStatusFilter[] = [
  "all",
  "open",
  "acknowledged",
  "resolved",
  "dismissed",
];

export const ALERT_SEVERITY_FILTERS: AlertSeverityFilter[] = [
  "all",
  "critical",
  "high",
  "medium",
  "low",
  "info",
];

export const WATCH_SEVERITIES: WatchSeverity[] = [
  "info",
  "low",
  "medium",
  "high",
  "critical",
];

export const MIN_CYCLE_LEN = 2;
export const MAX_CYCLE_LEN = 8;

/** KPI strip counts for the triage studio header. */
export function computeWatchTriageKpis(
  alerts: Alert[],
  rules: WatchRule[],
): WatchTriageKpis {
  let openAlerts = 0;
  let acknowledgedAlerts = 0;
  let resolvedOrDismissed = 0;
  for (const alert of alerts) {
    if (alert.status === "open") {
      openAlerts += 1;
    } else if (alert.status === "acknowledged") {
      acknowledgedAlerts += 1;
    } else {
      resolvedOrDismissed += 1;
    }
  }
  return {
    openAlerts,
    acknowledgedAlerts,
    resolvedOrDismissed,
    activeRules: rules.filter((rule) => rule.enabled).length,
  };
}

/** Filter alerts by status, severity, and free-text query. */
export function filterAlerts(
  alerts: Alert[],
  status: AlertStatusFilter,
  severity: AlertSeverityFilter,
  query: string,
): Alert[] {
  const needle = query.trim().toLowerCase();
  return alerts.filter((alert) => {
    if (status !== "all" && alert.status !== status) {
      return false;
    }
    if (severity !== "all" && alert.severity !== severity) {
      return false;
    }
    if (!needle) {
      return true;
    }
    const haystack = [
      alert.title,
      alert.summary,
      alert.rule_name,
      alert.fingerprint,
      alert.triage_note ?? "",
      ...alert.matched_entity_ids,
    ]
      .join(" ")
      .toLowerCase();
    return haystack.includes(needle);
  });
}

/**
 * Deterministic priority sort:
 * severity desc → Open before Acknowledged before Resolved/Dismissed → newest first → id.
 */
export function sortAlertsByPriority(alerts: Alert[]): Alert[] {
  return [...alerts].sort((left, right) => {
    const severityDelta =
      (SEVERITY_RANK[right.severity] ?? 0) - (SEVERITY_RANK[left.severity] ?? 0);
    if (severityDelta !== 0) {
      return severityDelta;
    }
    const statusDelta =
      (STATUS_RANK[left.status] ?? 99) - (STATUS_RANK[right.status] ?? 99);
    if (statusDelta !== 0) {
      return statusDelta;
    }
    if (left.created_at !== right.created_at) {
      return left.created_at < right.created_at ? 1 : -1;
    }
    if (left.id === right.id) {
      return 0;
    }
    return left.id < right.id ? -1 : 1;
  });
}

export function createDefaultConditionDraft(
  kind: WatchConditionKind = "oql_match_count",
): WatchConditionDraft {
  return {
    kind,
    query: "kind = domain",
    threshold: 1,
    cycleDirected: true,
    maxCycleLen: 5,
  };
}

/** Validate a condition-builder draft against every WatchCondition variant. */
export function validateWatchConditionDraft(
  draft: WatchConditionDraft,
): WatchConditionValidation {
  const threshold = Math.trunc(draft.threshold);
  if (!Number.isFinite(threshold) || threshold < 1) {
    return { ok: false, error: "threshold must be an integer >= 1" };
  }
  switch (draft.kind) {
    case "oql_match_count": {
      const query = draft.query.trim();
      if (!query) {
        return { ok: false, error: "OQL query must not be empty" };
      }
      return {
        ok: true,
        condition: {
          type: "oql_match_count",
          query,
          min_matches: threshold,
        },
      };
    }
    case "schema_violation":
      return {
        ok: true,
        condition: { type: "schema_violation", min_violations: threshold },
      };
    case "bridge_detected":
      return {
        ok: true,
        condition: { type: "bridge_detected", min_bridges: threshold },
      };
    case "cycle_detected": {
      const maxCycleLen = Math.trunc(draft.maxCycleLen);
      if (
        !Number.isFinite(maxCycleLen) ||
        maxCycleLen < MIN_CYCLE_LEN ||
        maxCycleLen > MAX_CYCLE_LEN
      ) {
        return {
          ok: false,
          error: `max_cycle_len must be in ${MIN_CYCLE_LEN}..=${MAX_CYCLE_LEN}`,
        };
      }
      return {
        ok: true,
        condition: {
          type: "cycle_detected",
          directed: draft.cycleDirected,
          max_cycle_len: maxCycleLen,
          min_cycles: threshold,
        },
      };
    }
    case "cross_case_pivot":
      return {
        ok: true,
        condition: { type: "cross_case_pivot", min_overlaps: threshold },
      };
  }
}

export function validateWatchRuleName(name: string): string | null {
  const trimmed = name.trim();
  if (!trimmed) {
    return "watch rule name must not be empty";
  }
  if ([...trimmed].length > 120) {
    return "watch rule name must be at most 120 characters";
  }
  return null;
}

export function formatEvaluationSummary(report: {
  evaluated_rules: number;
  created_alerts: number;
  deduped_alerts: number;
  triggered_rules?: number;
  auto_resolved_alerts?: number;
}): string {
  const parts = [
    `Evaluated ${report.evaluated_rules}`,
    `new alerts ${report.created_alerts}`,
    `duplicates suppressed ${report.deduped_alerts}`,
  ];
  if (typeof report.triggered_rules === "number") {
    parts.splice(1, 0, `triggered ${report.triggered_rules}`);
  }
  if (typeof report.auto_resolved_alerts === "number") {
    parts.push(`auto-resolved ${report.auto_resolved_alerts}`);
  }
  return parts.join(" · ");
}
