import { useCallback, useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import type {
  CollectorSnapshot,
  Marking,
  SnapshotDelta,
  SnapshotDeltaKind,
} from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import { formatHash, formatTimestamp } from "../../lib/format";
import {
  CATEGORY_FILTERS,
  KIND_FILTERS,
  SNAPSHOT_CEILING_OPTIONS,
  buildDiffRows,
  canCompareLatestVsPrevious,
  computeSnapshotTelemetry,
  createInitialSnapshotState,
  emptyLedgerMessage,
  filterDiffRows,
  filterSnapshots,
  findPreviousRun,
  formatSnapshotPairLabel,
  patchSnapshotState,
  resolveLatestVsPrevious,
  uniqueCollectors,
  uniqueTargets,
  type DiffRow,
  type SnapshotStudioState,
} from "./snapshotState";

type Props = {
  client: ApiClient;
  caseId: string;
  caseMarking?: Marking;
  onSelectEntity: (entityId: string) => void;
  onOpenInGraph?: (entityId: string) => void;
};

export function SnapshotDeltaStudio({
  client,
  caseId,
  caseMarking = "unmarked",
  onSelectEntity,
  onOpenInGraph,
}: Props) {
  const [ui, setUi] = useState<SnapshotStudioState>(() =>
    createInitialSnapshotState(caseMarking),
  );
  const [snapshots, setSnapshots] = useState<CollectorSnapshot[]>([]);
  const [delta, setDelta] = useState<SnapshotDelta | null>(null);
  const [busy, setBusy] = useState(false);
  const [diffBusy, setDiffBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const patch = useCallback((partial: Partial<SnapshotStudioState>) => {
    setUi((current) => patchSnapshotState(current, partial));
  }, []);

  const reload = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const page = await client.listSnapshots(caseId, {
        collector: ui.collectorFilter || undefined,
        target: ui.targetFilter || undefined,
        maxMarking: ui.maxMarking || undefined,
      });
      setSnapshots(page.snapshots);
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to load snapshots");
      setSnapshots([]);
    } finally {
      setBusy(false);
    }
  }, [caseId, client, ui.collectorFilter, ui.maxMarking, ui.targetFilter]);

  useEffect(() => {
    void reload();
  }, [reload]);

  const visibleSnapshots = useMemo(
    () => filterSnapshots(snapshots, ui.searchQuery),
    [snapshots, ui.searchQuery],
  );
  const collectors = useMemo(() => uniqueCollectors(snapshots), [snapshots]);
  const targets = useMemo(() => uniqueTargets(snapshots), [snapshots]);
  const latestPresetAvailable = useMemo(
    () =>
      canCompareLatestVsPrevious(snapshots, {
        collector: ui.collectorFilter || undefined,
        target: ui.targetFilter || undefined,
      }),
    [snapshots, ui.collectorFilter, ui.targetFilter],
  );

  const runDiff = useCallback(
    async (fromId: string, toId: string) => {
      setDiffBusy(true);
      setError(null);
      patch({ baselineId: fromId, compareId: toId });
      try {
        const report = await client.diffSnapshots(caseId, {
          from: fromId,
          to: toId,
          maxMarking: ui.maxMarking || undefined,
        });
        setDelta(report);
      } catch (err) {
        setDelta(null);
        setError(err instanceof Error ? err.message : "diff failed");
      } finally {
        setDiffBusy(false);
      }
    },
    [caseId, client, patch, ui.maxMarking],
  );

  const selectAsBaseline = (id: string) => {
    patch({ baselineId: id });
    if (ui.compareId && ui.compareId !== id) {
      void runDiff(id, ui.compareId);
    }
  };

  const selectAsCompare = (id: string) => {
    patch({ compareId: id });
    if (ui.baselineId && ui.baselineId !== id) {
      void runDiff(ui.baselineId, id);
    }
  };

  const onRowActivate = (snapshot: CollectorSnapshot) => {
    if (!ui.baselineId || (ui.baselineId && ui.compareId)) {
      patch({ baselineId: snapshot.id, compareId: null });
      setDelta(null);
      return;
    }
    if (snapshot.id === ui.baselineId) {
      return;
    }
    void runDiff(ui.baselineId, snapshot.id);
  };

  const compareWithPrevious = (snapshot: CollectorSnapshot) => {
    const previous = findPreviousRun(snapshots, snapshot);
    if (!previous) {
      setError("No previous run for this collector and target.");
      return;
    }
    void runDiff(previous.id, snapshot.id);
  };

  const applyLatestVsPrevious = () => {
    const pair = resolveLatestVsPrevious(snapshots, {
      collector: ui.collectorFilter || undefined,
      target: ui.targetFilter || undefined,
    });
    if (!pair) {
      setError("Need at least two snapshots for the selected collector/target.");
      return;
    }
    void runDiff(pair.baseline.id, pair.compare.id);
  };

  const rows = useMemo(() => (delta ? buildDiffRows(delta) : []), [delta]);
  const filteredRows = useMemo(
    () => filterDiffRows(rows, ui.kindFilter, ui.categoryFilter),
    [rows, ui.categoryFilter, ui.kindFilter],
  );
  const telemetry = useMemo(
    () => computeSnapshotTelemetry(snapshots, delta),
    [delta, snapshots],
  );

  const inspectEntity = (entityId: string) => {
    onSelectEntity(entityId);
  };

  const openInGraph = (entityId: string) => {
    onSelectEntity(entityId);
    onOpenInGraph?.(entityId);
  };

  return (
    <div
      className="flex h-full min-h-0 flex-col animate-fade-rise"
      data-testid="snapshot-delta-studio"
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
            Snapshot Delta-Diffing Studio
          </h2>
          <p className="mt-0.5 text-[12px]" style={{ color: "var(--text-muted)" }}>
            Browse historical passive collector runs, compare any two snapshots, and
            jump into Object Explorer or Graph Workbench.
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <label
            className="flex flex-col gap-0.5 text-[10px]"
            style={{ color: "var(--text-faint)" }}
          >
            TLP ceiling
            <select
              className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
              style={{ borderColor: "var(--border)", color: "var(--text)" }}
              value={ui.maxMarking}
              onChange={(event) =>
                patch({ maxMarking: event.target.value as Marking | "" })
              }
              data-testid="snapshot-ceiling"
            >
              <option value="">Case default</option>
              {SNAPSHOT_CEILING_OPTIONS.map((marking) => (
                <option key={marking} value={marking}>
                  {marking.toUpperCase()}
                </option>
              ))}
            </select>
          </label>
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
        </div>
      </header>

      <div
        className="flex flex-wrap items-center gap-3 border-b px-4 py-2"
        style={{
          borderColor: "var(--border)",
          background: "rgba(35, 133, 81, 0.08)",
        }}
        data-testid="snapshot-telemetry"
        role="status"
      >
        <TelemetryChip
          label="Snapshots"
          value={String(telemetry.totalSnapshots)}
          testId="telemetry-total"
        />
        <TelemetryChip
          label="Collectors"
          value={String(telemetry.distinctCollectors)}
          testId="telemetry-collectors"
        />
        <TelemetryChip
          label="Targets"
          value={String(telemetry.distinctTargets)}
          testId="telemetry-targets"
        />
        <TelemetryChip
          label="+Added"
          value={telemetry.hasDelta ? String(telemetry.added) : "—"}
          tone="ok"
          testId="telemetry-added"
        />
        <TelemetryChip
          label="−Removed"
          value={telemetry.hasDelta ? String(telemetry.removed) : "—"}
          tone="danger"
          testId="telemetry-removed"
        />
        <TelemetryChip
          label="~Changed"
          value={telemetry.hasDelta ? String(telemetry.changed) : "—"}
          tone="warn"
          testId="telemetry-changed"
        />
        {ui.maxMarking ? (
          <MarkingPill marking={ui.maxMarking} />
        ) : (
          <span
            className="text-[10px] uppercase tracking-[0.12em]"
            style={{ color: "var(--text-faint)" }}
            data-testid="telemetry-ceiling-none"
          >
            No TLP ceiling
          </span>
        )}
        <span
          className="rounded-[2px] border px-1.5 py-[1px] text-[9px] font-semibold tracking-wide"
          style={{
            borderColor: "rgba(35, 133, 81, 0.45)",
            color: "var(--col)",
            background: "rgba(35, 133, 81, 0.12)",
          }}
          data-testid="passive-only-badge"
        >
          PASSIVE READ-ONLY
        </span>
      </div>

      <div
        className="border-b px-4 py-2 text-[11px]"
        style={{
          borderColor: "var(--border)",
          color: "var(--text-muted)",
        }}
        data-testid="passive-only-banner"
        role="status"
      >
        Built-in collection is strictly{" "}
        <strong style={{ color: "var(--col)" }}>PASSIVE</strong> — no active probing,
        no shell execution, no silent writeback. Diffing reuses stored snapshots only.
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
            <label
              className="flex min-w-[120px] flex-1 flex-col gap-0.5 text-[10px]"
              style={{ color: "var(--text-faint)" }}
            >
              Collector
              <select
                className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--border)", color: "var(--text)" }}
                value={ui.collectorFilter}
                onChange={(event) => patch({ collectorFilter: event.target.value })}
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
            <label
              className="flex min-w-[120px] flex-1 flex-col gap-0.5 text-[10px]"
              style={{ color: "var(--text-faint)" }}
            >
              Target
              <select
                className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--border)", color: "var(--text)" }}
                value={ui.targetFilter}
                onChange={(event) => patch({ targetFilter: event.target.value })}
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
            <label
              className="flex min-w-[140px] flex-[2] flex-col gap-0.5 text-[10px]"
              style={{ color: "var(--text-faint)" }}
            >
              Search
              <input
                className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--border)", color: "var(--text)" }}
                value={ui.searchQuery}
                onChange={(event) => patch({ searchQuery: event.target.value })}
                placeholder="collector, target, hash…"
                data-testid="snapshot-search"
              />
            </label>
            <button
              type="button"
              className="self-end rounded-[3px] border px-2 py-1 text-[10px]"
              style={{
                borderColor: latestPresetAvailable ? "var(--accent)" : "var(--border)",
                color: latestPresetAvailable ? "var(--accent)" : "var(--text-faint)",
              }}
              disabled={!latestPresetAvailable}
              onClick={applyLatestVsPrevious}
              data-testid="snapshot-latest-vs-previous"
            >
              Latest vs Previous
            </button>
          </div>

          <div className="scroll-thin flex-1 overflow-auto">
            {visibleSnapshots.length === 0 && !busy && (
              <div
                className="px-4 py-8 text-center text-[12px]"
                style={{ color: "var(--text-faint)" }}
                data-testid="snapshot-empty"
              >
                {emptyLedgerMessage(snapshots.length)}
              </div>
            )}
            <ul className="divide-y" style={{ borderColor: "var(--border)" }}>
              {visibleSnapshots.map((snapshot) => {
                const isBaseline = ui.baselineId === snapshot.id;
                const isCompare = ui.compareId === snapshot.id;
                return (
                  <li
                    key={snapshot.id}
                    className="px-3 py-2 transition-colors"
                    style={{
                      background:
                        isBaseline || isCompare ? "var(--accent-soft)" : "transparent",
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
                        <span
                          className="mono text-[11px]"
                          style={{ color: "var(--accent)" }}
                        >
                          {snapshot.collector}
                        </span>
                        <span className="text-[11px]" style={{ color: "var(--text)" }}>
                          {snapshot.target}
                        </span>
                        <span
                          className="mono text-[10px]"
                          style={{ color: "var(--text-faint)" }}
                        >
                          {snapshot.short_ref}
                        </span>
                      </div>
                      <div
                        className="mt-1 flex flex-wrap gap-x-3 gap-y-0.5 text-[10px]"
                        style={{ color: "var(--text-muted)" }}
                      >
                        <span>{formatTimestamp(snapshot.collected_at)}</span>
                        <span
                          className="mono"
                          title={snapshot.content_hash ?? undefined}
                        >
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
                        Base A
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
                        style={{
                          borderColor: "var(--border)",
                          color: "var(--text-muted)",
                        }}
                        onClick={() => compareWithPrevious(snapshot)}
                        data-testid={`snapshot-previous-${snapshot.id}`}
                      >
                        vs Previous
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
            <span
              className="text-[10px] uppercase tracking-[0.14em]"
              style={{ color: "var(--text-faint)" }}
            >
              Visual Delta Explorer
            </span>
            <span
              className="mono text-[11px]"
              style={{ color: "var(--text-muted)" }}
              data-testid="diff-pair-label"
            >
              {formatSnapshotPairLabel(ui.baselineId, ui.compareId)}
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
              {snapshots.length < 2
                ? emptyLedgerMessage(snapshots.length)
                : "Select Base A and Compare B, click two ledger rows, or use Latest vs Previous."}
            </div>
          )}

          {delta && (
            <>
              <div
                className="grid grid-cols-3 gap-2 border-b px-3 py-3"
                style={{ borderColor: "var(--border)" }}
                data-testid="diff-metrics"
              >
                <MetricCard label="+ Added" value={telemetry.added} tone="ok" />
                <MetricCard label="− Removed" value={telemetry.removed} tone="danger" />
                <MetricCard label="~ Changed" value={telemetry.changed} tone="warn" />
              </div>

              <div
                className="flex flex-wrap gap-1 border-b px-3 py-2"
                style={{ borderColor: "var(--border)" }}
              >
                {KIND_FILTERS.map((kind) => (
                  <FilterPill
                    key={kind}
                    active={ui.kindFilter === kind}
                    label={kind === "all" ? "All" : kind}
                    onClick={() => patch({ kindFilter: kind })}
                    testId={`diff-kind-${kind}`}
                  />
                ))}
                <span
                  className="mx-1 self-center text-[10px]"
                  style={{ color: "var(--border-strong)" }}
                >
                  |
                </span>
                {CATEGORY_FILTERS.map((category) => (
                  <FilterPill
                    key={category}
                    active={ui.categoryFilter === category}
                    label={category === "all" ? "All categories" : category}
                    onClick={() => patch({ categoryFilter: category })}
                    testId={`diff-category-${category}`}
                  />
                ))}
              </div>

              <div
                className="scroll-thin flex-1 space-y-2 overflow-auto p-3"
                data-testid="diff-rows"
              >
                {filteredRows.length === 0 ? (
                  <div
                    className="px-4 py-8 text-center text-[12px]"
                    style={{ color: "var(--text-faint)" }}
                  >
                    No rows for this filter.
                  </div>
                ) : (
                  filteredRows.map((row) => (
                    <DiffCard
                      key={row.id}
                      row={row}
                      onInspect={inspectEntity}
                      onOpenInGraph={openInGraph}
                    />
                  ))
                )}
              </div>
            </>
          )}
        </section>
      </div>
    </div>
  );
}

function TelemetryChip({
  label,
  value,
  tone,
  testId,
}: {
  label: string;
  value: string;
  tone?: "ok" | "danger" | "warn";
  testId: string;
}) {
  const color =
    tone === "ok"
      ? "var(--ok)"
      : tone === "danger"
        ? "var(--danger)"
        : tone === "warn"
          ? "var(--warn)"
          : "var(--text)";
  return (
    <div className="flex items-baseline gap-1.5" data-testid={testId}>
      <span
        className="text-[9px] uppercase tracking-[0.12em]"
        style={{ color: "var(--text-faint)" }}
      >
        {label}
      </span>
      <span className="mono text-[13px] font-semibold" style={{ color }}>
        {value}
      </span>
    </div>
  );
}

function MetricCard({
  label,
  value,
  tone,
}: {
  label: string;
  value: number;
  tone: "ok" | "danger" | "warn";
}) {
  const color =
    tone === "ok"
      ? "var(--ok)"
      : tone === "danger"
        ? "var(--danger)"
        : "var(--warn)";
  return (
    <div
      className="rounded-[3px] border px-2.5 py-2"
      style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
    >
      <div
        className="text-[10px] uppercase tracking-[0.12em]"
        style={{ color: "var(--text-faint)" }}
      >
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

function DiffCard({
  row,
  onInspect,
  onOpenInGraph,
}: {
  row: DiffRow;
  onInspect: (entityId: string) => void;
  onOpenInGraph: (entityId: string) => void;
}) {
  const borderTone =
    row.kind === "added"
      ? "var(--ok)"
      : row.kind === "removed"
        ? "var(--danger)"
        : "var(--warn)";
  return (
    <article
      className="rounded-[3px] border px-3 py-2"
      style={{
        borderColor: "var(--border)",
        background: "var(--bg-1)",
        boxShadow: `inset 3px 0 0 ${borderTone}`,
      }}
      data-testid={`diff-row-${row.id}`}
    >
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <KindGlyph kind={row.kind} />
            <span
              className="text-[10px] uppercase tracking-wide"
              style={{ color: "var(--text-faint)" }}
            >
              {row.category}
            </span>
            {row.provenance ? <ProvenanceBadge provenance={row.provenance} /> : null}
          </div>
          <div className="mt-1 text-[12px] font-medium" style={{ color: "var(--text)" }}>
            {row.label}
          </div>
          <div className="mono mt-0.5 text-[11px]" style={{ color: "var(--text-muted)" }}>
            {row.detail}
          </div>
        </div>
        {row.entityId ? (
          <div className="flex flex-wrap gap-1">
            <button
              type="button"
              className="rounded-[2px] border px-1.5 py-0.5 text-[10px]"
              style={{ borderColor: "var(--border)", color: "var(--accent)" }}
              onClick={() => {
                const entityId = row.entityId;
                if (!entityId) {
                  return;
                }
                onInspect(entityId);
              }}
              data-testid={`diff-inspect-${row.entityId}`}
            >
              Inspect
            </button>
            <button
              type="button"
              className="rounded-[2px] border px-1.5 py-0.5 text-[10px]"
              style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
              onClick={() => {
                const entityId = row.entityId;
                if (!entityId) {
                  return;
                }
                onOpenInGraph(entityId);
              }}
              data-testid={`diff-open-${row.entityId}`}
            >
              Open in Graph
            </button>
          </div>
        ) : null}
      </div>
    </article>
  );
}
