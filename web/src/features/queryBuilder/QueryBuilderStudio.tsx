import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { ApiClient } from "../../api/client";
import type {
  FacetBucket,
  Marking,
  VisualQueryResultView,
} from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import { formatTimestamp } from "../../lib/format";
import {
  QUERY_BUILDER_MARKINGS,
  QUERY_BUILDER_PROVENANCES,
  QUERY_BUILDER_RECIPES,
  QUERY_BUILDER_TARGETS,
  applyQueryBuilderRecipe,
  canSaveCompiledView,
  downloadQueryBuilderExport,
  facetBarWidth,
  kindsForTarget,
  loadQueryBuilderSession,
  nextQueryBuilderSort,
  patchQueryBuilderState,
  resetQueryBuilderFilters,
  saveQueryBuilderSession,
  sortQueryBuilderRows,
  toVisualQuerySpec,
  toggleFacetFilter,
  toggleListValue,
  type QueryBuilderSortKey,
  type QueryBuilderUiState,
} from "./queryBuilderState";

type Props = {
  client: ApiClient;
  caseId: string;
  caseMarking?: Marking;
  asOf?: string;
  knownAt?: string;
  selectedEntityId: string | null;
  onSelectEntity: (entityId: string) => void;
  onOpenInGraph: (entityId: string) => void;
  onOpenInOql: (query: string) => void;
};

function TelemetryTile({
  label,
  value,
  testId,
}: {
  label: string;
  value: string | number;
  testId: string;
}) {
  return (
    <div
      className="rounded-[3px] border px-3 py-2"
      style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      data-testid={testId}
    >
      <div
        className="text-[10px] font-semibold uppercase tracking-wider"
        style={{ color: "var(--text-faint)" }}
      >
        {label}
      </div>
      <div className="mt-1 mono text-[15px] font-semibold">{value}</div>
    </div>
  );
}

function Chip({
  active,
  label,
  testId,
  onClick,
}: {
  active: boolean;
  label: string;
  testId: string;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      data-testid={testId}
      className="rounded-[3px] border px-2 py-0.5 text-[11px]"
      style={{
        borderColor: active ? "var(--accent)" : "var(--border)",
        background: active ? "var(--accent-soft)" : "transparent",
        color: active ? "var(--text)" : "var(--text-muted)",
      }}
    >
      {label}
    </button>
  );
}

function FacetChart({
  title,
  buckets,
  testId,
  onToggle,
}: {
  title: string;
  buckets: readonly FacetBucket[];
  testId: string;
  onToggle: (key: string) => void;
}) {
  return (
    <section
      className="rounded-[3px] border p-3"
      style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      data-testid={testId}
    >
      <div
        className="mb-2 text-[10px] font-semibold uppercase tracking-wider"
        style={{ color: "var(--text-faint)" }}
      >
        {title}
      </div>
      <div className="flex flex-col gap-1.5">
        {buckets.map((bucket) => (
          <button
            key={bucket.key}
            type="button"
            className="grid grid-cols-[88px_1fr_32px] items-center gap-2 text-left"
            onClick={() => onToggle(bucket.key)}
            data-testid={`${testId}-${bucket.key}`}
          >
            <span className="truncate text-[11px]" style={{ color: "var(--text-muted)" }}>
              {bucket.label}
            </span>
            <span
              className="h-2 rounded-[2px]"
              style={{
                width: `${facetBarWidth(bucket.count, buckets)}%`,
                background: "var(--accent)",
                minWidth: bucket.count > 0 ? 4 : 0,
              }}
            />
            <span className="mono text-right text-[11px]">{bucket.count}</span>
          </button>
        ))}
      </div>
    </section>
  );
}

export function QueryBuilderStudio({
  client,
  caseId,
  caseMarking = "tlp:clear",
  asOf = "",
  knownAt = "",
  selectedEntityId,
  onSelectEntity,
  onOpenInGraph,
  onOpenInOql,
}: Props) {
  const [ui, setUi] = useState<QueryBuilderUiState>(() => loadQueryBuilderSession(caseId));
  const [result, setResult] = useState<VisualQueryResultView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [banner, setBanner] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const sessionCaseId = useRef(caseId);

  useEffect(() => {
    if (sessionCaseId.current !== caseId) {
      sessionCaseId.current = caseId;
      setUi(loadQueryBuilderSession(caseId));
      return;
    }
    saveQueryBuilderSession(caseId, ui);
  }, [caseId, ui]);

  const patch = useCallback((partial: Partial<QueryBuilderUiState>) => {
    setUi((current) => patchQueryBuilderState(current, partial));
  }, []);

  const spec = useMemo(
    () =>
      toVisualQuerySpec(ui, {
        maxMarking: caseMarking,
        asOf,
        knownAt,
      }),
    [asOf, caseMarking, knownAt, ui],
  );

  const reload = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const next = await client.runVisualQuery(caseId, spec);
      setResult(next);
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to run visual query");
    } finally {
      setBusy(false);
    }
  }, [caseId, client, spec]);

  useEffect(() => {
    const handle = window.setTimeout(() => {
      void reload();
    }, 180);
    return () => window.clearTimeout(handle);
  }, [reload]);

  const sortedRows = useMemo(
    () => sortQueryBuilderRows(result?.rows ?? [], ui.sortKey, ui.sortDir),
    [result, ui.sortDir, ui.sortKey],
  );

  const copyOql = async () => {
    if (!result?.compiled_oql) {
      return;
    }
    await navigator.clipboard.writeText(result.compiled_oql);
    setBanner("Copied compiled OQL");
  };

  const saveView = async () => {
    if (!result || !canSaveCompiledView(ui.saveName, result.compiled_oql, ui.confirmSave)) {
      setError("Confirm a view name before saving");
      return;
    }
    try {
      await client.saveView(caseId, {
        name: ui.saveName.trim(),
        query: result.compiled_oql,
        description: "Saved from Visual Query Builder",
        default_max_marking: caseMarking,
      });
      setBanner(`Saved view ${ui.saveName.trim()}`);
      patch({ confirmSave: false });
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to save view");
    }
  };

  const kindOptions = kindsForTarget(ui.target);

  return (
    <div className="flex h-full min-h-0 flex-col" data-testid="query-builder-studio">
      <header
        className="flex flex-wrap items-center justify-between gap-3 border-b px-4 py-3"
        style={{ borderColor: "var(--border)" }}
      >
        <div>
          <div className="text-[13px] font-semibold">Visual Query Builder & Facet Explorer</div>
          <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
            Compose structured ontology queries, inspect TLP-redacted facets, and jump into Graph
            or OQL Studio.
          </div>
        </div>
        <div className="flex items-center gap-2">
          <MarkingPill marking={caseMarking} />
          <button
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)" }}
            onClick={() => result && downloadQueryBuilderExport(result, "json")}
            data-testid="qb-export-json"
          >
            Export JSON
          </button>
          <button
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)" }}
            onClick={() => result && downloadQueryBuilderExport(result, "csv")}
            data-testid="qb-export-csv"
          >
            Export CSV
          </button>
        </div>
      </header>

      {error && (
        <div className="border-b px-4 py-2 text-[12px]" style={{ color: "var(--danger)" }}>
          {error}
        </div>
      )}
      {banner && (
        <div className="border-b px-4 py-2 text-[12px]" style={{ color: "var(--text-muted)" }}>
          {banner}
        </div>
      )}

      <div className="grid min-h-0 flex-1 grid-cols-[260px_1fr] overflow-hidden">
        <aside
          className="overflow-auto border-r p-3"
          style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
          data-testid="qb-facet-rail"
        >
          <div className="mb-3">
            <div className="mb-1 text-[10px] font-semibold uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
              Target
            </div>
            <div className="flex flex-wrap gap-1">
              {QUERY_BUILDER_TARGETS.map((item) => (
                <Chip
                  key={item.id}
                  active={ui.target === item.id}
                  label={item.label}
                  testId={`qb-target-${item.id}`}
                  onClick={() =>
                    patch({
                      target: item.id,
                      kinds: [],
                    })
                  }
                />
              ))}
            </div>
          </div>

          <div className="mb-3">
            <div className="mb-1 text-[10px] font-semibold uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
              Kind
            </div>
            <div className="flex flex-wrap gap-1">
              {kindOptions.map((kind) => (
                <Chip
                  key={kind}
                  active={ui.kinds.includes(kind)}
                  label={kind}
                  testId={`qb-kind-${kind}`}
                  onClick={() => patch({ kinds: toggleListValue(ui.kinds, kind) })}
                />
              ))}
            </div>
          </div>

          <div className="mb-3">
            <div className="mb-1 text-[10px] font-semibold uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
              Provenance
            </div>
            <div className="flex flex-wrap gap-1">
              {QUERY_BUILDER_PROVENANCES.map((item) => (
                <Chip
                  key={item.id}
                  active={ui.provenances.includes(item.id)}
                  label={item.badge}
                  testId={`qb-prov-${item.badge}`}
                  onClick={() => patch({ provenances: toggleListValue(ui.provenances, item.id) })}
                />
              ))}
            </div>
          </div>

          <div className="mb-3">
            <div className="mb-1 text-[10px] font-semibold uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
              TLP Marking
            </div>
            <div className="flex flex-wrap gap-1">
              {QUERY_BUILDER_MARKINGS.map((marking) => (
                <Chip
                  key={marking}
                  active={ui.markings.includes(marking)}
                  label={marking}
                  testId={`qb-marking-${marking}`}
                  onClick={() => patch({ markings: toggleListValue(ui.markings, marking) })}
                />
              ))}
            </div>
          </div>

          <label className="mb-3 block text-[11px]">
            Confidence ≥ {ui.minConfidence.toFixed(2)}
            <input
              type="range"
              min={0}
              max={1}
              step={0.05}
              value={ui.minConfidence}
              onChange={(event) => patch({ minConfidence: Number(event.target.value) })}
              className="mt-1 w-full"
              data-testid="qb-confidence"
            />
          </label>

          <label className="mb-3 block text-[11px]">
            Value contains
            <input
              type="text"
              value={ui.valueContains}
              onChange={(event) => patch({ valueContains: event.target.value })}
              className="mt-1 w-full rounded-[3px] border px-2 py-1"
              style={{ borderColor: "var(--border)", background: "var(--bg-0)" }}
              data-testid="qb-value"
            />
          </label>

          <label className="mb-3 block text-[11px]">
            Predicate
            <input
              type="text"
              value={ui.predicate}
              onChange={(event) => patch({ predicate: event.target.value })}
              className="mt-1 w-full rounded-[3px] border px-2 py-1"
              style={{ borderColor: "var(--border)", background: "var(--bg-0)" }}
              data-testid="qb-predicate"
            />
          </label>

          <div className="mb-3">
            <div className="mb-1 text-[10px] font-semibold uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
              Starter recipes
            </div>
            <div className="flex flex-col gap-1">
              {QUERY_BUILDER_RECIPES.map((recipe) => (
                <button
                  key={recipe.id}
                  type="button"
                  className="rounded-[3px] border px-2 py-1 text-left text-[11px]"
                  style={{ borderColor: "var(--border)" }}
                  onClick={() => setUi((current) => applyQueryBuilderRecipe(current, recipe.id))}
                  data-testid={`qb-recipe-${recipe.id}`}
                >
                  {recipe.label}
                </button>
              ))}
            </div>
          </div>

          <button
            type="button"
            className="w-full rounded-[3px] border px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)" }}
            onClick={() =>
              setUi((current) => {
                const next = resetQueryBuilderFilters(current);
                saveQueryBuilderSession(caseId, next);
                return next;
              })
            }
            data-testid="qb-reset"
          >
            Reset filters
          </button>
        </aside>

        <div className="flex min-h-0 flex-col overflow-auto p-3">
          <div
            className="mb-3 flex flex-wrap items-center gap-2 rounded-[3px] border px-3 py-2"
            style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
            data-testid="qb-oql-strip"
          >
            <code
              className="mono min-w-0 flex-1 break-all text-[12px]"
              data-testid="qb-compiled-oql"
            >
              {result?.compiled_oql ?? "degree >= 0 ORDER BY label ASC LIMIT 100"}
            </code>
            <button
              type="button"
              className="rounded-[3px] border px-2 py-1 text-[11px]"
              style={{ borderColor: "var(--border)" }}
              onClick={() => void copyOql()}
              data-testid="qb-copy-oql"
            >
              Copy OQL
            </button>
            <button
              type="button"
              className="rounded-[3px] border px-2 py-1 text-[11px]"
              style={{ borderColor: "var(--border)" }}
              onClick={() => result && onOpenInOql(result.compiled_oql)}
              data-testid="qb-open-oql"
            >
              Open in OQL Studio
            </button>
            <button
              type="button"
              className="rounded-[3px] border px-2 py-1 text-[11px]"
              style={{ borderColor: "var(--border)" }}
              onClick={() => patch({ confirmSave: true })}
              data-testid="qb-save-view"
            >
              Save as View
            </button>
          </div>

          {ui.confirmSave && (
            <div
              className="mb-3 flex flex-wrap items-center gap-2 rounded-[3px] border px-3 py-2"
              style={{ borderColor: "var(--border)" }}
              data-testid="qb-save-confirm"
            >
              <input
                type="text"
                value={ui.saveName}
                onChange={(event) => patch({ saveName: event.target.value })}
                placeholder="View name"
                className="rounded-[3px] border px-2 py-1 text-[12px]"
                style={{ borderColor: "var(--border)", background: "var(--bg-0)" }}
                data-testid="qb-save-name"
              />
              <button
                type="button"
                className="rounded-[3px] border px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--accent)", color: "var(--accent)" }}
                onClick={() => void saveView()}
                data-testid="qb-save-confirm-btn"
              >
                Confirm save
              </button>
              <button
                type="button"
                className="rounded-[3px] border px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--border)" }}
                onClick={() => patch({ confirmSave: false })}
              >
                Cancel
              </button>
            </div>
          )}

          <div className="mb-3 grid grid-cols-4 gap-2">
            <TelemetryTile label="Matched" value={result?.matched_count ?? 0} testId="qb-kpi-matched" />
            <TelemetryTile
              label="Before filter"
              value={result?.total_before_filter ?? 0}
              testId="qb-kpi-total"
            />
            <TelemetryTile
              label="Shown"
              value={result?.rows.length ?? 0}
              testId="qb-kpi-shown"
            />
            <TelemetryTile
              label="Truncated"
              value={result?.truncated ? "yes" : "no"}
              testId="qb-kpi-truncated"
            />
          </div>

          <div className="mb-3 grid grid-cols-2 gap-2">
            <FacetChart
              title="Kind"
              buckets={result?.facets.by_kind ?? []}
              testId="qb-facet-kind"
              onToggle={(key) => setUi((current) => toggleFacetFilter(current, "kind", key))}
            />
            <FacetChart
              title="Provenance"
              buckets={result?.facets.by_provenance ?? []}
              testId="qb-facet-provenance"
              onToggle={(key) => setUi((current) => toggleFacetFilter(current, "provenance", key))}
            />
            <FacetChart
              title="TLP Marking"
              buckets={result?.facets.by_marking ?? []}
              testId="qb-facet-marking"
              onToggle={(key) => setUi((current) => toggleFacetFilter(current, "marking", key))}
            />
            <FacetChart
              title="Confidence band"
              buckets={result?.facets.by_confidence_band ?? []}
              testId="qb-facet-confidence"
              onToggle={() => undefined}
            />
          </div>

          {(result?.facets.top_predicates.length ?? 0) > 0 && (
            <div className="mb-3">
              <FacetChart
                title="Predicate connections"
                buckets={result?.facets.top_predicates ?? []}
                testId="qb-facet-predicate"
                onToggle={(key) => setUi((current) => toggleFacetFilter(current, "predicate", key))}
              />
            </div>
          )}

          <div
            className="overflow-auto rounded-[3px] border"
            style={{ borderColor: "var(--border)" }}
            data-testid="qb-results"
          >
            <table className="w-full text-left text-[12px]">
              <thead style={{ background: "var(--bg-1)", color: "var(--text-muted)" }}>
                <tr>
                  {(
                    [
                      ["label", "Label"],
                      ["kind", "Kind"],
                      ["provenance", "Prov"],
                      ["marking", "TLP"],
                      ["confidence", "Conf"],
                      ["degree", "Deg"],
                      ["created_at", "Created"],
                    ] as Array<[QueryBuilderSortKey, string]>
                  ).map(([key, label]) => (
                    <th key={key} className="px-2 py-1.5 font-medium">
                      <button
                        type="button"
                        onClick={() => patch(nextQueryBuilderSort(ui.sortKey, ui.sortDir, key))}
                        data-testid={`qb-sort-${key}`}
                      >
                        {label}
                      </button>
                    </th>
                  ))}
                  <th className="px-2 py-1.5 font-medium">Graph</th>
                </tr>
              </thead>
              <tbody>
                {sortedRows.map((row) => {
                  const selected = selectedEntityId === row.id;
                  return (
                    <tr
                      key={row.id}
                      className="cursor-pointer border-t"
                      style={{
                        borderColor: "var(--border)",
                        background: selected ? "var(--accent-soft)" : "transparent",
                      }}
                      onClick={() => {
                        if (row.target === "entities") {
                          onSelectEntity(row.id);
                        }
                      }}
                      data-testid={`qb-row-${row.id}`}
                    >
                      <td className="px-2 py-1.5">
                        <div>{row.label}</div>
                        <div className="text-[10px]" style={{ color: "var(--text-faint)" }}>
                          {row.sublabel}
                        </div>
                      </td>
                      <td className="px-2 py-1.5">{row.kind}</td>
                      <td className="px-2 py-1.5">
                        <ProvenanceBadge provenance={row.provenance} />
                      </td>
                      <td className="px-2 py-1.5">
                        <MarkingPill
                          marking={
                            QUERY_BUILDER_MARKINGS.find((item) => item === row.marking) ??
                            "unmarked"
                          }
                        />
                      </td>
                      <td className="mono px-2 py-1.5">
                        {row.confidence === null || row.confidence === undefined
                          ? "—"
                          : row.confidence.toFixed(2)}
                      </td>
                      <td className="mono px-2 py-1.5">{row.degree}</td>
                      <td className="px-2 py-1.5">{formatTimestamp(row.created_at)}</td>
                      <td className="px-2 py-1.5">
                        {row.target === "entities" && (
                          <button
                            type="button"
                            className="text-[11px]"
                            style={{ color: "var(--accent)" }}
                            onClick={(event) => {
                              event.stopPropagation();
                              onOpenInGraph(row.id);
                            }}
                            data-testid={`qb-graph-${row.id}`}
                          >
                            Open
                          </button>
                        )}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
            {busy && (
              <div className="px-3 py-2 text-[11px]" style={{ color: "var(--text-muted)" }}>
                Running visual query…
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
