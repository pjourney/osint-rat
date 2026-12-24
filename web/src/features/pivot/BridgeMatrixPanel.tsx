import { useCallback, useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import type { Marking, PivotMatrixReport } from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import {
  CEILING_OPTIONS,
  ENTITY_KIND_OPTIONS,
  MIN_CASES_OPTIONS,
  cellIntensity,
  clearMatrixPair,
  createInitialMatrixUiState,
  ceilingToApi,
  emptyMatrixReport,
  filterBridgesForPair,
  findPairCell,
  maxSharedCount,
  pairFilterLabel,
  pairKeyEquals,
  selectMatrixPair,
  setMatrixCeiling,
  setMatrixKind,
  setMatrixMinCases,
  type CeilingFilter,
  type MatrixUiState,
  type MinCasesFilter,
} from "./matrixState";

export type BridgeJumpTarget = {
  investigationId: string;
  entityId: string;
};

type Props = {
  client: ApiClient;
  initialCeiling?: CeilingFilter;
  onJumpToEntity: (target: BridgeJumpTarget) => void;
};

function intensityBackground(intensity: number): string {
  if (intensity <= 0) {
    return "transparent";
  }
  const alpha = 0.12 + intensity * 0.55;
  return `rgba(61, 139, 253, ${alpha.toFixed(3)})`;
}

export function BridgeMatrixPanel({
  client,
  initialCeiling = "all",
  onJumpToEntity,
}: Props) {
  const [ui, setUi] = useState<MatrixUiState>(() => createInitialMatrixUiState(initialCeiling));
  const [report, setReport] = useState<PivotMatrixReport>(emptyMatrixReport);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const loadMatrix = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const next = await client.pivotMatrix({
        ceiling: ceilingToApi(ui.ceiling),
        kind: ui.kind || undefined,
        minCases: ui.minCases,
      });
      setReport(next);
    } catch (err) {
      setError(err instanceof Error ? err.message : "matrix failed");
      setReport(emptyMatrixReport());
    } finally {
      setBusy(false);
    }
  }, [client, ui.ceiling, ui.kind, ui.minCases]);

  useEffect(() => {
    void loadMatrix();
  }, [loadMatrix]);

  const maxShared = useMemo(() => maxSharedCount(report.pairs), [report.pairs]);
  const visibleBridges = useMemo(
    () => filterBridgesForPair(report.bridges, ui.selectedPair),
    [report.bridges, ui.selectedPair],
  );

  return (
    <section data-testid="bridge-matrix-panel" className="space-y-4">
      <div className="flex flex-wrap items-center gap-2">
        <label className="text-[11px]" style={{ color: "var(--text-muted)" }}>
          TLP ceiling
        </label>
        <select
          value={ui.ceiling}
          onChange={(event) =>
            setUi((state) => setMatrixCeiling(state, event.target.value as CeilingFilter))
          }
          className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          data-testid="matrix-ceiling"
        >
          {CEILING_OPTIONS.map((option) => (
            <option key={option.value} value={option.value}>
              {option.label}
            </option>
          ))}
        </select>
        <label className="text-[11px]" style={{ color: "var(--text-muted)" }}>
          Kind
        </label>
        <select
          value={ui.kind}
          onChange={(event) => setUi((state) => setMatrixKind(state, event.target.value))}
          className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)", minWidth: 140 }}
          data-testid="matrix-kind"
        >
          {ENTITY_KIND_OPTIONS.map((kind) => (
            <option key={kind || "all"} value={kind}>
              {kind ? kind : "All kinds"}
            </option>
          ))}
        </select>
        <label className="text-[11px]" style={{ color: "var(--text-muted)" }}>
          Min cases
        </label>
        <select
          value={ui.minCases}
          onChange={(event) =>
            setUi((state) =>
              setMatrixMinCases(state, Number(event.target.value) as MinCasesFilter),
            )
          }
          className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          data-testid="matrix-min-cases"
        >
          {MIN_CASES_OPTIONS.map((option) => (
            <option key={option.value} value={option.value}>
              {option.label}
            </option>
          ))}
        </select>
        <button
          type="button"
          className="rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          onClick={() => void loadMatrix()}
          disabled={busy}
          data-testid="matrix-refresh"
        >
          Refresh
        </button>
        {ui.ceiling !== "all" && <MarkingPill marking={ui.ceiling} />}
      </div>

      {error && (
        <div className="text-[12px]" style={{ color: "var(--danger)" }} data-testid="matrix-error">
          {error}
        </div>
      )}

      <p className="text-[11px]" style={{ color: "var(--text-muted)" }}>
        Above-ceiling cases never appear. Visible cases: {report.cases.length} · pairs:{" "}
        {report.pairs.length} · bridges: {report.bridges.length}
      </p>

      {ui.selectedPair && (
        <div className="flex flex-wrap items-center gap-2" data-testid="matrix-pair-filter">
          <span
            className="mono inline-flex items-center gap-2 rounded-[3px] border px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--accent)", background: "var(--accent-soft)" }}
          >
            Pair filter: {pairFilterLabel(ui.selectedPair, report.cases)}
            <button
              type="button"
              className="hover:underline"
              style={{ color: "var(--accent)" }}
              onClick={() => setUi((state) => clearMatrixPair(state))}
              data-testid="matrix-clear-pair"
            >
              Clear
            </button>
          </span>
        </div>
      )}

      <div
        className="overflow-auto rounded-[3px] border scroll-thin"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
        data-testid="matrix-grid"
      >
        {report.cases.length === 0 ? (
          <div className="px-3 py-4 text-[12px]" style={{ color: "var(--text-muted)" }}>
            {busy ? "Loading matrix…" : "No visible cases under this ceiling."}
          </div>
        ) : (
          <table className="min-w-full border-collapse text-[11px]">
            <thead>
              <tr>
                <th
                  className="sticky left-0 z-10 border-b border-r px-2 py-2 text-left font-medium"
                  style={{
                    borderColor: "var(--border)",
                    background: "var(--bg-2)",
                    color: "var(--text-muted)",
                  }}
                >
                  Case
                </th>
                {report.cases.map((column) => (
                  <th
                    key={column.id}
                    className="border-b px-2 py-2 text-center font-medium"
                    style={{ borderColor: "var(--border)", color: "var(--text-muted)", minWidth: 72 }}
                    title={`${column.name} · ${column.entity_count} entities · ${column.bridge_count} bridges`}
                  >
                    <div className="truncate max-w-[96px]">{column.name}</div>
                    <div className="mt-1 flex justify-center">
                      <MarkingPill marking={column.marking} />
                    </div>
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {report.cases.map((row, rowIndex) => (
                <tr key={row.id}>
                  <th
                    className="sticky left-0 z-10 border-r px-2 py-2 text-left font-medium"
                    style={{
                      borderColor: "var(--border)",
                      background: "var(--bg-2)",
                      color: "var(--text)",
                    }}
                  >
                    <div className="truncate max-w-[140px]">{row.name}</div>
                    <div className="mt-1">
                      <MarkingPill marking={row.marking} />
                    </div>
                  </th>
                  {report.cases.map((column, columnIndex) => {
                    if (columnIndex < rowIndex) {
                      return (
                        <td
                          key={column.id}
                          className="border-t px-1 py-1 text-center"
                          style={{ borderColor: "var(--border)", color: "var(--text-faint)" }}
                          data-testid={`matrix-cell-${row.id}-${column.id}`}
                        >
                          ·
                        </td>
                      );
                    }
                    if (columnIndex === rowIndex) {
                      return (
                        <td
                          key={column.id}
                          className="border-t px-1 py-1 text-center mono"
                          style={{
                            borderColor: "var(--border)",
                            background: "var(--bg-0)",
                            color: "var(--text-faint)",
                          }}
                          data-testid={`matrix-diag-${row.id}`}
                        >
                          —
                        </td>
                      );
                    }
                    const pair = findPairCell(report.pairs, row.id, column.id);
                    const shared = pair?.shared_count ?? 0;
                    const selected = pairKeyEquals(
                      ui.selectedPair,
                      pair
                        ? { caseAId: pair.case_a_id, caseBId: pair.case_b_id }
                        : null,
                    );
                    const intensity = cellIntensity(shared, maxShared);
                    const clickable = shared > 0;
                    return (
                      <td
                        key={column.id}
                        className="border-t px-1 py-1 text-center"
                        style={{ borderColor: "var(--border)" }}
                      >
                        <button
                          type="button"
                          disabled={!clickable}
                          className="mono w-full rounded-[2px] px-1 py-2 text-[11px] transition-colors"
                          style={{
                            background: selected
                              ? "var(--accent-soft)"
                              : intensityBackground(intensity),
                            color: shared > 0 ? "var(--text)" : "var(--text-faint)",
                            border: selected
                              ? "1px solid var(--accent)"
                              : "1px solid transparent",
                            cursor: clickable ? "pointer" : "default",
                          }}
                          title={
                            pair
                              ? `${shared} shared · ${pair.sample_keys.join(", ")}`
                              : "No shared entities"
                          }
                          onClick={() => {
                            if (!clickable) {
                              return;
                            }
                            setUi((state) => selectMatrixPair(state, row.id, column.id));
                          }}
                          data-testid={`matrix-cell-${row.id}-${column.id}`}
                        >
                          {shared > 0 ? shared : "·"}
                        </button>
                      </td>
                    );
                  })}
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>

      <div>
        <h2
          className="mb-2 text-[11px] uppercase tracking-wider"
          style={{ color: "var(--text-faint)" }}
        >
          Bridge entities
        </h2>
        <div className="space-y-2" data-testid="matrix-bridges">
          {visibleBridges.length === 0 && (
            <div className="text-[12px]" style={{ color: "var(--text-muted)" }}>
              {busy
                ? "Loading…"
                : ui.selectedPair
                  ? "No bridges for this case pair under the current filters."
                  : "No bridge entities under the current filters."}
            </div>
          )}
          {visibleBridges.map((bridge) => (
            <article
              key={`${bridge.kind}:${bridge.canonical_key}`}
              className="rounded-[3px] border px-3 py-3"
              style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
              data-testid={`matrix-bridge-${bridge.canonical_key}`}
            >
              <div className="flex flex-wrap items-baseline justify-between gap-2">
                <div>
                  <span
                    className="mono rounded-[2px] border px-1.5 py-0.5 text-[10px] uppercase tracking-wide"
                    style={{ borderColor: "var(--border)", color: "var(--text-faint)" }}
                  >
                    {bridge.kind}
                  </span>
                  <div className="mt-1 text-[13px] font-medium">{bridge.display_label}</div>
                  {bridge.display_label !== bridge.canonical_key && (
                    <div className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                      {bridge.canonical_key}
                    </div>
                  )}
                </div>
                <div className="flex flex-wrap items-center gap-2">
                  <span className="mono text-[11px]" style={{ color: "var(--text-muted)" }}>
                    cases={bridge.case_count}
                  </span>
                  <MarkingPill marking={bridge.highest_marking} />
                </div>
              </div>
              <div className="mt-2 flex flex-wrap gap-1.5">
                {bridge.occurrences.map((occurrence) => (
                  <button
                    key={`${occurrence.investigation_id}:${occurrence.entity_id}`}
                    type="button"
                    className="inline-flex items-center gap-1.5 rounded-[3px] border px-2 py-1 text-[10px] hover:underline"
                    style={{ borderColor: "var(--border)", color: "var(--text)" }}
                    onClick={() =>
                      onJumpToEntity({
                        investigationId: occurrence.investigation_id,
                        entityId: occurrence.entity_id,
                      })
                    }
                    data-testid={`matrix-occ-${occurrence.entity_id}`}
                  >
                    <span>{occurrence.investigation_name}</span>
                    <span className="mono" style={{ color: "var(--text-faint)" }}>
                      · {occurrence.short_ref}
                    </span>
                    <MarkingPill marking={occurrence.entity_marking as Marking} />
                  </button>
                ))}
              </div>
            </article>
          ))}
        </div>
      </div>
    </section>
  );
}
