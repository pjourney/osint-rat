import { useCallback, useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import type {
  Marking,
  SavedViewStudioRow,
  ViewsStudioPreview,
  ViewsStudioView,
} from "../../api/types";
import { AdmiraltyBadge } from "../../components/AdmiraltyBadge";
import { MarkingPill } from "../../components/MarkingPill";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import { formatTimestamp } from "../../lib/format";
import {
  VIEWS_CEILING_OPTIONS,
  VIEWS_OQL_PRESETS,
  canSaveWorkspaceView,
  createInitialViewsState,
  downloadViewsExport,
  filterStudioRows,
  formatViewsStudioCsv,
  formatViewsStudioJson,
  looksLikeOql,
  patchViewsState,
  previewMatchIds,
  selectedStudioRow,
  syncViewsMarkingCeiling,
  viewsExportFilename,
  type ViewsStudioTab,
  type ViewsStudioUiState,
} from "./viewsState";

type Props = {
  client: ApiClient;
  caseId: string;
  caseMarking?: Marking;
  onSelectEntity: (entityId: string) => void;
  onOpenInGraph: (entityId: string) => void;
  onHighlightInGraph?: (entityIds: string[]) => void;
  onOpenInOql?: (query: string) => void;
  onOpenTimeline?: () => void;
};

const TABS: Array<{ id: ViewsStudioTab; label: string }> = [
  { id: "library", label: "View Library & Bookmarks" },
  { id: "preview", label: "Live Preview & TLP Inspector" },
  { id: "editor", label: "Create / Edit Workspace View" },
];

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

export function ViewsStudio({
  client,
  caseId,
  caseMarking = "tlp:clear",
  onSelectEntity,
  onOpenInGraph,
  onHighlightInGraph,
  onOpenInOql,
  onOpenTimeline,
}: Props) {
  const [ui, setUi] = useState<ViewsStudioUiState>(() => createInitialViewsState(caseMarking));
  const [studio, setStudio] = useState<ViewsStudioView | null>(null);
  const [preview, setPreview] = useState<ViewsStudioPreview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [banner, setBanner] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const patch = useCallback((partial: Partial<ViewsStudioUiState>) => {
    setUi((current) => patchViewsState(current, partial));
  }, []);

  useEffect(() => {
    setUi((current) => syncViewsMarkingCeiling(current, caseMarking));
  }, [caseMarking]);

  const reload = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const next = await client.getViewsStudio(caseId, {
        maxMarking: ui.maxMarking,
        kind: ui.kindFilter || undefined,
        q: ui.query || undefined,
      });
      setStudio(next);
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to load saved views studio");
    } finally {
      setBusy(false);
    }
  }, [caseId, client, ui.kindFilter, ui.maxMarking, ui.query]);

  useEffect(() => {
    void reload();
  }, [reload]);

  const visibleRows = useMemo(
    () => filterStudioRows(studio?.views ?? [], ui.query, ui.kindFilter),
    [studio, ui.kindFilter, ui.query],
  );
  const selected = selectedStudioRow(studio, ui.selectedViewId);

  const runPreview = useCallback(
    async (row: SavedViewStudioRow) => {
      setBusy(true);
      setError(null);
      try {
        const next = await client.previewView(caseId, row.id, { maxMarking: ui.maxMarking });
        setPreview(next);
        patch({ selectedViewId: row.id, tab: "preview" });
      } catch (err) {
        setError(err instanceof Error ? err.message : "preview failed");
      } finally {
        setBusy(false);
      }
    },
    [caseId, client, patch, ui.maxMarking],
  );

  const startEdit = (row: SavedViewStudioRow) => {
    patch({
      tab: "editor",
      selectedViewId: row.id,
      editorName: row.name,
      editorDescription: row.description,
      editorQuery: row.query,
      editorMarking: row.default_max_marking ?? "",
      confirmSave: false,
    });
  };

  const startCreate = () => {
    patch({
      tab: "editor",
      selectedViewId: null,
      editorName: "",
      editorDescription: "",
      editorQuery: VIEWS_OQL_PRESETS[0]?.query ?? "kind = domain LIMIT 25",
      editorMarking: "",
      confirmSave: false,
    });
  };

  const saveEditor = async () => {
    if (!canSaveWorkspaceView(ui.editorName, ui.editorQuery, ui.confirmSave)) {
      setError("Confirm the save and provide a name plus OQL query.");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      if (selected && ui.selectedViewId) {
        await client.updateView(caseId, selected.id, {
          name: ui.editorName.trim(),
          description: ui.editorDescription,
          query: ui.editorQuery.trim(),
          default_max_marking: ui.editorMarking || "clear",
        });
        setBanner(`Updated view ${ui.editorName.trim()}`);
      } else {
        await client.saveView(caseId, {
          name: ui.editorName.trim(),
          description: ui.editorDescription,
          query: ui.editorQuery.trim(),
          default_max_marking: ui.editorMarking || undefined,
        });
        setBanner(`Saved view ${ui.editorName.trim()}`);
      }
      patch({ confirmSave: false, tab: "library" });
      await reload();
    } catch (err) {
      setError(err instanceof Error ? err.message : "save failed");
    } finally {
      setBusy(false);
    }
  };

  const deleteSelected = async (row: SavedViewStudioRow) => {
    if (ui.confirmDeleteId !== row.id) {
      patch({ confirmDeleteId: row.id });
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await client.deleteView(caseId, row.name);
      setBanner(`Deleted view ${row.name}`);
      patch({ confirmDeleteId: null, selectedViewId: null });
      setPreview(null);
      await reload();
    } catch (err) {
      setError(err instanceof Error ? err.message : "delete failed");
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="flex h-full min-h-0 flex-col" data-testid="views-studio">
      <div className="border-b px-4 py-3" style={{ borderColor: "var(--border)" }}>
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <div className="text-[13px] font-semibold">Saved Views & Workspaces Studio</div>
            <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
              Passive library, TLP-safe live preview, and confirmed workspace bookmarks. Zero writeback
              on evaluation.
            </div>
          </div>
          <div className="flex items-center gap-2">
            <MarkingPill marking={ui.maxMarking} />
            <select
              className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
              style={{ borderColor: "var(--border)" }}
              value={ui.maxMarking}
              onChange={(event) => patch({ maxMarking: event.target.value as Marking })}
              data-testid="views-ceiling"
            >
              {VIEWS_CEILING_OPTIONS.map((marking) => (
                <option key={marking} value={marking}>
                  {marking}
                </option>
              ))}
            </select>
          </div>
        </div>
        <div className="mt-3 grid grid-cols-2 gap-2 md:grid-cols-6">
          <TelemetryTile label="Saved views" value={studio?.kpis.total_saved_views ?? "—"} testId="kpi-views" />
          <TelemetryTile label="OQL queries" value={studio?.kpis.oql_query_views ?? "—"} testId="kpi-oql" />
          <TelemetryTile label="Graph lenses" value={studio?.kpis.graph_lens_views ?? "—"} testId="kpi-lenses" />
          <TelemetryTile
            label="Evaluated matches"
            value={studio?.kpis.total_evaluated_matches ?? "—"}
            testId="kpi-matches"
          />
          <TelemetryTile
            label="Errors / warnings"
            value={`${studio?.kpis.views_with_errors ?? 0} / ${studio?.kpis.views_with_warnings ?? 0}`}
            testId="kpi-errors"
          />
          <TelemetryTile
            label="TLP redacted"
            value={studio?.kpis.tlp_redaction_total ?? "—"}
            testId="kpi-tlp"
          />
        </div>
        <div className="mt-3 flex flex-wrap gap-1">
          {TABS.map((tab) => (
            <button
              key={tab.id}
              type="button"
              className="rounded-[3px] px-2 py-1 text-[11px]"
              style={{
                background: ui.tab === tab.id ? "var(--accent-soft)" : "transparent",
                color: ui.tab === tab.id ? "var(--text)" : "var(--text-muted)",
              }}
              onClick={() => patch({ tab: tab.id })}
              data-testid={`views-tab-${tab.id}`}
            >
              {tab.label}
            </button>
          ))}
        </div>
      </div>

      {error && (
        <div className="px-4 py-2 text-[12px]" style={{ color: "var(--danger, #cd4246)" }} data-testid="views-error">
          {error}
        </div>
      )}
      {banner && (
        <div className="px-4 py-2 text-[12px]" style={{ color: "var(--text-muted)" }} data-testid="views-banner">
          {banner}
        </div>
      )}

      <div className="min-h-0 flex-1 overflow-auto p-4">
        {ui.tab === "library" && (
          <div className="flex flex-col gap-3">
            <div className="flex flex-wrap items-center gap-2">
              <input
                className="min-w-[220px] flex-1 rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
                style={{ borderColor: "var(--border)" }}
                placeholder="Search views"
                value={ui.query}
                onChange={(event) => patch({ query: event.target.value })}
                data-testid="views-search"
              />
              {(["", "oql", "graph_lens"] as const).map((kind) => (
                <button
                  key={kind || "all"}
                  type="button"
                  className="rounded-[3px] border px-2 py-1 text-[11px]"
                  style={{
                    borderColor: "var(--border)",
                    background: ui.kindFilter === kind ? "var(--accent-soft)" : "transparent",
                  }}
                  onClick={() => patch({ kindFilter: kind })}
                  data-testid={`views-kind-${kind || "all"}`}
                >
                  {kind === "" ? "All" : kind === "oql" ? "OQL" : "Graph lens"}
                </button>
              ))}
              <button
                type="button"
                className="rounded-[3px] border px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--border)" }}
                onClick={startCreate}
                data-testid="views-create"
              >
                New view
              </button>
              <button
                type="button"
                className="rounded-[3px] border px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--border)" }}
                onClick={() =>
                  downloadViewsExport(
                    formatViewsStudioJson(studio ?? emptyStudio(caseId)),
                    viewsExportFilename(caseId, "json"),
                    "application/json",
                  )
                }
                data-testid="views-export-json"
              >
                Export JSON
              </button>
              <button
                type="button"
                className="rounded-[3px] border px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--border)" }}
                onClick={() =>
                  downloadViewsExport(
                    formatViewsStudioCsv(visibleRows),
                    viewsExportFilename(caseId, "csv"),
                    "text/csv",
                  )
                }
                data-testid="views-export-csv"
              >
                Export CSV
              </button>
            </div>
            {visibleRows.length === 0 ? (
              <div className="text-[12px]" style={{ color: "var(--text-muted)" }} data-testid="views-empty">
                {busy ? "Loading saved views…" : "No saved views match the current filters."}
              </div>
            ) : (
              <div className="flex flex-col gap-2">
                {visibleRows.map((row) => (
                  <article
                    key={row.id}
                    className="rounded-[3px] border p-3"
                    style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
                    data-testid={`views-row-${row.id}`}
                  >
                    <div className="flex flex-wrap items-start justify-between gap-2">
                      <div>
                        <div className="text-[13px] font-semibold">{row.name}</div>
                        <div className="mono text-[11px]" style={{ color: "var(--text-muted)" }}>
                          {row.query}
                        </div>
                        <div className="mt-1 text-[11px]" style={{ color: "var(--text-faint)" }}>
                          {row.kind} · {row.match_count} matches · {row.validation_status} · updated{" "}
                          {formatTimestamp(row.updated_at)}
                        </div>
                      </div>
                      <div className="flex flex-wrap gap-1">
                        <ProvenanceBadge provenance="COL" title={`COL ${row.provenance_mix.COL}`} />
                        <span className="mono text-[10px]">COL {row.provenance_mix.COL}</span>
                        <span className="mono text-[10px]">EXT {row.provenance_mix.EXT}</span>
                        <span className="mono text-[10px]">ANL {row.provenance_mix.ANL}</span>
                        <span className="mono text-[10px]">AI {row.provenance_mix.AI}</span>
                      </div>
                    </div>
                    {row.sample_matches.length > 0 && (
                      <div className="mt-2 flex flex-wrap gap-1">
                        {row.sample_matches.map((sample) => (
                          <button
                            key={sample.entity_id}
                            type="button"
                            className="rounded-[2px] border px-1.5 py-0.5 text-[10px]"
                            style={{ borderColor: "var(--border)" }}
                            onClick={() => onSelectEntity(sample.entity_id)}
                          >
                            {sample.label}
                          </button>
                        ))}
                      </div>
                    )}
                    <div className="mt-2 flex flex-wrap gap-1">
                      <button
                        type="button"
                        className="rounded-[3px] border px-2 py-1 text-[11px]"
                        style={{ borderColor: "var(--border)" }}
                        onClick={() => void runPreview(row)}
                        data-testid={`views-preview-${row.id}`}
                      >
                        Preview Matches
                      </button>
                      <button
                        type="button"
                        className="rounded-[3px] border px-2 py-1 text-[11px]"
                        style={{ borderColor: "var(--border)" }}
                        onClick={() => onOpenInOql?.(row.query)}
                      >
                        Open in OQL Studio
                      </button>
                      <button
                        type="button"
                        className="rounded-[3px] border px-2 py-1 text-[11px]"
                        style={{ borderColor: "var(--border)" }}
                        onClick={() => {
                          const ids = row.sample_matches.map((sample) => sample.entity_id);
                          if (ids.length > 0) {
                            onHighlightInGraph?.(ids);
                            onOpenInGraph(ids[0] ?? "");
                          }
                        }}
                      >
                        Open in Graph Canvas
                      </button>
                      <button
                        type="button"
                        className="rounded-[3px] border px-2 py-1 text-[11px]"
                        style={{ borderColor: "var(--border)" }}
                        onClick={() => startEdit(row)}
                      >
                        Edit
                      </button>
                      <button
                        type="button"
                        className="rounded-[3px] border px-2 py-1 text-[11px]"
                        style={{ borderColor: "var(--border)" }}
                        onClick={() => void deleteSelected(row)}
                        data-testid={`views-delete-${row.id}`}
                      >
                        {ui.confirmDeleteId === row.id ? "Confirm delete" : "Delete"}
                      </button>
                    </div>
                  </article>
                ))}
              </div>
            )}
          </div>
        )}

        {ui.tab === "preview" && (
          <div className="flex flex-col gap-3" data-testid="views-preview-pane">
            {!preview ? (
              <div className="text-[12px]" style={{ color: "var(--text-muted)" }}>
                Select Preview Matches on a library row to evaluate it read-only under the active TLP
                ceiling.
              </div>
            ) : (
              <>
                <div className="text-[12px]">
                  {preview.view.name} · {preview.match_count} matches · {preview.validation_status}
                  {preview.validation_message ? ` · ${preview.validation_message}` : ""}
                </div>
                <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                  Redacted entities: {preview.redaction_counts.entities}. Evaluation is passive and
                  zero-writeback.
                </div>
                <div className="flex flex-wrap gap-1">
                  <button
                    type="button"
                    className="rounded-[3px] border px-2 py-1 text-[11px]"
                    style={{ borderColor: "var(--border)" }}
                    onClick={() => onHighlightInGraph?.(previewMatchIds(preview))}
                  >
                    Highlight all in Graph
                  </button>
                  <button
                    type="button"
                    className="rounded-[3px] border px-2 py-1 text-[11px]"
                    style={{ borderColor: "var(--border)" }}
                    onClick={() => onOpenTimeline?.()}
                  >
                    Open Timeline
                  </button>
                </div>
                <table className="w-full text-left text-[12px]">
                  <thead>
                    <tr style={{ color: "var(--text-faint)" }}>
                      <th className="py-1">Entity</th>
                      <th>Kind</th>
                      <th>Provenance</th>
                      <th>TLP</th>
                      <th>Admiralty</th>
                      <th>Actions</th>
                    </tr>
                  </thead>
                  <tbody>
                    {preview.matches.map((row) => (
                      <tr key={row.entity_id} data-testid={`views-match-${row.entity_id}`}>
                        <td className="py-1">
                          <button type="button" onClick={() => onSelectEntity(row.entity_id)}>
                            {row.label}
                          </button>
                          <div className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                            {row.reference}
                          </div>
                        </td>
                        <td>{row.kind}</td>
                        <td>
                          <ProvenanceBadge provenance={row.provenance} />
                        </td>
                        <td>
                          <MarkingPill marking={row.marking} />
                        </td>
                        <td>
                          <AdmiraltyBadge grade={row.admiralty} />
                        </td>
                        <td>
                          <button
                            type="button"
                            className="text-[11px]"
                            onClick={() => onOpenInGraph(row.entity_id)}
                          >
                            Graph
                          </button>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
                {preview.relationships.length > 0 && (
                  <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                    {preview.relationships.length} relationships among matched entities
                  </div>
                )}
              </>
            )}
          </div>
        )}

        {ui.tab === "editor" && (
          <div className="flex max-w-3xl flex-col gap-3" data-testid="views-editor">
            <label className="text-[11px]" style={{ color: "var(--text-muted)" }}>
              Name
              <input
                className="mt-1 w-full rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
                style={{ borderColor: "var(--border)" }}
                value={ui.editorName}
                onChange={(event) => patch({ editorName: event.target.value })}
                data-testid="views-editor-name"
              />
            </label>
            <label className="text-[11px]" style={{ color: "var(--text-muted)" }}>
              Description
              <input
                className="mt-1 w-full rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
                style={{ borderColor: "var(--border)" }}
                value={ui.editorDescription}
                onChange={(event) => patch({ editorDescription: event.target.value })}
              />
            </label>
            <div className="flex flex-wrap gap-1">
              {VIEWS_OQL_PRESETS.map((preset) => (
                <button
                  key={preset.id}
                  type="button"
                  className="rounded-[3px] border px-2 py-1 text-[11px]"
                  style={{ borderColor: "var(--border)" }}
                  onClick={() => patch({ editorQuery: preset.query })}
                >
                  {preset.label}
                </button>
              ))}
            </div>
            <label className="text-[11px]" style={{ color: "var(--text-muted)" }}>
              OQL query
              <textarea
                className="mt-1 min-h-[96px] w-full rounded-[3px] border bg-transparent px-2 py-1 mono text-[12px]"
                style={{ borderColor: "var(--border)" }}
                value={ui.editorQuery}
                onChange={(event) => patch({ editorQuery: event.target.value })}
                data-testid="views-editor-query"
              />
            </label>
            <div className="text-[11px]" data-testid="views-editor-syntax">
              {looksLikeOql(ui.editorQuery)
                ? "Query is non-empty. Save validates OQL on the server."
                : "Enter an OQL query before saving."}
            </div>
            <label className="text-[11px]" style={{ color: "var(--text-muted)" }}>
              Default max marking
              <select
                className="mt-1 rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
                style={{ borderColor: "var(--border)" }}
                value={ui.editorMarking}
                onChange={(event) => patch({ editorMarking: event.target.value as Marking | "" })}
              >
                <option value="">none</option>
                {VIEWS_CEILING_OPTIONS.map((marking) => (
                  <option key={marking} value={marking}>
                    {marking}
                  </option>
                ))}
              </select>
            </label>
            <label className="flex items-center gap-2 text-[12px]">
              <input
                type="checkbox"
                checked={ui.confirmSave}
                onChange={(event) => patch({ confirmSave: event.target.checked })}
                data-testid="views-editor-confirm"
              />
              Confirm save (writes a hash-chained audit entry)
            </label>
            <button
              type="button"
              className="w-fit rounded-[3px] border px-3 py-1 text-[12px]"
              style={{ borderColor: "var(--border)" }}
              onClick={() => void saveEditor()}
              data-testid="views-editor-save"
            >
              Save workspace view
            </button>
          </div>
        )}
      </div>
    </div>
  );
}

function emptyStudio(caseId: string): ViewsStudioView {
  return {
    investigation_id: caseId,
    kpis: {
      total_saved_views: 0,
      oql_query_views: 0,
      graph_lens_views: 0,
      total_evaluated_matches: 0,
      views_with_errors: 0,
      views_with_warnings: 0,
      tlp_redacted_views: 0,
      tlp_redacted_entities: 0,
      tlp_redaction_total: 0,
    },
    views: [],
    redaction_counts: { entities: 0, relationships: 0, sources: 0, findings: 0 },
    safety: { passive_only: true, zero_writeback: true, tlp_enforced: true },
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}
