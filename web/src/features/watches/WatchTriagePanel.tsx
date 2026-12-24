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
  describeCondition,
} from "../governance/condition";
import { SeverityPill } from "../governance/SeverityPill";
import {
  ALERT_SEVERITY_FILTERS,
  ALERT_STATUS_FILTERS,
  WATCH_SEVERITIES,
  computeWatchTriageKpis,
  createDefaultConditionDraft,
  filterAlerts,
  formatEvaluationSummary,
  sortAlertsByPriority,
  validateWatchConditionDraft,
  validateWatchRuleName,
  type AlertSeverityFilter,
  type AlertStatusFilter,
} from "./watchState";

type Props = {
  client: ApiClient;
  caseId: string;
  caseMarking?: Marking;
  onSelectEntity: (entityId: string) => void;
};

const MARKING_OPTIONS: Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];

export function WatchTriagePanel({
  client,
  caseId,
  caseMarking = "tlp:clear",
  onSelectEntity,
}: Props) {
  const [watches, setWatches] = useState<WatchRule[]>([]);
  const [alerts, setAlerts] = useState<Alert[]>([]);
  const [statusFilter, setStatusFilter] = useState<AlertStatusFilter>("all");
  const [severityFilter, setSeverityFilter] = useState<AlertSeverityFilter>("all");
  const [textQuery, setTextQuery] = useState("");
  const [autoResolve, setAutoResolve] = useState(false);
  const [evalReport, setEvalReport] = useState<WatchEvaluationReport | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [triageNotes, setTriageNotes] = useState<Record<string, string>>({});
  const [name, setName] = useState("");
  const [severity, setSeverity] = useState<WatchSeverity>("medium");
  const [draft, setDraft] = useState(() => createDefaultConditionDraft());
  const [markingCeiling, setMarkingCeiling] = useState<Marking | "">(
    caseMarking === "unmarked" ? "tlp:clear" : caseMarking,
  );
  const [enabled, setEnabled] = useState(true);

  const reload = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const [watchPage, alertPage] = await Promise.all([
        client.listWatches(caseId),
        client.listAlerts(caseId),
      ]);
      setWatches(watchPage.watches);
      setAlerts(alertPage.alerts);
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to load watches");
    } finally {
      setBusy(false);
    }
  }, [caseId, client]);

  useEffect(() => {
    void reload();
  }, [reload]);

  const kpis = useMemo(() => computeWatchTriageKpis(alerts, watches), [alerts, watches]);

  const queue = useMemo(
    () =>
      sortAlertsByPriority(
        filterAlerts(alerts, statusFilter, severityFilter, textQuery),
      ),
    [alerts, severityFilter, statusFilter, textQuery],
  );

  const onAddWatch = async () => {
    const nameError = validateWatchRuleName(name);
    if (nameError) {
      setError(nameError);
      return;
    }
    const validated = validateWatchConditionDraft(draft);
    if (!validated.ok) {
      setError(validated.error);
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await client.addWatch(caseId, {
        name: name.trim(),
        severity,
        condition: validated.condition,
        enabled,
        max_marking: markingCeiling || undefined,
      });
      setName("");
      setDraft(createDefaultConditionDraft(draft.kind));
      await reload();
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to add watch");
      setBusy(false);
    }
  };

  const onToggleWatch = async (rule: WatchRule) => {
    setBusy(true);
    setError(null);
    try {
      await client.updateWatch(caseId, rule.id, { enabled: !rule.enabled });
      await reload();
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to toggle watch");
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
      const note = (triageNotes[alertId] ?? "").trim();
      await client.triageAlert(caseId, alertId, {
        status,
        note: note || undefined,
      });
      setTriageNotes((current) => {
        const next = { ...current };
        delete next[alertId];
        return next;
      });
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
      <div
        className="flex flex-wrap items-center justify-between gap-3 border-b px-4 py-3"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
        data-testid="watch-kpi-strip"
      >
        <div className="flex flex-wrap gap-2">
          <Kpi label="Open Alerts" value={kpis.openAlerts} tone="warn" />
          <Kpi label="Acknowledged" value={kpis.acknowledgedAlerts} />
          <Kpi label="Resolved / Dismissed" value={kpis.resolvedOrDismissed} tone="ok" />
          <Kpi label="Active Rules" value={kpis.activeRules} />
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <label
            className="flex items-center gap-1 text-[11px]"
            style={{ color: "var(--text-muted)" }}
          >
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
            className="rounded-[3px] px-2.5 py-1.5 text-[11px] font-medium"
            style={{ background: "var(--accent)", color: "#f4f8ff" }}
            onClick={() => void onEvaluate()}
            disabled={busy}
            data-testid="evaluate-watches"
          >
            Evaluate Passive Watches
          </button>
        </div>
      </div>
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
          {formatEvaluationSummary(evalReport)}
        </div>
      )}
      <div className="grid min-h-0 flex-1 gap-0 lg:grid-cols-2">
        <section
          className="flex min-h-0 flex-col border-b lg:border-b-0 lg:border-r"
          style={{ borderColor: "var(--border)" }}
        >
          <div
            className="border-b px-4 py-2"
            style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
          >
            <h3 className="text-[12px] font-semibold uppercase tracking-wider">
              Passive Watch Rule Builder &amp; Roster
            </h3>
          </div>
          <ul className="min-h-0 flex-1 overflow-auto" data-testid="watch-rule-list">
            {watches.length === 0 && (
              <li className="px-4 py-6 text-[12px]" style={{ color: "var(--text-faint)" }}>
                No watch rules yet.
              </li>
            )}
            {watches.map((watchRule) => (
              <li
                key={watchRule.id}
                className="border-b px-4 py-3"
                style={{ borderColor: "var(--border)" }}
                data-testid={`watch-rule-${watchRule.id}`}
              >
                <div className="flex items-start justify-between gap-2">
                  <div className="min-w-0">
                    <div className="truncate text-[13px] font-medium">{watchRule.name}</div>
                    <div className="mt-1 flex flex-wrap items-center gap-1.5">
                      <span
                        className="rounded-[2px] px-1.5 py-[1px] text-[10px] uppercase"
                        style={{
                          background: "var(--bg-2)",
                          color: "var(--text-muted)",
                          border: "1px solid var(--border)",
                        }}
                      >
                        {conditionKindLabel(watchRule.condition.type)}
                      </span>
                      <SeverityPill severity={watchRule.severity} />
                      {watchRule.max_marking && (
                        <MarkingPill marking={watchRule.max_marking} />
                      )}
                      <span
                        className="text-[10px] uppercase tracking-wide"
                        style={{
                          color: watchRule.enabled ? "var(--ok)" : "var(--text-faint)",
                        }}
                        data-testid={`watch-enabled-${watchRule.id}`}
                      >
                        {watchRule.enabled ? "enabled" : "disabled"}
                      </span>
                    </div>
                    <div
                      className="mt-1 truncate text-[11px]"
                      style={{ color: "var(--text-muted)" }}
                    >
                      {describeCondition(watchRule.condition)}
                    </div>
                  </div>
                  <div className="flex shrink-0 flex-col gap-1">
                    <button
                      type="button"
                      className="rounded-[3px] px-2 py-1 text-[11px]"
                      style={{ border: "1px solid var(--border)" }}
                      onClick={() => void onToggleWatch(watchRule)}
                      disabled={busy}
                      data-testid={`toggle-watch-${watchRule.id}`}
                    >
                      {watchRule.enabled ? "Disable" : "Enable"}
                    </button>
                    <button
                      type="button"
                      className="rounded-[3px] px-2 py-1 text-[11px]"
                      style={{
                        border: "1px solid var(--border)",
                        color: "var(--danger)",
                      }}
                      onClick={() => void onDeleteWatch(watchRule.id)}
                      disabled={busy}
                      data-testid={`delete-watch-${watchRule.id}`}
                    >
                      Delete
                    </button>
                  </div>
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
                {WATCH_SEVERITIES.map((item) => (
                  <option key={item} value={item}>
                    {item}
                  </option>
                ))}
              </select>
              <select
                className="rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px]"
                style={{ borderColor: "var(--border)" }}
                value={draft.kind}
                onChange={(event) =>
                  setDraft(
                    createDefaultConditionDraft(event.target.value as WatchConditionKind),
                  )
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
            {draft.kind === "oql_match_count" && (
              <input
                className="w-full rounded-[3px] border bg-transparent px-2 py-1.5 font-mono text-[12px]"
                style={{ borderColor: "var(--border)" }}
                value={draft.query}
                onChange={(event) =>
                  setDraft((current) => ({ ...current, query: event.target.value }))
                }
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
                  value={draft.threshold}
                  onChange={(event) =>
                    setDraft((current) => ({
                      ...current,
                      threshold: Number(event.target.value) || 1,
                    }))
                  }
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
            {draft.kind === "cycle_detected" && (
              <div className="flex flex-wrap items-center gap-3 text-[11px]">
                <label className="flex items-center gap-1">
                  <input
                    type="checkbox"
                    checked={draft.cycleDirected}
                    onChange={(event) =>
                      setDraft((current) => ({
                        ...current,
                        cycleDirected: event.target.checked,
                      }))
                    }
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
                    value={draft.maxCycleLen}
                    onChange={(event) =>
                      setDraft((current) => ({
                        ...current,
                        maxCycleLen: Number(event.target.value) || 5,
                      }))
                    }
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
              Alert Triage Queue
            </h3>
            <div className="flex flex-wrap gap-2">
              <select
                className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--border)" }}
                value={statusFilter}
                onChange={(event) =>
                  setStatusFilter(event.target.value as AlertStatusFilter)
                }
                data-testid="alert-status-filter"
              >
                {ALERT_STATUS_FILTERS.map((status) => (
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
                  setSeverityFilter(event.target.value as AlertSeverityFilter)
                }
                data-testid="alert-severity-filter"
              >
                {ALERT_SEVERITY_FILTERS.map((item) => (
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
              placeholder="Filter alerts by title, rule, note, fingerprint…"
              value={textQuery}
              onChange={(event) => setTextQuery(event.target.value)}
              data-testid="alert-text-filter"
            />
          </div>
          <ul className="min-h-0 flex-1 overflow-auto" data-testid="alert-queue">
            {queue.length === 0 && (
              <li className="px-4 py-6 text-[12px]" style={{ color: "var(--text-faint)" }}>
                No alerts for this filter.
              </li>
            )}
            {queue.map((item) => (
              <li
                key={item.id}
                className="border-b px-4 py-3"
                style={{ borderColor: "var(--border)" }}
                data-testid={`alert-${item.id}`}
              >
                <div className="flex flex-wrap items-center gap-1.5">
                  <SeverityPill severity={item.severity} />
                  <ProvenanceBadge provenance={item.provenance} />
                  <span
                    className="rounded-[2px] px-1.5 py-[1px] text-[10px] uppercase"
                    style={{
                      background: "var(--bg-2)",
                      color: "var(--text-muted)",
                      border: "1px solid var(--border)",
                    }}
                    data-testid={`alert-status-${item.id}`}
                  >
                    {item.status}
                  </span>
                  <span className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                    {item.fingerprint.slice(0, 12)}
                  </span>
                </div>
                <div className="mt-1 text-[13px] font-medium">{item.title}</div>
                <div className="mt-0.5 text-[11px]" style={{ color: "var(--text-muted)" }}>
                  {item.summary}
                </div>
                <div className="mt-1 text-[10px]" style={{ color: "var(--text-faint)" }}>
                  {item.rule_name} · {formatTimestamp(item.created_at)}
                </div>
                {item.matched_entity_ids.length > 0 && (
                  <div className="mt-2 flex flex-wrap gap-1">
                    {item.matched_entity_ids.map((entityId) => (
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
                        Inspect Entity {entityId.slice(0, 8)}
                      </button>
                    ))}
                  </div>
                )}
                {item.status === "open" || item.status === "acknowledged" ? (
                  <div className="mt-2 space-y-2">
                    <input
                      className="w-full rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px]"
                      style={{ borderColor: "var(--border)" }}
                      placeholder="Analyst triage note / rationale"
                      value={triageNotes[item.id] ?? ""}
                      onChange={(event) =>
                        setTriageNotes((current) => ({
                          ...current,
                          [item.id]: event.target.value,
                        }))
                      }
                      data-testid={`triage-note-${item.id}`}
                    />
                    <div className="flex flex-wrap gap-1">
                      {item.status === "open" && (
                        <button
                          type="button"
                          className="rounded-[3px] px-2 py-1 text-[11px]"
                          style={{ border: "1px solid var(--border)" }}
                          onClick={() => void onTriage(item.id, "acknowledged")}
                          disabled={busy}
                          data-testid={`ack-alert-${item.id}`}
                        >
                          Acknowledge
                        </button>
                      )}
                      <button
                        type="button"
                        className="rounded-[3px] px-2 py-1 text-[11px]"
                        style={{ border: "1px solid var(--border)", color: "var(--ok)" }}
                        onClick={() => void onTriage(item.id, "resolved")}
                        disabled={busy}
                        data-testid={`resolve-alert-${item.id}`}
                      >
                        Resolve
                      </button>
                      <button
                        type="button"
                        className="rounded-[3px] px-2 py-1 text-[11px]"
                        style={{
                          border: "1px solid var(--border)",
                          color: "var(--danger)",
                        }}
                        onClick={() => void onTriage(item.id, "dismissed")}
                        disabled={busy}
                        data-testid={`dismiss-alert-${item.id}`}
                      >
                        Dismiss
                      </button>
                    </div>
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

function Kpi({
  label,
  value,
  tone = "neutral",
}: {
  label: string;
  value: number;
  tone?: "neutral" | "ok" | "warn";
}) {
  const color =
    tone === "ok" ? "var(--ok)" : tone === "warn" ? "var(--warn)" : "var(--text)";
  return (
    <div
      className="rounded-[3px] border px-2.5 py-1.5"
      style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
    >
      <div className="text-[9px] uppercase tracking-[0.12em]" style={{ color: "var(--text-faint)" }}>
        {label}
      </div>
      <div className="mono text-[16px] font-semibold" style={{ color }}>
        {value}
      </div>
    </div>
  );
}
