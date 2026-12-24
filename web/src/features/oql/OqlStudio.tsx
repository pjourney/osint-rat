import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { ApiClient } from "../../api/client";
import { entityKindLabel } from "../../api/client";
import type { Entity, Marking, OqlMatch, SavedView } from "../../api/types";
import { AdmiraltyBadge } from "../../components/AdmiraltyBadge";
import { MarkingPill } from "../../components/MarkingPill";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import { formatTimestamp } from "../../lib/format";
import {
  OQL_CEILING_OPTIONS,
  OQL_DEFAULT_QUERY,
  OQL_TEMPLATES,
  OQL_TOKEN_CHIPS,
  buildOqlExportRows,
  canSaveView,
  collectMatchEntityIds,
  createInitialSortState,
  downloadOqlExport,
  entityAdmiralty,
  entityMarking,
  formatElapsedMs,
  formatOqlMatchesCsv,
  formatOqlMatchesJson,
  insertTokenAtCursor,
  listAnalystSavedViews,
  nextSortState,
  oqlExportFilename,
  pushRecentQuery,
  sortOqlMatches,
  type OqlSortKey,
  type OqlSortState,
} from "./oqlState";

type Props = {
  client: ApiClient;
  caseId: string;
  entities: Entity[];
  selectedEntityId?: string | null;
  onSelectEntity: (entityId: string) => void;
  onOpenInGraph?: (entityId: string) => void;
  onHighlightInGraph?: (entityIds: string[]) => void;
  initialQuery?: string | null;
  initialQueryToken?: number;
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

export function OqlStudio({
  client,
  caseId,
  entities,
  selectedEntityId = null,
  onSelectEntity,
  onOpenInGraph,
  onHighlightInGraph,
  initialQuery = null,
  initialQueryToken = 0,
}: Props) {
  const editorRef = useRef<HTMLTextAreaElement | null>(null);
  const [query, setQuery] = useState(initialQuery?.trim() ? initialQuery : OQL_DEFAULT_QUERY);
  const [matches, setMatches] = useState<OqlMatch[]>([]);
  const [views, setViews] = useState<SavedView[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [viewName, setViewName] = useState("");
  const [viewDescription, setViewDescription] = useState("");
  const [maxMarking, setMaxMarking] = useState<Marking | "">("");
  const [asOf, setAsOf] = useState("");
  const [sort, setSort] = useState<OqlSortState>(createInitialSortState());
  const [recentQueries, setRecentQueries] = useState<string[]>([]);
  const [lastElapsedLabel, setLastElapsedLabel] = useState<string>("—");
  const [hasRun, setHasRun] = useState(false);

  const entityById = useMemo(() => {
    const map = new Map<string, Entity>();
    for (const entity of entities) {
      map.set(entity.id, entity);
    }
    return map;
  }, [entities]);

  const analystViews = useMemo(() => listAnalystSavedViews(views), [views]);

  const loadViews = useCallback(async () => {
    try {
      const page = await client.listViews(caseId);
      setViews(page.views);
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to load saved views");
    }
  }, [caseId, client]);

  useEffect(() => {
    void loadViews();
  }, [loadViews]);

  useEffect(() => {
    if (initialQuery && initialQuery.trim()) {
      setQuery(initialQuery);
    }
  }, [initialQuery, initialQueryToken]);

  const runQuery = useCallback(
    async (expression: string) => {
      const trimmed = expression.trim();
      if (!trimmed) {
        setError("Enter an OQL expression");
        return;
      }
      setBusy(true);
      setError(null);
      const startedAt = Date.now();
      try {
        const result = await client.evaluateOql(caseId, {
          query: trimmed,
          as_of: asOf.trim() || undefined,
          max_marking: maxMarking || undefined,
        });
        setMatches(result.matches);
        setQuery(trimmed);
        setRecentQueries((history) => pushRecentQuery(history, trimmed));
        setLastElapsedLabel(formatElapsedMs(startedAt, Date.now()));
        setHasRun(true);
      } catch (err) {
        setMatches([]);
        setError(err instanceof Error ? err.message : "OQL evaluation failed");
        setLastElapsedLabel(formatElapsedMs(startedAt, Date.now()));
        setHasRun(true);
      } finally {
        setBusy(false);
      }
    },
    [asOf, caseId, client, maxMarking],
  );

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && event.key === "Enter") {
        const target = event.target as HTMLElement | null;
        if (target?.closest?.("[data-testid='oql-studio']")) {
          event.preventDefault();
          void runQuery(query);
        }
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [query, runQuery]);

  const sortedMatches = useMemo(
    () => sortOqlMatches(matches, sort, entityById),
    [entityById, matches, sort],
  );

  const onSort = (key: OqlSortKey) => {
    setSort((current) => nextSortState(current, key));
  };

  const applyInsert = (token: string) => {
    const editor = editorRef.current;
    const start = editor?.selectionStart ?? query.length;
    const end = editor?.selectionEnd ?? start;
    const next = insertTokenAtCursor(query, token, start, end);
    setQuery(next.query);
    requestAnimationFrame(() => {
      if (!editorRef.current) {
        return;
      }
      editorRef.current.focus();
      editorRef.current.setSelectionRange(next.cursor, next.cursor);
    });
  };

  const onSaveView = async () => {
    if (!canSaveView({ name: viewName, query, busy })) {
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await client.saveView(caseId, {
        name: viewName.trim(),
        query: query.trim(),
        description: viewDescription.trim() || undefined,
        default_max_marking: maxMarking || undefined,
      });
      setViewName("");
      setViewDescription("");
      await loadViews();
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to save view");
    } finally {
      setBusy(false);
    }
  };

  const onRunView = async (name: string) => {
    setBusy(true);
    setError(null);
    const startedAt = Date.now();
    try {
      const result = await client.runView(caseId, name, {
        asOf: asOf.trim() || undefined,
        maxMarking: maxMarking || undefined,
      });
      setQuery(result.view.query);
      setMatches(result.matches);
      setRecentQueries((history) => pushRecentQuery(history, result.view.query));
      setLastElapsedLabel(formatElapsedMs(startedAt, Date.now()));
      setHasRun(true);
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to run view");
      setLastElapsedLabel(formatElapsedMs(startedAt, Date.now()));
    } finally {
      setBusy(false);
    }
  };

  const onDeleteView = async (name: string) => {
    setBusy(true);
    setError(null);
    try {
      await client.deleteView(caseId, name);
      await loadViews();
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to delete view");
    } finally {
      setBusy(false);
    }
  };

  const onExport = (format: "csv" | "json") => {
    const rows = buildOqlExportRows(sortedMatches, entityById);
    if (format === "csv") {
      downloadOqlExport(
        formatOqlMatchesCsv(rows),
        oqlExportFilename(caseId, "csv"),
        "text/csv;charset=utf-8",
      );
      return;
    }
    downloadOqlExport(
      formatOqlMatchesJson(rows),
      oqlExportFilename(caseId, "json"),
      "application/json;charset=utf-8",
    );
  };

  const matchIds = collectMatchEntityIds(sortedMatches);

  return (
    <div className="flex h-full min-h-0 animate-fade-rise" data-testid="oql-studio">
      <aside
        className="flex w-[250px] shrink-0 flex-col border-r"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
        data-testid="oql-saved-views"
      >
        <div className="border-b px-3 py-3" style={{ borderColor: "var(--border)" }}>
          <div
            className="text-[10px] uppercase tracking-[0.14em]"
            style={{ color: "var(--text-faint)" }}
          >
            Saved Views
          </div>
          <div className="mt-2 flex flex-col gap-1.5">
            <input
              value={viewName}
              onChange={(event) => setViewName(event.target.value)}
              placeholder="Name"
              className="min-w-0 rounded-[3px] border bg-transparent px-2 py-1 text-[11px] outline-none"
              style={{ borderColor: "var(--border)" }}
              data-testid="oql-view-name"
            />
            <input
              value={viewDescription}
              onChange={(event) => setViewDescription(event.target.value)}
              placeholder="Description (optional)"
              className="min-w-0 rounded-[3px] border bg-transparent px-2 py-1 text-[11px] outline-none"
              style={{ borderColor: "var(--border)" }}
              data-testid="oql-view-description"
            />
            <button
              type="button"
              className="rounded-[3px] px-2 py-1.5 text-[10px] font-medium"
              style={{ background: "var(--accent)", color: "#f4f8ff" }}
              onClick={() => void onSaveView()}
              disabled={!canSaveView({ name: viewName, query, busy })}
              data-testid="oql-save-view"
            >
              Save current query
            </button>
          </div>
        </div>
        <ul className="min-h-0 flex-1 overflow-auto scroll-thin p-2">
          {analystViews.length === 0 && (
            <li className="px-1 py-3 text-[11px]" style={{ color: "var(--text-faint)" }}>
              No analyst saved views yet.
            </li>
          )}
          {analystViews.map((view) => (
            <li
              key={view.id}
              className="mb-1 rounded-[3px] border px-2 py-2"
              style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
              data-testid={`oql-view-${view.name}`}
            >
              <div className="truncate text-[12px] font-medium">{view.name}</div>
              {view.description ? (
                <div className="mt-0.5 truncate text-[10px]" style={{ color: "var(--text-muted)" }}>
                  {view.description}
                </div>
              ) : null}
              <div className="mono mt-1 truncate text-[10px]" style={{ color: "var(--text-muted)" }}>
                {view.query}
              </div>
              {view.default_max_marking ? (
                <div className="mt-1">
                  <MarkingPill marking={view.default_max_marking as Marking} />
                </div>
              ) : null}
              <div className="mt-2 flex gap-1">
                <button
                  type="button"
                  className="rounded-[2px] border px-2 py-0.5 text-[10px]"
                  style={{ borderColor: "var(--border)" }}
                  onClick={() => void onRunView(view.name)}
                  data-testid={`oql-run-view-${view.name}`}
                >
                  Load
                </button>
                <button
                  type="button"
                  className="rounded-[2px] border px-2 py-0.5 text-[10px]"
                  style={{ borderColor: "var(--border)", color: "var(--danger)" }}
                  onClick={() => void onDeleteView(view.name)}
                  data-testid={`oql-delete-view-${view.name}`}
                >
                  Delete
                </button>
              </div>
            </li>
          ))}
        </ul>
      </aside>

      <div className="flex min-w-0 flex-1 flex-col">
        <header
          className="border-b px-4 py-3"
          style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
        >
          <div
            className="text-[10px] uppercase tracking-[0.14em]"
            style={{ color: "var(--text-faint)" }}
          >
            Interactive OQL Query & Live Graph-Highlight Studio
          </div>
          <h1 className="text-[15px] font-semibold tracking-tight">OQL Studio</h1>
          <p className="mt-0.5 text-[11px]" style={{ color: "var(--text-muted)" }}>
            Passive ontology interrogation only — Cmd/Ctrl+Enter executes. Highlight matches on the
            Graph Workbench without mutating the case.
          </p>
          <div
            className="mt-3 grid gap-2 sm:grid-cols-2 lg:grid-cols-4"
            data-testid="oql-telemetry"
          >
            <TelemetryTile
              label="Matched"
              value={hasRun ? sortedMatches.length : "—"}
              testId="oql-telemetry-matches"
            />
            <TelemetryTile
              label="Execution"
              value={lastElapsedLabel}
              testId="oql-telemetry-timing"
            />
            <TelemetryTile
              label="TLP ceiling"
              value={maxMarking ? maxMarking.toUpperCase() : "NONE"}
              testId="oql-telemetry-ceiling"
            />
            <TelemetryTile
              label="Saved views"
              value={analystViews.length}
              testId="oql-telemetry-views"
            />
          </div>
          {asOf.trim() ? (
            <div
              className="mt-2 inline-flex items-center gap-1.5 rounded-[2px] border px-2 py-0.5 text-[10px] mono"
              style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
              data-testid="oql-as-of-badge"
            >
              as_of {asOf.trim()}
            </div>
          ) : null}
        </header>

        <div className="border-b px-4 py-3" style={{ borderColor: "var(--border)" }}>
          <textarea
            ref={editorRef}
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            rows={3}
            spellCheck={false}
            className="mono w-full rounded-[3px] border bg-transparent px-3 py-2 text-[12px] outline-none"
            style={{ borderColor: "var(--border-strong)", background: "var(--bg-2)" }}
            data-testid="oql-editor"
          />
          <div className="mt-2 flex flex-wrap items-center gap-2">
            <label className="flex items-center gap-1.5 text-[10px]" style={{ color: "var(--text-faint)" }}>
              Ceiling
              <select
                value={maxMarking}
                onChange={(event) => setMaxMarking(event.target.value as Marking | "")}
                className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px] outline-none"
                style={{ borderColor: "var(--border)" }}
                data-testid="oql-max-marking"
              >
                <option value="">None</option>
                {OQL_CEILING_OPTIONS.map((marking) => (
                  <option key={marking} value={marking}>
                    {marking.toUpperCase()}
                  </option>
                ))}
              </select>
            </label>
            <label className="flex items-center gap-1.5 text-[10px]" style={{ color: "var(--text-faint)" }}>
              as_of
              <input
                value={asOf}
                onChange={(event) => setAsOf(event.target.value)}
                placeholder="2024-09-15T14:00:00Z"
                className="w-[190px] rounded-[3px] border bg-transparent px-2 py-1 text-[11px] outline-none mono"
                style={{ borderColor: "var(--border)" }}
                data-testid="oql-as-of"
              />
            </label>
            <button
              type="button"
              className="rounded-[3px] px-3 py-1.5 text-[11px] font-medium"
              style={{ background: "var(--accent)", color: "#f4f8ff" }}
              onClick={() => void runQuery(query)}
              disabled={busy}
              data-testid="oql-run"
            >
              Run query
            </button>
            <span className="text-[10px]" style={{ color: "var(--text-faint)" }}>
              ⌘/Ctrl+Enter
            </span>
          </div>

          <div className="mt-2 flex flex-wrap gap-1.5" data-testid="oql-templates">
            {OQL_TEMPLATES.map((template) => (
              <button
                key={template.id}
                type="button"
                title={template.description}
                className="rounded-[2px] border px-2 py-0.5 text-[10px]"
                style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
                onClick={() => {
                  setQuery(template.query);
                  void runQuery(template.query);
                }}
                data-testid={`oql-template-${template.id}`}
              >
                {template.label}
              </button>
            ))}
          </div>

          <div className="mt-2 flex flex-wrap gap-1" data-testid="oql-token-chips">
            {OQL_TOKEN_CHIPS.map((chip) => (
              <button
                key={chip.id}
                type="button"
                className="rounded-[2px] border px-1.5 py-0.5 mono text-[10px]"
                style={{
                  borderColor: "var(--border)",
                  color: chip.kind === "operator" ? "var(--accent)" : "var(--text-muted)",
                  background: "var(--bg-2)",
                }}
                onClick={() => applyInsert(chip.insert)}
                data-testid={`oql-chip-${chip.id}`}
              >
                {chip.label}
              </button>
            ))}
          </div>

          {recentQueries.length > 0 ? (
            <div className="mt-2 flex flex-wrap gap-1" data-testid="oql-recent">
              {recentQueries.map((item) => (
                <button
                  key={item}
                  type="button"
                  className="max-w-[220px] truncate rounded-[2px] border px-2 py-0.5 mono text-[10px]"
                  style={{ borderColor: "var(--border)", color: "var(--text-faint)" }}
                  onClick={() => {
                    setQuery(item);
                    void runQuery(item);
                  }}
                  data-testid="oql-recent-item"
                >
                  {item}
                </button>
              ))}
            </div>
          ) : null}

          {error && (
            <div
              className="mt-2 rounded-[3px] border px-2 py-1.5 text-[11px]"
              style={{
                borderColor: "rgba(205, 66, 70, 0.45)",
                color: "var(--danger)",
                background: "rgba(205, 66, 70, 0.08)",
              }}
              data-testid="oql-error"
            >
              {error}
            </div>
          )}
        </div>

        <div
          className="flex flex-wrap items-center gap-2 border-b px-4 py-2"
          style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
          data-testid="oql-results-toolbar"
        >
          <button
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[10px] font-medium"
            style={{ borderColor: "var(--border)" }}
            disabled={matchIds.length === 0 || !onHighlightInGraph}
            onClick={() => onHighlightInGraph?.(matchIds)}
            data-testid="oql-highlight-all"
          >
            Highlight All in Graph
          </button>
          <button
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[10px]"
            style={{ borderColor: "var(--border)" }}
            disabled={sortedMatches.length === 0}
            onClick={() => onExport("csv")}
            data-testid="oql-export-csv"
          >
            Export CSV
          </button>
          <button
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[10px]"
            style={{ borderColor: "var(--border)" }}
            disabled={sortedMatches.length === 0}
            onClick={() => onExport("json")}
            data-testid="oql-export-json"
          >
            Export JSON
          </button>
          <span className="text-[10px]" style={{ color: "var(--text-faint)" }}>
            {busy ? "Running…" : `${sortedMatches.length} row(s)`}
          </span>
        </div>

        <div className="min-h-0 flex-1 overflow-auto scroll-thin">
          <table className="w-full border-collapse text-left" data-testid="oql-results">
            <thead>
              <tr>
                {(
                  [
                    ["kind", "Kind"],
                    ["label", "Entity"],
                    ["provenance", "Provenance"],
                    ["degree", "Degree"],
                    ["created_at", "Created"],
                  ] as Array<[OqlSortKey, string]>
                ).map(([key, label]) => (
                  <th
                    key={key}
                    className="sticky top-0 border-b px-3 py-2 text-[10px] uppercase tracking-wider"
                    style={{
                      borderColor: "var(--border)",
                      background: "var(--bg-1)",
                      color: "var(--text-faint)",
                    }}
                  >
                    <button type="button" onClick={() => onSort(key)} data-testid={`oql-sort-${key}`}>
                      {label}
                      {sort.key === key ? (sort.ascending ? " ↑" : " ↓") : ""}
                    </button>
                  </th>
                ))}
                <th
                  className="sticky top-0 border-b px-3 py-2 text-[10px] uppercase tracking-wider"
                  style={{
                    borderColor: "var(--border)",
                    background: "var(--bg-1)",
                    color: "var(--text-faint)",
                  }}
                >
                  Marking / Admiralty
                </th>
                <th
                  className="sticky top-0 border-b px-3 py-2 text-[10px] uppercase tracking-wider"
                  style={{
                    borderColor: "var(--border)",
                    background: "var(--bg-1)",
                    color: "var(--text-faint)",
                  }}
                >
                  Actions
                </th>
              </tr>
            </thead>
            <tbody>
              {sortedMatches.length === 0 && (
                <tr>
                  <td
                    colSpan={7}
                    className="px-3 py-8 text-center text-[12px]"
                    style={{ color: "var(--text-muted)" }}
                  >
                    {busy ? "Running…" : "No matches. Run a query or load a saved view."}
                  </td>
                </tr>
              )}
              {sortedMatches.map((match) => {
                const entity = entityById.get(match.entity_id);
                const marking = entityMarking(entity);
                const admiralty = entityAdmiralty(entity);
                return (
                  <tr
                    key={match.entity_id}
                    className="border-b"
                    style={{
                      borderColor: "var(--border)",
                      background:
                        selectedEntityId === match.entity_id ? "var(--accent-soft)" : "transparent",
                    }}
                    data-testid={`oql-match-${match.entity_id}`}
                  >
                    <td className="px-3 py-2">
                      <span
                        className="mono inline-flex rounded-[2px] border px-1.5 py-[1px] text-[10px] uppercase tracking-wide"
                        style={{
                          borderColor: "var(--border)",
                          color: "var(--text-muted)",
                          background: "var(--bg-2)",
                        }}
                        data-testid="oql-kind-badge"
                      >
                        {entityKindLabel(match.kind)}
                      </span>
                    </td>
                    <td className="px-3 py-2">
                      <div className="text-[12px] font-medium">{match.label || match.value}</div>
                      <div className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                        {match.value}
                      </div>
                    </td>
                    <td className="px-3 py-2">
                      {entity ? <ProvenanceBadge provenance={entity.provenance} /> : null}
                    </td>
                    <td className="mono px-3 py-2 text-[11px]">{match.degree}</td>
                    <td className="mono px-3 py-2 text-[11px]">
                      {formatTimestamp(match.created_at)}
                    </td>
                    <td className="px-3 py-2">
                      <div className="flex flex-wrap items-center gap-1.5">
                        {marking ? <MarkingPill marking={marking} /> : null}
                        {admiralty ? <AdmiraltyBadge grade={admiralty} /> : (
                          <span className="text-[10px]" style={{ color: "var(--text-faint)" }}>
                            —
                          </span>
                        )}
                      </div>
                    </td>
                    <td className="px-3 py-2">
                      <div className="flex flex-wrap gap-1">
                        <button
                          type="button"
                          className="rounded-[2px] border px-2 py-0.5 text-[10px]"
                          style={{ borderColor: "var(--border)" }}
                          onClick={() => onSelectEntity(match.entity_id)}
                          data-testid={`oql-inspect-${match.entity_id}`}
                        >
                          Inspect
                        </button>
                        {onOpenInGraph ? (
                          <button
                            type="button"
                            className="rounded-[2px] border px-2 py-0.5 text-[10px]"
                            style={{ borderColor: "var(--border)", color: "var(--accent)" }}
                            onClick={() => onOpenInGraph(match.entity_id)}
                            data-testid={`oql-open-graph-${match.entity_id}`}
                          >
                            Open in Graph
                          </button>
                        ) : null}
                      </div>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      </div>
    </div>
  );
}

/** @deprecated Prefer OqlStudio — kept as a stable alias for older imports. */
export const OqlConsole = OqlStudio;
