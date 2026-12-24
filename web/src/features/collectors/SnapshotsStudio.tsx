import { useCallback, useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import type {
  CollectorSnapshot,
  SnapshotDelta,
  SnapshotDeltaCategory,
  SnapshotDeltaKind,
} from "../../api/types";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import { formatHash, formatTimestamp } from "../../lib/format";
import {
  buildDiffRows,
  filterDiffRows,
  filterSnapshots,
  findPreviousRun,
  metricTotals,
  uniqueCollectors,
  uniqueTargets,
} from "./snapshotHelpers";

type Props = {
  client: ApiClient;
  caseId: string;
  onSelectEntity: (entityId: string) => void;
  onOpenInGraph?: (entityId: string) => void;
};

const KIND_FILTERS: Array<SnapshotDeltaKind | "all"> = [
  "all",
  "added",
  "removed",
  "changed",
];
const CATEGORY_FILTERS: Array<SnapshotDeltaCategory | "all"> = [
  "all",
  "entities",
  "relationships",
  "assertions",
];

export function SnapshotsStudio({
  client,
  caseId,
  onSelectEntity,
  onOpenInGraph,
}: Props) {
  const [snapshots, setSnapshots] = useState<CollectorSnapshot[]>([]);
  const [collectorFilter, setCollectorFilter] = useState("");
  const [targetFilter, setTargetFilter] = useState("");
  const [searchQuery, setSearchQuery] = useState("");
  const [baselineId, setBaselineId] = useState<string | null>(null);
  const [compareId, setCompareId] = useState<string | null>(null);
  const [delta, setDelta] = useState<SnapshotDelta | null>(null);
  const [kindFilter, setKindFilter] = useState<SnapshotDeltaKind | "all">("all");
  const [categoryFilter, setCategoryFilter] = useState<
    SnapshotDeltaCategory | "all"
  >("all");
  const [busy, setBusy] = useState(false);
  const [diffBusy, setDiffBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const reload = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const page = await client.listSnapshots(caseId, {
        collector: collectorFilter || undefined,
        target: targetFilter || undefined,
      });
      setSnapshots(page.snapshots);
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to load snapshots");
      setSnapshots([]);
    } finally {
      setBusy(false);
    }
  }, [caseId, client, collectorFilter, targetFilter]);

  useEffect(() => {
    void reload();
  }, [reload]);

  const visibleSnapshots = useMemo(
    () => filterSnapshots(snapshots, searchQuery),
    [snapshots, searchQuery],
  );

  const collectors = useMemo(() => uniqueCollectors(snapshots), [snapshots]);
  const targets = useMemo(() => uniqueTargets(snapshots), [snapshots]);

  const runDiff = useCallback(
    async (fromId: string, toId: string) => {
      setDiffBusy(true);
      setError(null);
      setBaselineId(fromId);
      setCompareId(toId);
      try {
        const report = await client.diffSnapshots(caseId, {
          from: fromId,
          to: toId,
        });
        setDelta(report);
      } catch (err) {
        setDelta(null);
        setError(err instanceof Error ? err.message : "diff failed");
      } finally {
        setDiffBusy(false);
      }
    },
    [caseId, client],
  );

  const selectAsBaseline = (id: string) => {
    setBaselineId(id);
    if (compareId && compareId !== id) {
      void runDiff(id, compareId);
    }
  };

  const selectAsCompare = (id: string) => {
    setCompareId(id);
    if (baselineId && baselineId !== id) {
      void runDiff(baselineId, id);
    }
  };

  const onRowActivate = (snapshot: CollectorSnapshot) => {
    if (!baselineId || (baselineId && compareId)) {
      setBaselineId(snapshot.id);
      setCompareId(null);
      setDelta(null);
      return;
    }
    if (snapshot.id === baselineId) {
      return;
    }
    void runDiff(baselineId, snapshot.id);
  };

  const compareWithPrevious = (snapshot: CollectorSnapshot) => {
    const previous = findPreviousRun(snapshots, snapshot);
    if (!previous) {
      setError("No previous run for this collector and target.");
      return;
    }
    void runDiff(previous.id, snapshot.id);
  };

  const rows = useMemo(() => (delta ? buildDiffRows(delta) : []), [delta]);
  const filteredRows = useMemo(
    () => filterDiffRows(rows, kindFilter, categoryFilter),
    [rows, kindFilter, categoryFilter],
  );
  const metrics = delta ? metricTotals(delta) : null;

  return (
    <div
      className="flex h-full min-h-0 flex-col animate-fade-rise"
      data-testid="snapshots-studio"
    >
      <header
        className="flex flex-wrap items-end justify-between gap-3 border-b px-4 py-3"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      >
        <div>
          <div
            className="text-[10px] font-semibold uppercase tracking-[0.16em]"
            style={{ color: "var(--text-faint)" }}
          >
            Passive Collection
          </div>
          <h2 className="text-[15px] font-semibold tracking-tight">
            Snapshots &amp; Delta Diff
          </h2>
          <p className="mt-0.5 text-[12px]" style={{ color: "var(--text-muted)" }}>
            Inspect collector runs, compare any two snapshots, and pivot into
            Ontology or Graph.
          </p>
        </div>
        <button
          type="button"
          className="rounded-[3px] border px-2.5 py-1.5 text-[11px]"
          style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
          onClick={() => void reload()}
          disabled={busy}
          data-testid="snapshots-reload"
        >
          {busy ? "Loading…" : "Reload"}
        </button>
      </header>

      <div
        className="border-b px-4 py-2 text-[11px]"
        style={{
          borderColor: "var(--border)",
          background: "rgba(35, 133, 81, 0.08)",
          color: "var(--text-muted)",
        }}
        data-testid="passive-only-banner"
        role="status"
      >
        Built-in collection is strictly <strong style={{ color: "var(--col)" }}>PASSIVE</strong>
        — no active probing, no shell execution. Active sidecars remain refused.
        Diffing reuses the local snapshot engine and never opens the network.
      </div>

      <div className="flex min-h-0 flex-1 flex-col lg:flex-row">
        <section
          className="flex min-h-0 w-full flex-col border-b lg:w-[42%] lg:border-b-0 lg:border-r"
          style={{ borderColor: "var(--border)" }}
          data-testid="snapshot-ledger"
        >
          <div
            className="flex flex-wrap gap-2 border-b px-3 py-2"
            style={{ borderColor: "var(--border)" }}
          >
            <label className="flex min-w-[120px] flex-1 flex-col gap-0.5 text-[10px]" style={{ color: "var(--text-faint)" }}>
              Collector
              <select
                className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--border)", color: "var(--text)" }}
                value={collectorFilter}
                onChange={(event) => setCollectorFilter(event.target.value)}
                data-testid="snapshot-filter-collector"
              >
                <option value="">All</option>
                {collectors.map((name) => (
                  <option key={name} value={name}>
                    {name}
                  </option>
                ))}
              </select>
            </label>
            <label className="flex min-w-[120px] flex-1 flex-col gap-0.5 text-[10px]" style={{ color: "var(--text-faint)" }}>
              Target
              <select
                className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--border)", color: "var(--text)" }}
                value={targetFilter}
                onChange={(event) => setTargetFilter(event.target.value)}
                data-testid="snapshot-filter-target"
              >
                <option value="">All</option>
                {targets.map((name) => (
                  <option key={name} value={name}>
                    {name}
                  </option>
                ))}
              </select>
            </label>
            <label className="flex min-w-[140px] flex-[2] flex-col gap-0.5 text-[10px]" style={{ color: "var(--text-faint)" }}>
              Search
              <input
                className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--border)", color: "var(--text)" }}
                value={searchQuery}
                onChange={(event) => setSearchQuery(event.target.value)}
                placeholder="collector, target, hash…"
                data-testid="snapshot-search"
              />
            </label>
          </div>

          <div className="scroll-thin flex-1 overflow-auto">
            {visibleSnapshots.length === 0 && !busy && (
              <div
                className="px-4 py-8 text-center text-[12px]"
                style={{ color: "var(--text-faint)" }}
                data-testid="snapshot-empty"
              >
                No passive collector snapshots match these filters.
              </div>
            )}
            <ul className="divide-y" style={{ borderColor: "var(--border)" }}>
              {visibleSnapshots.map((snapshot) => {
                const isBaseline = baselineId === snapshot.id;
                const isCompare = compareId === snapshot.id;
                return (
                  <li
                    key={snapshot.id}
                    className="px-3 py-2 transition-colors"
                    style={{
                      background: isBaseline || isCompare ? "var(--accent-soft)" : "transparent",
                      boxShadow: isBaseline
                        ? "inset 2px 0 0 var(--accent)"
                        : isCompare
                          ? "inset 2px 0 0 var(--ok)"
                          : "none",
                    }}
                    data-testid={`snapshot-row-${snapshot.id}`}
                  >
                    <button
                      type="button"
                      className="w-full text-left"
                      onClick={() => onRowActivate(snapshot)}
                      data-testid={`snapshot-select-${snapshot.id}`}
                    >
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span
                          className="rounded-[2px] border px-1 py-[1px] text-[9px] font-semibold tracking-wide"
                          style={{
                            borderColor: "rgba(35, 133, 81, 0.45)",
                            color: "var(--col)",
                            background: "rgba(35, 133, 81, 0.12)",
                          }}
                        >
                          PASSIVE
                        </span>
                        <ProvenanceBadge provenance={snapshot.provenance} />
                        <span className="mono text-[11px]" style={{ color: "var(--accent)" }}>
                          {snapshot.collector}
                        </span>
                        <span className="text-[11px]" style={{ color: "var(--text)" }}>
                          {snapshot.target}
                        </span>
                        <span className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                          {snapshot.short_ref}
                        </span>
                      </div>
                      <div
                        className="mt-1 flex flex-wrap gap-x-3 gap-y-0.5 text-[10px]"
                        style={{ color: "var(--text-muted)" }}
                      >
                        <span>{formatTimestamp(snapshot.collected_at)}</span>
                        <span className="mono" title={snapshot.content_hash ?? undefined}>
                          {formatHash(snapshot.content_hash, 12)}
                        </span>
                        <span>
                          {snapshot.summary.entities}e · {snapshot.summary.relationships}r ·{" "}
                          {snapshot.summary.assertions}a
                        </span>
                        <span className="uppercase tracking-wide">{snapshot.status}</span>
                      </div>
                    </button>
                    <div className="mt-1.5 flex flex-wrap gap-1">
                      <button
                        type="button"
                        className="rounded-[2px] border px-1.5 py-0.5 text-[10px]"
                        style={{
                          borderColor: isBaseline ? "var(--accent)" : "var(--border)",
                          color: isBaseline ? "var(--accent)" : "var(--text-muted)",
                        }}
                        onClick={() => selectAsBaseline(snapshot.id)}
                        data-testid={`snapshot-baseline-${snapshot.id}`}
                      >
                        Baseline A
                      </button>
                      <button
                        type="button"
                        className="rounded-[2px] border px-1.5 py-0.5 text-[10px]"
                        style={{
                          borderColor: isCompare ? "var(--ok)" : "var(--border)",
                          color: isCompare ? "var(--ok)" : "var(--text-muted)",
                        }}
                        onClick={() => selectAsCompare(snapshot.id)}
                        data-testid={`snapshot-compare-${snapshot.id}`}
                      >
                        Compare B
                      </button>
                      <button
                        type="button"
                        className="rounded-[2px] border px-1.5 py-0.5 text-[10px]"
                        style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
                        onClick={() => compareWithPrevious(snapshot)}
                        data-testid={`snapshot-previous-${snapshot.id}`}
                      >
                        Compare with Previous Run
                      </button>
                    </div>
                  </li>
                );
              })}
            </ul>
          </div>
        </section>

        <section
          className="flex min-h-0 flex-1 flex-col"
          data-testid="delta-diff-viewer"
        >
          <div
            className="flex flex-wrap items-center gap-2 border-b px-3 py-2"
            style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
          >
            <span className="text-[10px] uppercase tracking-[0.14em]" style={{ color: "var(--text-faint)" }}>
              Delta
            </span>
            <span className="mono text-[11px]" style={{ color: "var(--text-muted)" }} data-testid="diff-pair-label">
              {baselineId ? `A ${baselineId.slice(0, 8)}` : "A —"}
              {" → "}
              {compareId ? `B ${compareId.slice(0, 8)}` : "B —"}
            </span>
            {diffBusy && (
              <span className="text-[11px]" style={{ color: "var(--text-faint)" }}>
                Computing…
              </span>
            )}
          </div>

          {error && (
            <div
              className="border-b px-3 py-2 text-[12px]"
              style={{ borderColor: "var(--border)", color: "var(--danger)" }}
              data-testid="snapshots-error"
            >
              {error}
            </div>
          )}

          {!delta && !diffBusy && (
            <div
              className="flex flex-1 items-center justify-center px-6 text-center text-[12px]"
              style={{ color: "var(--text-faint)" }}
              data-testid="diff-empty"
            >
              Select Baseline A and Compare B, click two ledger rows, or use
              Compare with Previous Run.
            </div>
          )}

          {delta && metrics && (
            <>
              <div
                className="grid grid-cols-2 gap-2 border-b px-3 py-3 sm:grid-cols-4"
                style={{ borderColor: "var(--border)" }}
                data-testid="diff-metrics"
              >
                <MetricCard label="+ Added" value={metrics.added} tone="ok" />
                <MetricCard label="− Removed" value={metrics.removed} tone="danger" />
                <MetricCard label="~ Changed" value={metrics.changed} tone="warn" />
                <MetricCard label="= Unchanged" value={metrics.unchangedHint} tone="muted" />
              </div>

              <div className="flex flex-wrap gap-1 border-b px-3 py-2" style={{ borderColor: "var(--border)" }}>
                {KIND_FILTERS.map((kind) => (
                  <FilterPill
                    key={kind}
                    active={kindFilter === kind}
                    label={kind === "all" ? "All" : kind}
                    onClick={() => setKindFilter(kind)}
                    testId={`diff-kind-${kind}`}
                  />
                ))}
                <span className="mx-1 self-center text-[10px]" style={{ color: "var(--border-strong)" }}>
                  |
                </span>
                {CATEGORY_FILTERS.map((category) => (
                  <FilterPill
                    key={category}
                    active={categoryFilter === category}
                    label={category === "all" ? "All categories" : category}
                    onClick={() => setCategoryFilter(category)}
                    testId={`diff-category-${category}`}
                  />
                ))}
              </div>

              <div className="scroll-thin flex-1 overflow-auto">
                {filteredRows.length === 0 ? (
                  <div
                    className="px-4 py-8 text-center text-[12px]"
                    style={{ color: "var(--text-faint)" }}
                  >
                    No rows for this filter.
                  </div>
                ) : (
                  <table className="w-full text-left text-[11px]" data-testid="diff-rows">
                    <thead>
                      <tr style={{ color: "var(--text-faint)" }}>
                        <th className="px-3 py-2 font-medium">Kind</th>
                        <th className="px-3 py-2 font-medium">Category</th>
                        <th className="px-3 py-2 font-medium">Item</th>
                        <th className="px-3 py-2 font-medium">Detail</th>
                      </tr>
                    </thead>
                    <tbody>
                      {filteredRows.map((row) => (
                        <tr
                          key={row.id}
                          className="border-t"
                          style={{ borderColor: "var(--border)" }}
                          data-testid={`diff-row-${row.id}`}
                        >
                          <td className="px-3 py-1.5">
                            <KindGlyph kind={row.kind} />
                          </td>
                          <td className="px-3 py-1.5" style={{ color: "var(--text-muted)" }}>
                            {row.category}
                          </td>
                          <td className="px-3 py-1.5">
                            {row.entityId ? (
                              <button
                                type="button"
                                className="text-left underline-offset-2 hover:underline"
                                style={{ color: "var(--accent)" }}
                                onClick={() => {
                                  const entityId = row.entityId;
                                  if (!entityId) {
                                    return;
                                  }
                                  onSelectEntity(entityId);
                                  onOpenInGraph?.(entityId);
                                }}
                                data-testid={`diff-open-${row.entityId}`}
                              >
                                {row.label}
                              </button>
                            ) : (
                              row.label
                            )}
                          </td>
                          <td className="mono px-3 py-1.5" style={{ color: "var(--text-muted)" }}>
                            {row.detail}
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                )}
              </div>
            </>
          )}
        </section>
      </div>
    </div>
  );
}

function MetricCard({
  label,
  value,
  tone,
}: {
  label: string;
  value: number | string;
  tone: "ok" | "danger" | "warn" | "muted";
}) {
  const color =
    tone === "ok"
      ? "var(--ok)"
      : tone === "danger"
        ? "var(--danger)"
        : tone === "warn"
          ? "var(--warn)"
          : "var(--text-muted)";
  return (
    <div
      className="rounded-[3px] border px-2.5 py-2"
      style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
    >
      <div className="text-[10px] uppercase tracking-[0.12em]" style={{ color: "var(--text-faint)" }}>
        {label}
      </div>
      <div className="mono mt-0.5 text-[16px] font-semibold" style={{ color }}>
        {value}
      </div>
    </div>
  );
}

function FilterPill({
  active,
  label,
  onClick,
  testId,
}: {
  active: boolean;
  label: string;
  onClick: () => void;
  testId: string;
}) {
  return (
    <button
      type="button"
      className="rounded-[3px] px-2 py-1 text-[10px] capitalize"
      style={{
        background: active ? "var(--accent-soft)" : "transparent",
        color: active ? "var(--text)" : "var(--text-muted)",
        boxShadow: active ? "inset 0 -2px 0 var(--accent)" : "none",
      }}
      onClick={onClick}
      data-testid={testId}
    >
      {label}
    </button>
  );
}

function KindGlyph({ kind }: { kind: SnapshotDeltaKind }) {
  const style =
    kind === "added"
      ? { color: "var(--ok)" }
      : kind === "removed"
        ? { color: "var(--danger)" }
        : kind === "changed"
          ? { color: "var(--warn)" }
          : { color: "var(--text-faint)" };
  const glyph =
    kind === "added" ? "+" : kind === "removed" ? "−" : kind === "changed" ? "~" : "=";
  return (
    <span className="mono font-semibold" style={style}>
      {glyph} {kind}
    </span>
  );
}
