import { useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import type {
  AppView,
  CaseOperationalSummary,
  GovernanceTab,
  Marking,
  OperationsOverviewView,
} from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import { formatTimestamp } from "../../lib/format";
import {
  DEFAULT_OPERATIONS_FILTERS,
  OPERATIONS_CEILINGS,
  attentionQueueTotal,
  caseNeedsAttention,
  filterRecentActivity,
  prepareCasePortfolio,
  type OperationsFilters,
  type OperationsSortKey,
} from "./operationsState";

export type MissionControlDeepLink =
  | { kind: "view"; view: Extract<AppView, "triad" | "graph" | "governance"> }
  | { kind: "governance"; tab: GovernanceTab };

type Props = {
  client: ApiClient;
  onOpenCase: (investigationId: string, link: MissionControlDeepLink) => void;
};

const SORT_OPTIONS: Array<{ id: OperationsSortKey; label: string }> = [
  { id: "recent_activity", label: "Recent Activity" },
  { id: "attention_priority", label: "Attention Priority" },
  { id: "entity_scale", label: "Entity Scale" },
  { id: "name", label: "Name" },
];

export function MissionControlView({ client, onOpenCase }: Props) {
  const [ceiling, setCeiling] = useState<Marking | "">("");
  const [filters, setFilters] = useState<OperationsFilters>(DEFAULT_OPERATIONS_FILTERS);
  const [sortKey, setSortKey] = useState<OperationsSortKey>("recent_activity");
  const [overview, setOverview] = useState<OperationsOverviewView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let cancelled = false;
    const controller = new AbortController();
    setBusy(true);
    setError(null);
    void client
      .operationsOverview({
        ceiling: ceiling || undefined,
        signal: controller.signal,
      })
      .then((payload) => {
        if (!cancelled) {
          setOverview(payload);
        }
      })
      .catch((err: unknown) => {
        if (!cancelled && !(err instanceof DOMException && err.name === "AbortError")) {
          setError(err instanceof Error ? err.message : "failed to load operations overview");
        }
      })
      .finally(() => {
        if (!cancelled) {
          setBusy(false);
        }
      });
    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [client, ceiling]);

  const portfolio = useMemo(() => {
    if (!overview) {
      return [];
    }
    return prepareCasePortfolio(overview, filters, sortKey);
  }, [overview, filters, sortKey]);

  const visibleIds = useMemo(
    () => new Set(portfolio.map((row) => row.investigation_id)),
    [portfolio],
  );

  const activity = useMemo(() => {
    if (!overview) {
      return [];
    }
    return filterRecentActivity(overview.recent_activity, visibleIds);
  }, [overview, visibleIds]);

  return (
    <div
      className="scroll-thin h-full overflow-auto p-4 animate-fade-rise"
      data-testid="mission-control-view"
    >
      <header className="mb-4 flex flex-wrap items-end justify-between gap-3">
        <div>
          <div
            className="text-[10px] font-semibold uppercase tracking-[0.16em]"
            style={{ color: "var(--text-faint)" }}
          >
            Executive Mission Control
          </div>
          <h1 className="mt-1 text-[20px] font-semibold tracking-tight">
            Operations Portfolio
          </h1>
          <p className="mt-1 max-w-3xl text-[12px]" style={{ color: "var(--text-muted)" }}>
            Multi-case intelligence rollup with strict TLP ceiling isolation, custody-chain
            integrity, and deep links into Triad, Graph, Governance, and Ingest.
          </p>
        </div>
        <label className="flex flex-col gap-1 text-[10px] uppercase tracking-[0.12em]" style={{ color: "var(--text-faint)" }}>
          TLP Ceiling
          <select
            className="rounded-[3px] border px-2 py-1.5 text-[12px] normal-case tracking-normal"
            style={{
              borderColor: "var(--border)",
              background: "var(--bg-2)",
              color: "var(--text)",
            }}
            value={ceiling}
            onChange={(event) => setCeiling(event.target.value as Marking | "")}
            data-testid="mission-ceiling"
          >
            <option value="">No ceiling</option>
            {OPERATIONS_CEILINGS.map((marking) => (
              <option key={marking} value={marking}>
                {marking.toUpperCase()}
              </option>
            ))}
          </select>
        </label>
      </header>

      {error && (
        <div
          className="mb-3 rounded-[3px] border px-3 py-2 text-[12px]"
          style={{ borderColor: "var(--danger)", color: "var(--danger)" }}
          data-testid="mission-error"
        >
          {error}
        </div>
      )}

      {overview && (
        <section
          className="mb-4 grid grid-cols-2 gap-2 md:grid-cols-3 xl:grid-cols-6"
          data-testid="mission-kpi-strip"
        >
          <Kpi
            label="Visible Cases"
            value={overview.kpis.visible_case_count}
            hint={
              overview.kpis.excluded_case_count > 0
                ? `${overview.kpis.excluded_case_count} excluded`
                : undefined
            }
          />
          <Kpi
            label="Entities & Links"
            value={`${overview.kpis.total_entities} / ${overview.kpis.total_relationships}`}
          />
          <Kpi label="Attention Queue" value={attentionQueueTotal(overview)} tone="warn" />
          <Kpi
            label="Triggered Watches"
            value={overview.kpis.total_triggered_watches}
            tone={overview.kpis.total_triggered_watches > 0 ? "warn" : "ok"}
          />
          <Kpi
            label="Schema Violations"
            value={overview.kpis.total_schema_violations}
            tone={overview.kpis.total_schema_violations > 0 ? "danger" : "ok"}
          />
          <Kpi
            label="Custody Chains"
            value={`${overview.audit_chain_health.verified_case_count}/${overview.kpis.visible_case_count}`}
            tone={overview.audit_chain_health.broken_case_count > 0 ? "danger" : "ok"}
          />
        </section>
      )}

      <section
        className="mb-4 flex flex-wrap items-center gap-2 rounded-[3px] border px-3 py-2"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
        data-testid="mission-toolbar"
      >
        <input
          type="search"
          placeholder="Filter cases…"
          value={filters.search}
          onChange={(event) => setFilters({ ...filters, search: event.target.value })}
          className="min-w-[12rem] flex-1 rounded-[3px] border px-2 py-1.5 text-[12px]"
          style={{
            borderColor: "var(--border)",
            background: "var(--bg-2)",
            color: "var(--text)",
          }}
          data-testid="mission-search"
        />
        <select
          className="rounded-[3px] border px-2 py-1.5 text-[12px]"
          style={{
            borderColor: "var(--border)",
            background: "var(--bg-2)",
            color: "var(--text)",
          }}
          value={filters.marking}
          onChange={(event) =>
            setFilters({
              ...filters,
              marking: event.target.value as OperationsFilters["marking"],
            })
          }
          data-testid="mission-marking-filter"
        >
          <option value="all">All markings</option>
          {OPERATIONS_CEILINGS.map((marking) => (
            <option key={marking} value={marking}>
              {marking.toUpperCase()}
            </option>
          ))}
        </select>
        <label
          className="flex items-center gap-1.5 text-[11px]"
          style={{ color: "var(--text-muted)" }}
        >
          <input
            type="checkbox"
            checked={filters.needsAttentionOnly}
            onChange={(event) =>
              setFilters({ ...filters, needsAttentionOnly: event.target.checked })
            }
            data-testid="mission-attention-filter"
          />
          Needs Attention
        </label>
        <select
          className="rounded-[3px] border px-2 py-1.5 text-[12px]"
          style={{
            borderColor: "var(--border)",
            background: "var(--bg-2)",
            color: "var(--text)",
          }}
          value={sortKey}
          onChange={(event) => setSortKey(event.target.value as OperationsSortKey)}
          data-testid="mission-sort"
        >
          {SORT_OPTIONS.map((option) => (
            <option key={option.id} value={option.id}>
              {option.label}
            </option>
          ))}
        </select>
        {busy && (
          <span className="text-[11px]" style={{ color: "var(--text-faint)" }}>
            Refreshing…
          </span>
        )}
      </section>

      <div className="grid gap-4 xl:grid-cols-[1.6fr_1fr]">
        <section data-testid="mission-case-grid">
          <h2
            className="mb-2 text-[10px] font-semibold uppercase tracking-[0.14em]"
            style={{ color: "var(--text-faint)" }}
          >
            Case Portfolio
          </h2>
          {portfolio.length === 0 ? (
            <div
              className="rounded-[3px] border px-3 py-6 text-center text-[12px]"
              style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
              data-testid="mission-empty"
            >
              {overview ? "No cases match the current filters." : "Loading portfolio…"}
            </div>
          ) : (
            <div className="grid gap-2 md:grid-cols-2">
              {portfolio.map((row) => (
                <CaseCard key={row.investigation_id} summary={row} onOpenCase={onOpenCase} />
              ))}
            </div>
          )}
        </section>

        <section data-testid="mission-activity-stream">
          <h2
            className="mb-2 text-[10px] font-semibold uppercase tracking-[0.14em]"
            style={{ color: "var(--text-faint)" }}
          >
            Cross-Case Custody &amp; Activity
          </h2>
          <div
            className="flex flex-col gap-1.5 rounded-[3px] border p-2"
            style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
          >
            {activity.length === 0 ? (
              <div className="px-2 py-4 text-[12px]" style={{ color: "var(--text-muted)" }}>
                No recent audit activity in the visible portfolio.
              </div>
            ) : (
              activity.map((item) => (
                <button
                  key={`${item.investigation_id}:${item.audit_seq}:${item.action}`}
                  type="button"
                  className="rounded-[3px] border px-2 py-2 text-left transition-colors"
                  style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                  onClick={() =>
                    onOpenCase(item.investigation_id, { kind: "view", view: "governance" })
                  }
                  data-testid={`mission-activity-${item.investigation_id}-${item.audit_seq}`}
                >
                  <div className="mb-1 flex flex-wrap items-center gap-2">
                    <span
                      className="rounded-[2px] border px-1.5 py-0.5 text-[10px] mono"
                      style={{ borderColor: "var(--border)", color: "var(--accent)" }}
                    >
                      {item.investigation_name}
                    </span>
                    <MarkingPill marking={item.investigation_marking} />
                    <span className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                      {item.action}
                    </span>
                  </div>
                  <div className="text-[12px]">{item.summary}</div>
                  <div className="mt-1 text-[10px]" style={{ color: "var(--text-faint)" }}>
                    {item.actor} · {formatTimestamp(item.timestamp)}
                  </div>
                </button>
              ))
            )}
          </div>
        </section>
      </div>
    </div>
  );
}

function CaseCard({
  summary,
  onOpenCase,
}: {
  summary: CaseOperationalSummary;
  onOpenCase: (investigationId: string, link: MissionControlDeepLink) => void;
}) {
  const attention = caseNeedsAttention(summary);
  return (
    <article
      className="rounded-[3px] border p-3"
      style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      data-testid={`mission-case-${summary.investigation_id}`}
    >
      <div className="mb-2 flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0">
          <h3 className="truncate text-[13px] font-semibold">{summary.name}</h3>
          <p className="mt-0.5 line-clamp-2 text-[11px]" style={{ color: "var(--text-muted)" }}>
            {summary.description || "No description."}
          </p>
        </div>
        <MarkingPill marking={summary.marking} />
      </div>
      <div className="mb-2 grid grid-cols-4 gap-1 text-center">
        <Stat label="Ent" value={summary.entity_count} />
        <Stat label="Links" value={summary.relationship_count} />
        <Stat label="Evid" value={summary.evidence_count} />
        <Stat label="Find" value={summary.finding_count} />
      </div>
      <div className="mb-3 flex flex-wrap gap-1">
        {summary.pending_proposal_count > 0 && (
          <Badge label={`${summary.pending_proposal_count} proposals`} tone="warn" />
        )}
        {summary.open_conflict_count > 0 && (
          <Badge label={`${summary.open_conflict_count} conflicts`} tone="danger" />
        )}
        {summary.triggered_watch_count > 0 && (
          <button
            type="button"
            className="rounded-[2px] border px-1.5 py-0.5 text-[9px] uppercase tracking-wider"
            style={{ color: "var(--warn)", borderColor: "var(--warn)" }}
            onClick={() =>
              onOpenCase(summary.investigation_id, {
                kind: "governance",
                tab: "watchlists",
              })
            }
            data-testid={`mission-open-watches-${summary.investigation_id}`}
          >
            {summary.triggered_watch_count} watches
          </button>
        )}
        {summary.schema_violation_count > 0 && (
          <Badge label={`${summary.schema_violation_count} schema`} tone="danger" />
        )}
        {summary.audit_chain_valid ? (
          <Badge label="custody verified" tone="ok" />
        ) : (
          <Badge label="custody broken" tone="danger" />
        )}
        {attention && <Badge label="needs attention" tone="warn" />}
      </div>
      <div className="flex flex-wrap gap-1">
        <DeepLink
          label="Triad"
          onClick={() => onOpenCase(summary.investigation_id, { kind: "view", view: "triad" })}
          testId={`mission-open-triad-${summary.investigation_id}`}
        />
        <DeepLink
          label="Graph"
          onClick={() => onOpenCase(summary.investigation_id, { kind: "view", view: "graph" })}
          testId={`mission-open-graph-${summary.investigation_id}`}
        />
        <DeepLink
          label="Governance"
          onClick={() =>
            onOpenCase(summary.investigation_id, { kind: "view", view: "governance" })
          }
          testId={`mission-open-governance-${summary.investigation_id}`}
        />
        <DeepLink
          label="Watches"
          onClick={() =>
            onOpenCase(summary.investigation_id, {
              kind: "governance",
              tab: "watchlists",
            })
          }
          testId={`mission-open-watchlists-${summary.investigation_id}`}
        />
        <DeepLink
          label="Ingest"
          onClick={() =>
            onOpenCase(summary.investigation_id, { kind: "governance", tab: "ingest" })
          }
          testId={`mission-open-ingest-${summary.investigation_id}`}
        />
      </div>
    </article>
  );
}

function Kpi({
  label,
  value,
  hint,
  tone = "neutral",
}: {
  label: string;
  value: number | string;
  hint?: string;
  tone?: "neutral" | "ok" | "warn" | "danger";
}) {
  const color =
    tone === "ok"
      ? "var(--ok)"
      : tone === "warn"
        ? "var(--warn)"
        : tone === "danger"
          ? "var(--danger)"
          : "var(--text)";
  return (
    <div
      className="rounded-[3px] border px-3 py-2"
      style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
    >
      <div className="text-[10px] uppercase tracking-[0.12em]" style={{ color: "var(--text-faint)" }}>
        {label}
      </div>
      <div className="mt-1 text-[18px] font-semibold mono" style={{ color }}>
        {value}
      </div>
      {hint && (
        <div className="mt-0.5 text-[10px]" style={{ color: "var(--text-faint)" }}>
          {hint}
        </div>
      )}
    </div>
  );
}

function Stat({ label, value }: { label: string; value: number }) {
  return (
    <div className="rounded-[2px] px-1 py-1" style={{ background: "var(--bg-2)" }}>
      <div className="text-[9px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
        {label}
      </div>
      <div className="mono text-[12px] font-semibold">{value}</div>
    </div>
  );
}

function Badge({
  label,
  tone,
}: {
  label: string;
  tone: "ok" | "warn" | "danger";
}) {
  const color =
    tone === "ok" ? "var(--ok)" : tone === "warn" ? "var(--warn)" : "var(--danger)";
  return (
    <span
      className="rounded-[2px] border px-1.5 py-0.5 text-[9px] uppercase tracking-wider"
      style={{ color, borderColor: `${color}` }}
    >
      {label}
    </span>
  );
}

function DeepLink({
  label,
  onClick,
  testId,
}: {
  label: string;
  onClick: () => void;
  testId: string;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="rounded-[3px] border px-2 py-1 text-[10px] font-medium uppercase tracking-wider transition-colors"
      style={{ borderColor: "var(--accent)", color: "var(--accent)" }}
      data-testid={testId}
    >
      {label}
    </button>
  );
}
