import { useCallback, useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import type {
  Marking,
  RelationshipIntelRow,
  RelationshipStudioView,
} from "../../api/types";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import {
  PROVENANCE_PILLS,
  RISK_PILLS,
  cellForKinds,
  clampLimit,
  clampSearch,
  corroborationRate,
  createInitialRelationshipState,
  downloadRelationshipExport,
  formatPercent,
  formatRelationshipCsv,
  formatRelationshipJson,
  heatmapIntensity,
  maxHeatmapCount,
  relationshipExportFilename,
  sortRelationshipRows,
  toRelationshipStudioQuery,
  toggleHeatmapCell,
  type RelationshipSortKey,
  type RelationshipUiState,
} from "./relationshipState";

type Props = {
  client: ApiClient;
  caseId: string;
  caseMarking?: Marking;
  asOf?: string;
  knownAt?: string;
  selectedEntityId: string | null;
  onSelectEntity: (entityId: string) => void;
  onOpenDossier360: (entityId: string) => void;
  onOpenPathfinder: (sourceId: string, targetId: string) => void;
};

const CONTROL = "rounded-[3px] border px-2 py-1 text-[12px]";

export function RelationshipStudio({
  client,
  caseId,
  caseMarking = "tlp:clear",
  asOf = "",
  knownAt = "",
  selectedEntityId,
  onSelectEntity,
  onOpenDossier360,
  onOpenPathfinder,
}: Props) {
  const [ui, setUi] = useState<RelationshipUiState>(() =>
    createInitialRelationshipState(asOf, knownAt),
  );
  const [view, setView] = useState<RelationshipStudioView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const patch = useCallback((partial: Partial<RelationshipUiState>) => {
    setUi((current) => ({ ...current, ...partial }));
  }, []);

  const load = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const next = await client.getRelationshipStudio(
        caseId,
        toRelationshipStudioQuery(ui, { markingCeiling: caseMarking }),
      );
      setView(next);
    } catch (caught) {
      setView(null);
      setError(caught instanceof Error ? caught.message : "relationship studio failed");
    } finally {
      setBusy(false);
    }
  }, [
    caseId,
    caseMarking,
    client,
    ui.asOf,
    ui.kind,
    ui.knownAt,
    ui.limit,
    ui.minConfidence,
    ui.provenance,
    ui.risk,
    ui.search,
    ui.sourceKind,
    ui.targetKind,
    ui.uncorroboratedOnly,
  ]);

  useEffect(() => {
    void load();
  }, [caseId, caseMarking, load]);

  const rows = useMemo(
    () => (view ? sortRelationshipRows(view.relationships, ui.sortKey, ui.sortDir) : []),
    [ui.sortDir, ui.sortKey, view],
  );
  const maxCount = view ? maxHeatmapCount(view) : 0;

  const toggleSort = (key: RelationshipSortKey) => {
    if (ui.sortKey === key) {
      patch({ sortDir: ui.sortDir === "desc" ? "asc" : "desc" });
      return;
    }
    patch({ sortKey: key, sortDir: key === "kind" || key === "source" || key === "target" ? "asc" : "desc" });
  };

  return (
    <div className="flex h-full min-h-0 flex-col" data-testid="relationship-studio">
      <header
        className="flex flex-wrap items-center gap-3 border-b px-4 py-3"
        style={{ borderColor: "var(--border)" }}
      >
        <div>
          <div className="text-[11px] uppercase tracking-wide" style={{ color: "var(--text-muted)" }}>
            Relationship Matrix
          </div>
          <div className="text-[15px] font-semibold">Link Intelligence Studio</div>
        </div>
        <input
          className="min-w-[160px] flex-1 rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
          style={{ borderColor: "var(--border)" }}
          placeholder="Search kind, labels, rationale"
          value={ui.search}
          maxLength={200}
          data-testid="relationship-search"
          onChange={(event) => patch({ search: clampSearch(event.target.value) })}
        />
        <button
          type="button"
          className={CONTROL}
          style={{ borderColor: "var(--border)" }}
          data-testid="relationship-export-json"
          disabled={!view}
          onClick={() => {
            if (!view) {
              return;
            }
            downloadRelationshipExport(
              formatRelationshipJson(view),
              relationshipExportFilename(caseId, "json"),
              "application/json",
            );
          }}
        >
          JSON
        </button>
        <button
          type="button"
          className={CONTROL}
          style={{ borderColor: "var(--border)" }}
          data-testid="relationship-export-csv"
          disabled={!view}
          onClick={() => {
            if (!view) {
              return;
            }
            downloadRelationshipExport(
              formatRelationshipCsv(view),
              relationshipExportFilename(caseId, "csv"),
              "text/csv",
            );
          }}
        >
          CSV
        </button>
      </header>

      {error && (
        <div className="px-4 py-2 text-[12px]" style={{ color: "var(--danger)" }} data-testid="relationship-error">
          {error}
        </div>
      )}
      {busy && (
        <div className="px-4 py-2 text-[12px]" style={{ color: "var(--text-muted)" }} data-testid="relationship-busy">
          Ranking visible relationships…
        </div>
      )}

      {view && (
        <div className="scroll-thin min-h-0 flex-1 overflow-auto p-4">
          <section className="mb-4 grid gap-2 md:grid-cols-5" data-testid="relationship-kpis">
            <Kpi label="Total Visible Links" value={String(view.summary.total_relationships)} testId="relationship-kpi-total" />
            <Kpi label="Corroboration Rate" value={formatPercent(corroborationRate(view))} testId="relationship-kpi-corroboration" />
            <Kpi label="AI-Only Links" value={String(view.summary.ai_only_count)} testId="relationship-kpi-ai" />
            <Kpi label="Reciprocal Pairs" value={String(view.summary.reciprocal_pair_count)} testId="relationship-kpi-reciprocal" />
            <Kpi label="Average Confidence" value={view.summary.average_confidence.toFixed(2)} testId="relationship-kpi-confidence" />
          </section>

          <section className="mb-4 overflow-auto rounded-[4px] border p-3" style={{ borderColor: "var(--border)" }} data-testid="relationship-heatmap">
            <div className="mb-2 text-[12px]" style={{ color: "var(--text-muted)" }}>
              Entity-Kind × Entity-Kind adjacency heatmap
            </div>
            <table className="min-w-full border-collapse text-[11px]">
              <thead>
                <tr>
                  <th className="p-1 text-left">source \\ target</th>
                  {view.adjacency_matrix.kinds.map((kind) => (
                    <th key={kind} className="p-1 text-left">
                      {kind}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {view.adjacency_matrix.kinds.map((sourceKind) => (
                  <tr key={sourceKind}>
                    <th className="p-1 text-left">{sourceKind}</th>
                    {view.adjacency_matrix.kinds.map((targetKind) => {
                      const cell = cellForKinds(view, sourceKind, targetKind);
                      const count = cell?.count ?? 0;
                      const intensity = heatmapIntensity(count, maxCount);
                      const selected = ui.sourceKind === sourceKind && ui.targetKind === targetKind;
                      return (
                        <td key={`${sourceKind}-${targetKind}`} className="p-1">
                          <button
                            type="button"
                            className="w-full rounded-[3px] border px-2 py-2 text-left"
                            style={{
                              borderColor: selected ? "var(--accent, #5b91e0)" : "var(--border)",
                              background: `rgba(91, 145, 224, ${0.08 + intensity * 0.55})`,
                            }}
                            data-testid={`relationship-heatmap-${sourceKind}-${targetKind}`}
                            onClick={() => setUi((current) => toggleHeatmapCell(current, sourceKind, targetKind))}
                          >
                            {count}
                          </button>
                        </td>
                      );
                    })}
                  </tr>
                ))}
              </tbody>
            </table>
          </section>

          <section className="mb-4 flex flex-wrap items-center gap-2" data-testid="relationship-filters">
            <input
              className={CONTROL}
              style={{ borderColor: "var(--border)", background: "transparent" }}
              placeholder="kind"
              value={ui.kind}
              data-testid="relationship-kind"
              onChange={(event) => patch({ kind: event.target.value })}
            />
            <input
              className={CONTROL}
              style={{ borderColor: "var(--border)", background: "transparent" }}
              placeholder="min confidence"
              value={ui.minConfidence}
              data-testid="relationship-min-confidence"
              onChange={(event) => patch({ minConfidence: event.target.value })}
            />
            <label className="flex items-center gap-1 text-[12px]">
              <input
                type="checkbox"
                checked={ui.uncorroboratedOnly}
                data-testid="relationship-uncorroborated"
                onChange={(event) => patch({ uncorroboratedOnly: event.target.checked })}
              />
              Uncorroborated only
            </label>
            <input
              className="w-16 rounded-[3px] border bg-transparent px-1 py-0.5 text-[12px]"
              style={{ borderColor: "var(--border)" }}
              type="number"
              min={1}
              max={500}
              value={ui.limit}
              data-testid="relationship-limit"
              onChange={(event) => patch({ limit: clampLimit(Number(event.target.value)) })}
            />
            {PROVENANCE_PILLS.map((pill) => (
              <button
                key={pill}
                type="button"
                className={CONTROL}
                style={{
                  borderColor: "var(--border)",
                  background: ui.provenance === pill ? "var(--bg-muted, transparent)" : "transparent",
                }}
                data-testid={`relationship-provenance-${pill}`}
                onClick={() => patch({ provenance: ui.provenance === pill ? "" : pill })}
              >
                {pill}
              </button>
            ))}
            {RISK_PILLS.map((pill) => (
              <button
                key={pill}
                type="button"
                className={CONTROL}
                style={{
                  borderColor: "var(--border)",
                  background: ui.risk === pill ? "var(--bg-muted, transparent)" : "transparent",
                }}
                data-testid={`relationship-risk-${pill}`}
                onClick={() => patch({ risk: ui.risk === pill ? "" : pill })}
              >
                {pill}
              </button>
            ))}
          </section>

          <section data-testid="relationship-table">
            <div className="mb-2 text-[12px]" style={{ color: "var(--text-muted)" }}>
              {view.filtered_count} filtered links
              {view.truncated ? " · truncated" : ""}
              {selectedEntityId ? ` · selected ${selectedEntityId}` : ""}
            </div>
            <table className="min-w-full border-collapse text-[12px]">
              <thead>
                <tr>
                  <SortHeader label="Source" onClick={() => toggleSort("source")} />
                  <SortHeader label="Kind" onClick={() => toggleSort("kind")} />
                  <SortHeader label="Target" onClick={() => toggleSort("target")} />
                  <th className="p-1 text-left">Provenance</th>
                  <SortHeader label="Confidence" onClick={() => toggleSort("confidence")} />
                  <SortHeader label="Evidence" onClick={() => toggleSort("corroboration")} />
                  <th className="p-1 text-left">TLP</th>
                  <th className="p-1 text-left">Risk</th>
                  <th className="p-1 text-left">Actions</th>
                </tr>
              </thead>
              <tbody>
                {rows.map((row) => (
                  <RelationshipRow
                    key={row.id}
                    row={row}
                    onSelectEntity={onSelectEntity}
                    onOpenDossier360={onOpenDossier360}
                    onOpenPathfinder={onOpenPathfinder}
                  />
                ))}
              </tbody>
            </table>
          </section>
        </div>
      )}
    </div>
  );
}

function Kpi({ label, value, testId }: { label: string; value: string; testId: string }) {
  return (
    <div className="rounded-[4px] border p-3" style={{ borderColor: "var(--border)" }} data-testid={testId}>
      <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
        {label}
      </div>
      <div className="text-[18px] font-semibold">{value}</div>
    </div>
  );
}

function SortHeader({ label, onClick }: { label: string; onClick: () => void }) {
  return (
    <th className="p-1 text-left">
      <button type="button" className="underline-offset-2 hover:underline" onClick={onClick}>
        {label}
      </button>
    </th>
  );
}

function RelationshipRow({
  row,
  onSelectEntity,
  onOpenDossier360,
  onOpenPathfinder,
}: {
  row: RelationshipIntelRow;
  onSelectEntity: (entityId: string) => void;
  onOpenDossier360: (entityId: string) => void;
  onOpenPathfinder: (sourceId: string, targetId: string) => void;
}) {
  return (
    <tr data-testid={`relationship-row-${row.id}`} className="border-t" style={{ borderColor: "var(--border)" }}>
      <td className="p-1">{row.source_label}</td>
      <td className="p-1">{row.kind}</td>
      <td className="p-1">{row.target_label}</td>
      <td className="p-1">
        <ProvenanceBadge provenance={row.provenance} />
      </td>
      <td className="p-1">
        <div className="flex items-center gap-2">
          <div className="h-1.5 w-16 overflow-hidden rounded-full" style={{ background: "var(--border)" }}>
            <div
              className="h-full"
              style={{ width: `${Math.round(row.confidence * 100)}%`, background: "var(--accent, #5b91e0)" }}
            />
          </div>
          <span>{row.confidence.toFixed(2)}</span>
        </div>
      </td>
      <td className="p-1">{row.corroborating_evidence_count}</td>
      <td className="p-1">{row.marking}</td>
      <td className="p-1">{row.risk_flags.join(", ") || "—"}</td>
      <td className="p-1">
        <div className="flex flex-wrap gap-1">
          <button
            type="button"
            className={CONTROL}
            style={{ borderColor: "var(--border)" }}
            data-testid={`relationship-inspect-source-${row.id}`}
            onClick={() => onSelectEntity(row.source_id)}
          >
            Inspect Source
          </button>
          <button
            type="button"
            className={CONTROL}
            style={{ borderColor: "var(--border)" }}
            data-testid={`relationship-inspect-target-${row.id}`}
            onClick={() => onSelectEntity(row.target_id)}
          >
            Inspect Target
          </button>
          <button
            type="button"
            className={CONTROL}
            style={{ borderColor: "var(--border)" }}
            data-testid={`relationship-dossier-source-${row.id}`}
            onClick={() => onOpenDossier360(row.source_id)}
          >
            Source Dossier 360
          </button>
          <button
            type="button"
            className={CONTROL}
            style={{ borderColor: "var(--border)" }}
            data-testid={`relationship-dossier-target-${row.id}`}
            onClick={() => onOpenDossier360(row.target_id)}
          >
            Target Dossier 360
          </button>
          <button
            type="button"
            className={CONTROL}
            style={{ borderColor: "var(--border)" }}
            data-testid={`relationship-pathfinder-${row.id}`}
            onClick={() => onOpenPathfinder(row.source_id, row.target_id)}
          >
            Pathfinder
          </button>
        </div>
      </td>
    </tr>
  );
}
