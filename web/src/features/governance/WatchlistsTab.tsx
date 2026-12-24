import { useCallback, useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import type {
  Alert,
  AlertStatus,
  Marking,
  WatchConditionKind,
  WatchEvaluationReport,
  WatchRule,
  WatchSeverity,
} from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import { formatTimestamp } from "../../lib/format";
import {
  CONDITION_KINDS,
  conditionKindLabel,
  defaultCondition,
  describeCondition,
} from "./condition";
import { SeverityPill } from "./SeverityPill";

type Props = {
  client: ApiClient;
  caseId: string;
  caseMarking?: Marking;
  onSelectEntity: (entityId: string) => void;
};

const SEVERITIES: WatchSeverity[] = ["info", "low", "medium", "high", "critical"];
const ALERT_STATUSES: Array<AlertStatus | "all"> = [
  "all",
  "open",
  "acknowledged",
  "resolved",
  "dismissed",
];
const ALERT_SEVERITIES: Array<WatchSeverity | "all"> = [
  "all",
  "critical",
  "high",
  "medium",
  "low",
  "info",
];
const MARKING_OPTIONS: Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];

export function WatchlistsTab({
  client,
  caseId,
  caseMarking = "tlp:clear",
  onSelectEntity,
}: Props) {
  const [watches, setWatches] = useState<WatchRule[]>([]);
  const [alerts, setAlerts] = useState<Alert[]>([]);
  const [statusFilter, setStatusFilter] = useState<AlertStatus | "all">("open");
  const [severityFilter, setSeverityFilter] = useState<WatchSeverity | "all">("all");
  const [autoResolve, setAutoResolve] = useState(false);
  const [evalReport, setEvalReport] = useState<WatchEvaluationReport | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [triageNote, setTriageNote] = useState("");
  const [name, setName] = useState("");
  const [severity, setSeverity] = useState<WatchSeverity>("medium");
  const [conditionKind, setConditionKind] = useState<WatchConditionKind>("oql_match_count");
  const [oqlQuery, setOqlQuery] = useState("kind = domain");
  const [threshold, setThreshold] = useState(1);
  const [cycleDirected, setCycleDirected] = useState(true);
  const [maxCycleLen, setMaxCycleLen] = useState(5);
  const [markingCeiling, setMarkingCeiling] = useState<Marking | "">(
    caseMarking === "unmarked" ? "tlp:clear" : caseMarking,
  );
  const [enabled, setEnabled] = useState(true);

  const reload = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const status = statusFilter === "all" ? undefined : statusFilter;
      const [watchPage, alertPage] = await Promise.all([
        client.listWatches(caseId),
        client.listAlerts(caseId, { status }),
      ]);
      setWatches(watchPage.watches);
      setAlerts(alertPage.alerts);
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to load watches");
    } finally {
      setBusy(false);
    }
  }, [caseId, client, statusFilter]);

  useEffect(() => {
    void reload();
  }, [reload]);

  const filteredAlerts = useMemo(() => {
    if (severityFilter === "all") {
      return alerts;
    }
    return alerts.filter((alert) => alert.severity === severityFilter);
  }, [alerts, severityFilter]);

  const buildCondition = () => {
    const base = defaultCondition(conditionKind);
    switch (base.type) {
      case "oql_match_count":
        return {
          type: "oql_match_count" as const,
          query: oqlQuery.trim() || "kind = domain",
          min_matches: Math.max(1, threshold),
        };
      case "schema_violation":
        return {
          type: "schema_violation" as const,
          min_violations: Math.max(1, threshold),
        };
      case "bridge_detected":
        return {
          type: "bridge_detected" as const,
          min_bridges: Math.max(1, threshold),
        };
      case "cycle_detected":
        return {
          type: "cycle_detected" as const,
          directed: cycleDirected,
          max_cycle_len: Math.min(8, Math.max(2, maxCycleLen)),
          min_cycles: Math.max(1, threshold),
        };
      case "cross_case_pivot":
        return {
          type: "cross_case_pivot" as const,
          min_overlaps: Math.max(1, threshold),
        };
    }
  };

  const onAddWatch = async () => {
    if (!name.trim()) {
      setError("watch rule name is required");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await client.addWatch(caseId, {
        name: name.trim(),
        severity,
        condition: buildCondition(),
        enabled,
        max_marking: markingCeiling || undefined,
      });
      setName("");
      await reload();
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to add watch");
      setBusy(false);
    }
  };

  const onDeleteWatch = async (ruleId: string) => {
    setBusy(true);
    setError(null);
    try {
      await client.deleteWatch(caseId, ruleId);
      await reload();
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to delete watch");
      setBusy(false);
    }
  };

  const onEvaluate = async () => {
    setBusy(true);
    setError(null);
    try {
      const report = await client.evaluateWatches(caseId, {
        auto_resolve: autoResolve,
      });
      setEvalReport(report);
      await reload();
    } catch (err) {
      setError(err instanceof Error ? err.message : "evaluate failed");
      setBusy(false);
    }
  };

  const onTriage = async (
    alertId: string,
    status: Exclude<AlertStatus, "open">,
  ) => {
    setBusy(true);
    setError(null);
    try {
      await client.triageAlert(caseId, alertId, {
        status,
        note: triageNote.trim() || undefined,
      });
      setTriageNote("");
      await reload();
    } catch (err) {
      setError(err instanceof Error ? err.message : "triage failed");
      setBusy(false);
    }
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col" data-testid="watchlists-tab">
      {error && (
        <div
          className="border-b px-4 py-2 text-[12px]"
          style={{ borderColor: "var(--border)", color: "var(--danger)" }}
          data-testid="watchlists-error"
        >
          {error}
        </div>
      )}
      {evalReport && (
        <div
          className="border-b px-4 py-2 text-[12px]"
          style={{
            borderColor: "var(--border)",
            background: "var(--accent-soft)",
            color: "var(--text)",
          }}
          data-testid="watch-eval-banner"
        >
          Evaluated {evalReport.evaluated_rules} · triggered {evalReport.triggered_rules} ·
          created {evalReport.created_alerts} · deduped {evalReport.deduped_alerts} ·
          auto-resolved {evalReport.auto_resolved_alerts}
        </div>
      )}
      <div className="grid min-h-0 flex-1 gap-0 lg:grid-cols-2">
        <section
          className="flex min-h-0 flex-col border-b lg:border-b-0 lg:border-r"
          style={{ borderColor: "var(--border)" }}
        >
          <div
            className="flex flex-wrap items-center justify-between gap-2 border-b px-4 py-2"
            style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
          >
            <h3 className="text-[12px] font-semibold uppercase tracking-wider">
              Watch Rules
            </h3>
            <div className="flex items-center gap-2">
              <label className="flex items-center gap-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
                <input
                  type="checkbox"
                  checked={autoResolve}
                  onChange={(event) => setAutoResolve(event.target.checked)}
                  data-testid="auto-resolve-toggle"
                />
                auto_resolve
              </label>
              <button
                type="button"
                className="rounded-[3px] px-2 py-1 text-[11px] font-medium"
                style={{ background: "var(--accent)", color: "#f4f8ff" }}
                onClick={() => void onEvaluate()}
                disabled={busy}
                data-testid="evaluate-watches"
              >
                Evaluate Watches
              </button>
            </div>
          </div>
          <ul className="min-h-0 flex-1 overflow-auto" data-testid="watch-rule-list">
            {watches.length === 0 && (
              <li className="px-4 py-6 text-[12px]" style={{ color: "var(--text-faint)" }}>
                No watch rules yet.
              </li>
            )}
            {watches.map((rule) => (
              <li
                key={rule.id}
                className="border-b px-4 py-3"
                style={{ borderColor: "var(--border)" }}
                data-testid={`watch-rule-${rule.id}`}
              >
                <div className="flex items-start justify-between gap-2">
                  <div className="min-w-0">
                    <div className="truncate text-[13px] font-medium">{rule.name}</div>
                    <div className="mt-1 flex flex-wrap items-center gap-1.5">
                      <span
                        className="rounded-[2px] px-1.5 py-[1px] text-[10px] uppercase"
                        style={{
                          background: "var(--bg-2)",
                          color: "var(--text-muted)",
                          border: "1px solid var(--border)",
                        }}
                      >
                        {conditionKindLabel(rule.condition.type)}
                      </span>
                      <SeverityPill severity={rule.severity} />
                      {rule.max_marking && <MarkingPill marking={rule.max_marking} />}
                      <span
                        className="text-[10px] uppercase tracking-wide"
                        style={{
                          color: rule.enabled ? "var(--ok)" : "var(--text-faint)",
                        }}
                        data-testid={`watch-enabled-${rule.id}`}
                      >
                        {rule.enabled ? "enabled" : "disabled"}
                      </span>
                    </div>
                    <div
                      className="mt-1 truncate text-[11px]"
                      style={{ color: "var(--text-muted)" }}
                    >
                      {describeCondition(rule.condition)}
                    </div>
                  </div>
                  <button
                    type="button"
                    className="shrink-0 rounded-[3px] px-2 py-1 text-[11px]"
                    style={{
                      border: "1px solid var(--border)",
                      color: "var(--danger)",
                    }}
                    onClick={() => void onDeleteWatch(rule.id)}
                    disabled={busy}
                    data-testid={`delete-watch-${rule.id}`}
                  >
                    Delete
                  </button>
                </div>
              </li>
            ))}
          </ul>
          <form
            className="space-y-2 border-t px-4 py-3"
            style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
            onSubmit={(event) => {
              event.preventDefault();
              void onAddWatch();
            }}
            data-testid="add-watch-form"
          >
            <div className="text-[11px] font-semibold uppercase tracking-wider">
              Add Watch Rule
            </div>
            <input
              className="w-full rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px]"
              style={{ borderColor: "var(--border)" }}
              placeholder="Rule name"
              value={name}
              onChange={(event) => setName(event.target.value)}
              data-testid="watch-name"
            />
            <div className="grid grid-cols-2 gap-2">
              <select
                className="rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px]"
                style={{ borderColor: "var(--border)" }}
                value={severity}
                onChange={(event) => setSeverity(event.target.value as WatchSeverity)}
                data-testid="watch-severity"
              >
                {SEVERITIES.map((item) => (
                  <option key={item} value={item}>
                    {item}
                  </option>
                ))}
              </select>
              <select
                className="rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px]"
                style={{ borderColor: "var(--border)" }}
                value={conditionKind}
                onChange={(event) =>
                  setConditionKind(event.target.value as WatchConditionKind)
                }
                data-testid="watch-condition-kind"
              >
                {CONDITION_KINDS.map((item) => (
                  <option key={item.kind} value={item.kind}>
                    {item.label}
                  </option>
                ))}
              </select>
            </div>
            {conditionKind === "oql_match_count" && (
              <input
                className="w-full rounded-[3px] border bg-transparent px-2 py-1.5 font-mono text-[12px]"
                style={{ borderColor: "var(--border)" }}
                value={oqlQuery}
                onChange={(event) => setOqlQuery(event.target.value)}
                data-testid="watch-oql-query"
              />
            )}
            <div className="grid grid-cols-2 gap-2">
              <label className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                Threshold
                <input
                  type="number"
                  min={1}
                  className="mt-1 w-full rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px]"
                  style={{ borderColor: "var(--border)" }}
                  value={threshold}
                  onChange={(event) => setThreshold(Number(event.target.value) || 1)}
                  data-testid="watch-threshold"
                />
              </label>
              <label className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                Marking ceiling
                <select
                  className="mt-1 w-full rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px]"
                  style={{ borderColor: "var(--border)" }}
                  value={markingCeiling}
                  onChange={(event) =>
                    setMarkingCeiling(event.target.value as Marking | "")
                  }
                  data-testid="watch-marking"
                >
                  <option value="">case default</option>
                  {MARKING_OPTIONS.map((marking) => (
                    <option key={marking} value={marking}>
                      {marking.toUpperCase()}
                    </option>
                  ))}
                </select>
              </label>
            </div>
            {conditionKind === "cycle_detected" && (
              <div className="flex flex-wrap items-center gap-3 text-[11px]">
                <label className="flex items-center gap-1">
                  <input
                    type="checkbox"
                    checked={cycleDirected}
                    onChange={(event) => setCycleDirected(event.target.checked)}
                    data-testid="watch-cycle-directed"
                  />
                  directed
                </label>
                <label className="flex items-center gap-1">
                  max_cycle_len
                  <input
                    type="number"
                    min={2}
                    max={8}
                    className="w-16 rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
                    style={{ borderColor: "var(--border)" }}
                    value={maxCycleLen}
                    onChange={(event) => setMaxCycleLen(Number(event.target.value) || 5)}
                    data-testid="watch-max-cycle-len"
                  />
                </label>
              </div>
            )}
            <label className="flex items-center gap-1 text-[11px]">
              <input
                type="checkbox"
                checked={enabled}
                onChange={(event) => setEnabled(event.target.checked)}
                data-testid="watch-enabled"
              />
              enabled
            </label>
            <button
              type="submit"
              className="rounded-[3px] px-3 py-1.5 text-[12px] font-medium"
              style={{ background: "var(--accent)", color: "#f4f8ff" }}
              disabled={busy}
              data-testid="add-watch-submit"
            >
              Add Watch Rule
            </button>
          </form>
        </section>
        <section className="flex min-h-0 flex-col">
          <div
            className="flex flex-wrap items-end justify-between gap-2 border-b px-4 py-2"
            style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
          >
            <h3 className="text-[12px] font-semibold uppercase tracking-wider">
              Alert Queue
            </h3>
            <div className="flex flex-wrap gap-2">
              <select
                className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--border)" }}
                value={statusFilter}
                onChange={(event) =>
                  setStatusFilter(event.target.value as AlertStatus | "all")
                }
                data-testid="alert-status-filter"
              >
                {ALERT_STATUSES.map((status) => (
                  <option key={status} value={status}>
                    status: {status}
                  </option>
                ))}
              </select>
              <select
                className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--border)" }}
                value={severityFilter}
                onChange={(event) =>
                  setSeverityFilter(event.target.value as WatchSeverity | "all")
                }
                data-testid="alert-severity-filter"
              >
                {ALERT_SEVERITIES.map((item) => (
                  <option key={item} value={item}>
                    severity: {item}
                  </option>
                ))}
              </select>
            </div>
          </div>
          <div className="border-b px-4 py-2" style={{ borderColor: "var(--border)" }}>
            <input
              className="w-full rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px]"
              style={{ borderColor: "var(--border)" }}
              placeholder="Optional analyst note for triage"
              value={triageNote}
              onChange={(event) => setTriageNote(event.target.value)}
              data-testid="triage-note"
            />
          </div>
          <ul className="min-h-0 flex-1 overflow-auto" data-testid="alert-queue">
            {filteredAlerts.length === 0 && (
              <li className="px-4 py-6 text-[12px]" style={{ color: "var(--text-faint)" }}>
                No alerts for this filter.
              </li>
            )}
            {filteredAlerts.map((alert) => (
              <li
                key={alert.id}
                className="border-b px-4 py-3"
                style={{ borderColor: "var(--border)" }}
                data-testid={`alert-${alert.id}`}
              >
                <div className="flex flex-wrap items-center gap-1.5">
                  <SeverityPill severity={alert.severity} />
                  <ProvenanceBadge provenance={alert.provenance} />
                  <span
                    className="rounded-[2px] px-1.5 py-[1px] text-[10px] uppercase"
                    style={{
                      background: "var(--bg-2)",
                      color: "var(--text-muted)",
                      border: "1px solid var(--border)",
                    }}
                  >
                    {alert.status}
                  </span>
                  <span className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                    {alert.fingerprint.slice(0, 12)}
                  </span>
                </div>
                <div className="mt-1 text-[13px] font-medium">{alert.title}</div>
                <div className="mt-0.5 text-[11px]" style={{ color: "var(--text-muted)" }}>
                  {alert.summary}
                </div>
                <div className="mt-1 text-[10px]" style={{ color: "var(--text-faint)" }}>
                  {alert.rule_name} · {formatTimestamp(alert.created_at)}
                </div>
                {alert.matched_entity_ids.length > 0 && (
                  <div className="mt-2 flex flex-wrap gap-1">
                    {alert.matched_entity_ids.map((entityId) => (
                      <button
                        key={entityId}
                        type="button"
                        className="mono rounded-[2px] px-1.5 py-[1px] text-[10px]"
                        style={{
                          border: "1px solid var(--border)",
                          color: "var(--accent)",
                        }}
                        onClick={() => onSelectEntity(entityId)}
                        data-testid={`alert-entity-${entityId}`}
                      >
                        {entityId.slice(0, 8)}
                      </button>
                    ))}
                  </div>
                )}
                {alert.status === "open" || alert.status === "acknowledged" ? (
                  <div className="mt-2 flex flex-wrap gap-1">
                    {alert.status === "open" && (
                      <button
                        type="button"
                        className="rounded-[3px] px-2 py-1 text-[11px]"
                        style={{ border: "1px solid var(--border)" }}
                        onClick={() => void onTriage(alert.id, "acknowledged")}
                        disabled={busy}
                        data-testid={`ack-alert-${alert.id}`}
                      >
                        Acknowledge
                      </button>
                    )}
                    <button
                      type="button"
                      className="rounded-[3px] px-2 py-1 text-[11px]"
                      style={{ border: "1px solid var(--border)", color: "var(--ok)" }}
                      onClick={() => void onTriage(alert.id, "resolved")}
                      disabled={busy}
                      data-testid={`resolve-alert-${alert.id}`}
                    >
                      Resolve
                    </button>
                    <button
                      type="button"
                      className="rounded-[3px] px-2 py-1 text-[11px]"
                      style={{ border: "1px solid var(--border)", color: "var(--danger)" }}
                      onClick={() => void onTriage(alert.id, "dismissed")}
                      disabled={busy}
                      data-testid={`dismiss-alert-${alert.id}`}
                    >
                      Dismiss
                    </button>
                  </div>
                ) : null}
              </li>
            ))}
          </ul>
        </section>
      </div>
    </div>
  );
}
