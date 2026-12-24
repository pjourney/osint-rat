import { useCallback, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import { entityKindLabel } from "../../api/client";
import type { AppView, BulkTriageView, Entity, Marking, Provenance } from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import {
  BULK_TRIAGE_OPERATIONS,
  OPERATION_LABELS,
  TLP_OPTIONS,
  bulkTriageExportFilename,
  canApply,
  canPreview,
  createInitialBulkTriageState,
  downloadBulkTriageExport,
  entityDisplayName,
  entityMarking,
  entityTags,
  filterBulkTriageEntities,
  formatBulkTriageCsv,
  formatBulkTriageJson,
  invertVisibleSelection,
  patchBulkTriageState,
  previewFingerprint,
  selectAllVisible,
  toBulkTriageRequest,
  toggleSelected,
  uniqueKinds,
  uniqueTags,
  type BulkTriageOperationKind,
  type BulkTriageUiState,
} from "./bulkTriageState";

type Props = {
  client: ApiClient;
  caseId: string;
  caseMarking?: Marking;
  entities: Entity[];
  selectedEntityId: string | null;
  onSelectEntity: (entityId: string) => void;
  onOpenDossier360: (entityId: string) => void;
  onOpenStudio: (view: AppView) => void;
  onRefreshCase?: () => void;
};

const CONTROL = "rounded-[3px] border px-2 py-1 text-[12px]";
const PROVENANCES: Provenance[] = ["collected", "external", "analyst", "analytical", "agent"];

export function BulkTriageStudio({
  client,
  caseId,
  caseMarking = "tlp:clear",
  entities,
  selectedEntityId,
  onSelectEntity,
  onOpenDossier360,
  onOpenStudio,
  onRefreshCase,
}: Props) {
  const [ui, setUi] = useState<BulkTriageUiState>(() => createInitialBulkTriageState());
  const [preview, setPreview] = useState<BulkTriageView | null>(null);
  const [result, setResult] = useState<BulkTriageView | null>(null);
  const [previewKey, setPreviewKey] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const patch = useCallback((partial: Partial<BulkTriageUiState>) => {
    setUi((current) => patchBulkTriageState(current, partial));
  }, []);

  const visible = useMemo(() => filterBulkTriageEntities(entities, ui), [entities, ui]);
  const kinds = useMemo(() => uniqueKinds(entities), [entities]);
  const tags = useMemo(() => uniqueTags(entities), [entities]);
  const fingerprint = previewFingerprint(ui, caseMarking);
  const applyEnabled = canApply(ui, preview, previewKey, fingerprint) && !busy;
  const report = result ?? preview;

  const runBatch = useCallback(
    async (dryRun: boolean) => {
      const request = toBulkTriageRequest(ui, caseMarking, dryRun);
      if (!request) {
        setError("Select entities and complete the operation parameters.");
        return;
      }
      setBusy(true);
      setError(null);
      try {
        const next = await client.bulkTriageBatch(caseId, request);
        if (dryRun) {
          setPreview(next);
          setResult(null);
          setPreviewKey(previewFingerprint(ui, caseMarking));
        } else {
          setResult(next);
          setPreview(next);
          onRefreshCase?.();
        }
      } catch (caught) {
        setError(caught instanceof Error ? caught.message : "bulk triage failed");
      } finally {
        setBusy(false);
      }
    },
    [caseId, caseMarking, client, onRefreshCase, ui],
  );

  return (
    <div className="flex h-full min-h-0 flex-col" data-testid="bulk-triage-studio">
      <header className="border-b px-4 py-3" style={{ borderColor: "var(--border)" }}>
        <div className="text-[13px] font-semibold">Bulk Triage & Multi-Entity Batch Operations</div>
        <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
          Dry-run is mandatory. Apply writes an audited SHA-256 chain event and never rewrites provenance.
        </div>
      </header>
      <div className="grid min-h-0 flex-1 gap-3 overflow-auto p-3 lg:grid-cols-[minmax(0,1.2fr)_minmax(0,0.8fr)]">
        <section className="min-h-0 rounded-[3px] border p-3" style={{ borderColor: "var(--border)" }} data-testid="bulk-triage-workbench">
          <div className="mb-2 flex flex-wrap gap-2">
            <input
              className={CONTROL}
              placeholder="Search entities"
              value={ui.search}
              onChange={(event) => patch({ search: event.target.value })}
              data-testid="bulk-triage-search"
            />
            <select className={CONTROL} value={ui.kind} onChange={(event) => patch({ kind: event.target.value })} data-testid="bulk-triage-kind">
              <option value="">All kinds</option>
              {kinds.map((kind) => (
                <option key={kind} value={kind}>
                  {kind}
                </option>
              ))}
            </select>
            <select
              className={CONTROL}
              value={ui.provenance}
              onChange={(event) => patch({ provenance: event.target.value as Provenance | "" })}
              data-testid="bulk-triage-provenance"
            >
              <option value="">All provenance</option>
              {PROVENANCES.map((provenance) => (
                <option key={provenance} value={provenance}>
                  {provenance}
                </option>
              ))}
            </select>
            <select
              className={CONTROL}
              value={ui.marking}
              onChange={(event) => patch({ marking: event.target.value as Marking | "" })}
              data-testid="bulk-triage-marking"
            >
              <option value="">All markings</option>
              {TLP_OPTIONS.map((marking) => (
                <option key={marking} value={marking}>
                  {marking}
                </option>
              ))}
            </select>
            <select className={CONTROL} value={ui.tag} onChange={(event) => patch({ tag: event.target.value })} data-testid="bulk-triage-tag">
              <option value="">All tags</option>
              {tags.map((tag) => (
                <option key={tag} value={tag}>
                  {tag}
                </option>
              ))}
            </select>
          </div>
          <div className="mb-2 flex flex-wrap items-center gap-2">
            <button type="button" className={CONTROL} onClick={() => patch({ selectedIds: selectAllVisible(ui.selectedIds, visible) })} data-testid="bulk-triage-select-all">
              Select All Visible
            </button>
            <button type="button" className={CONTROL} onClick={() => patch({ selectedIds: [] })} data-testid="bulk-triage-clear">
              Clear Selection
            </button>
            <button
              type="button"
              className={CONTROL}
              onClick={() => patch({ selectedIds: invertVisibleSelection(ui.selectedIds, visible) })}
              data-testid="bulk-triage-invert"
            >
              Invert Selection
            </button>
            <span className="rounded-full border px-2 py-0.5 text-[11px]" data-testid="bulk-triage-selection-count">
              {ui.selectedIds.length} selected
            </span>
          </div>
          <div className="max-h-[420px] overflow-auto">
            <table className="w-full text-left text-[12px]">
              <thead>
                <tr>
                  <th className="p-1"> </th>
                  <th className="p-1">Entity</th>
                  <th className="p-1">Kind</th>
                  <th className="p-1">Provenance</th>
                  <th className="p-1">TLP</th>
                  <th className="p-1">Tags</th>
                </tr>
              </thead>
              <tbody>
                {visible.map((entity) => (
                  <tr
                    key={entity.id}
                    data-testid={`bulk-triage-row-${entity.id}`}
                    style={{ background: selectedEntityId === entity.id ? "var(--bg-elevated)" : undefined }}
                  >
                    <td className="p-1">
                      <input
                        type="checkbox"
                        checked={ui.selectedIds.includes(entity.id)}
                        onChange={() => patch({ selectedIds: toggleSelected(ui.selectedIds, entity.id) })}
                        data-testid={`bulk-triage-check-${entity.id}`}
                      />
                    </td>
                    <td className="p-1">
                      <button type="button" className="underline" onClick={() => onSelectEntity(entity.id)}>
                        {entityDisplayName(entity)}
                      </button>
                    </td>
                    <td className="p-1">{entityKindLabel(entity.kind)}</td>
                    <td className="p-1">
                      <ProvenanceBadge provenance={entity.provenance} />
                    </td>
                    <td className="p-1">
                      <MarkingPill marking={entityMarking(entity)} />
                    </td>
                    <td className="p-1">{entityTags(entity).join(", ") || "—"}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </section>
        <section className="flex min-h-0 flex-col gap-3">
          <div className="rounded-[3px] border p-3" style={{ borderColor: "var(--border)" }} data-testid="bulk-triage-composer">
            <div className="mb-2 text-[12px] font-semibold">Operation Composer</div>
            <select
              className={`${CONTROL} mb-2 w-full`}
              value={ui.operation}
              onChange={(event) => patch({ operation: event.target.value as BulkTriageOperationKind })}
              data-testid="bulk-triage-operation"
            >
              {BULK_TRIAGE_OPERATIONS.map((operation) => (
                <option key={operation} value={operation}>
                  {OPERATION_LABELS[operation]}
                </option>
              ))}
            </select>
            {ui.operation === "set_marking" && (
              <select
                className={`${CONTROL} mb-2 w-full`}
                value={ui.markingValue}
                onChange={(event) => patch({ markingValue: event.target.value as Marking })}
                data-testid="bulk-triage-marking-value"
              >
                {TLP_OPTIONS.map((marking) => (
                  <option key={marking} value={marking}>
                    {marking}
                  </option>
                ))}
              </select>
            )}
            {(ui.operation === "add_tags" || ui.operation === "remove_tags") && (
              <input
                className={`${CONTROL} mb-2 w-full`}
                placeholder="tags, comma separated"
                value={ui.tagsText}
                onChange={(event) => patch({ tagsText: event.target.value })}
                data-testid="bulk-triage-tags"
              />
            )}
            {ui.operation === "set_confidence" && (
              <input
                className={`${CONTROL} mb-2 w-full`}
                value={ui.confidence}
                onChange={(event) => patch({ confidence: event.target.value })}
                data-testid="bulk-triage-confidence"
              />
            )}
            {ui.operation === "append_analyst_note" && (
              <textarea
                className={`${CONTROL} mb-2 w-full`}
                rows={3}
                value={ui.note}
                onChange={(event) => patch({ note: event.target.value })}
                data-testid="bulk-triage-note"
              />
            )}
            {ui.operation === "add_to_watchlist" && (
              <>
                <input
                  className={`${CONTROL} mb-2 w-full`}
                  placeholder="Watchlist name"
                  value={ui.watchlistName}
                  onChange={(event) => patch({ watchlistName: event.target.value })}
                  data-testid="bulk-triage-watchlist"
                />
                <input
                  className={`${CONTROL} mb-2 w-full`}
                  placeholder="Optional rationale"
                  value={ui.rationale}
                  onChange={(event) => patch({ rationale: event.target.value })}
                  data-testid="bulk-triage-rationale"
                />
              </>
            )}
            <input
              className={`${CONTROL} mb-2 w-full`}
              placeholder="Audit reason (required to apply)"
              value={ui.reason}
              onChange={(event) => patch({ reason: event.target.value })}
              data-testid="bulk-triage-reason"
            />
            <button
              type="button"
              className={CONTROL}
              disabled={!canPreview(ui) || busy}
              onClick={() => void runBatch(true)}
              data-testid="bulk-triage-preview"
            >
              Preview Dry-Run Diff
            </button>
          </div>
          <div className="rounded-[3px] border p-3" style={{ borderColor: "var(--border)" }} data-testid="bulk-triage-drawer">
            <div className="mb-2 text-[12px] font-semibold">Dry-Run Diff & Commit</div>
            {error && (
              <div className="mb-2 text-[12px]" style={{ color: "var(--danger)" }} data-testid="bulk-triage-error">
                {error}
              </div>
            )}
            {report && (
              <>
                <div className="mb-2 flex flex-wrap gap-2 text-[12px]" data-testid="bulk-triage-counts">
                  <span>Targeted {report.counts.targeted}</span>
                  <span>Will Change {report.counts.changed}</span>
                  <span>Unchanged {report.counts.unchanged}</span>
                </div>
                <div className="mb-2 max-h-[240px] overflow-auto text-[12px]">
                  {report.items.map((item) => (
                    <div key={item.entity_id} className="mb-2 border-b pb-1" data-testid={`bulk-triage-diff-${item.entity_id}`}>
                      <div className="flex flex-wrap items-center gap-2">
                        <button type="button" className="underline" onClick={() => onOpenDossier360(item.entity_id)}>
                          {item.label}
                        </button>
                        <ProvenanceBadge provenance={item.provenance} />
                        <span>{item.changed ? "changed" : "unchanged"}</span>
                      </div>
                      <div style={{ color: "var(--text-muted)" }}>
                        {item.before_summary} → {item.after_summary}
                      </div>
                      {item.field_diffs.map((diff) => (
                        <div key={`${item.entity_id}-${diff.field}`}>
                          {diff.field}: {diff.before || "∅"} → {diff.after || "∅"}
                        </div>
                      ))}
                    </div>
                  ))}
                </div>
              </>
            )}
            <div className="flex flex-wrap gap-2">
              <button
                type="button"
                className={CONTROL}
                disabled={!applyEnabled}
                onClick={() => void runBatch(false)}
                data-testid="bulk-triage-apply"
              >
                Apply Batch (Audited)
              </button>
              <button
                type="button"
                className={CONTROL}
                disabled={!report}
                onClick={() =>
                  report &&
                  downloadBulkTriageExport(
                    formatBulkTriageJson(report),
                    bulkTriageExportFilename(caseId, "json"),
                    "application/json",
                  )
                }
                data-testid="bulk-triage-export-json"
              >
                Export JSON
              </button>
              <button
                type="button"
                className={CONTROL}
                disabled={!report}
                onClick={() =>
                  report &&
                  downloadBulkTriageExport(
                    formatBulkTriageCsv(report),
                    bulkTriageExportFilename(caseId, "csv"),
                    "text/csv",
                  )
                }
                data-testid="bulk-triage-export-csv"
              >
                Export CSV
              </button>
            </div>
            {result?.audit_event_id && (
              <div className="mt-2 text-[12px]" data-testid="bulk-triage-audit-id">
                Audit event {result.audit_event_id}
                <div className="mt-1 flex gap-2">
                  <button type="button" className={CONTROL} onClick={() => onOpenStudio("auditChain")} data-testid="bulk-triage-open-audit">
                    Open Audit Chain
                  </button>
                  <button
                    type="button"
                    className={CONTROL}
                    onClick={() => {
                      const first = result.items[0]?.entity_id;
                      if (first) {
                        onOpenDossier360(first);
                      }
                    }}
                    data-testid="bulk-triage-open-dossier"
                  >
                    Open Dossier 360
                  </button>
                </div>
              </div>
            )}
          </div>
        </section>
      </div>
    </div>
  );
}
