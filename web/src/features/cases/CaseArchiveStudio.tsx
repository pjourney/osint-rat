import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { ApiClient } from "../../api/client";
import type {
  ArchiveImportCommitReport,
  CaseStudioView,
  InvestigationSummary,
  Marking,
} from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import { formatTimestamp } from "../../lib/format";
import {
  CASE_ARCHIVE_MARKING_OPTIONS,
  acceptArchiveFileName,
  auditChainLabel,
  canCommitArchiveImport,
  checkArchiveJsonSyntax,
  createInitialCaseArchiveState,
  downloadFormat5Archive,
  filterPortfolioRows,
  formatCountPair,
  provenanceBadgeEntries,
  type CaseArchiveState,
  type CaseArchiveTab,
} from "./caseArchiveState";

type Props = {
  client: ApiClient;
  cases: InvestigationSummary[];
  activeCaseId: string | null;
  caseMarking?: Marking;
  onActivateCase: (investigationId: string) => void;
  onCasesChanged: () => Promise<void> | void;
};

const TABS: Array<{ id: CaseArchiveTab; label: string }> = [
  { id: "portfolio", label: "Case Portfolio & Doctor" },
  { id: "export", label: "Archive Export (Format 5)" },
  { id: "import", label: "Archive Import (Dry-Run → Commit)" },
];

export function CaseArchiveStudio({
  client,
  cases,
  activeCaseId,
  caseMarking = "tlp:clear",
  onActivateCase,
  onCasesChanged,
}: Props) {
  const [state, setState] = useState<CaseArchiveState>(() =>
    createInitialCaseArchiveState(activeCaseId, caseMarking),
  );
  const [studio, setStudio] = useState<CaseStudioView | null>(null);
  const [commit, setCommit] = useState<ArchiveImportCommitReport | null>(null);
  const [newName, setNewName] = useState("");
  const [newDescription, setNewDescription] = useState("");
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  const patch = useCallback((partial: Partial<CaseArchiveState>) => {
    setState((current) => ({ ...current, ...partial }));
  }, []);

  const reloadStudio = useCallback(async () => {
    patch({ busy: true, error: null });
    try {
      const view = await client.caseStudio({
        maxMarking: state.maxMarking,
      });
      setStudio(view);
      patch({ busy: false });
    } catch (err) {
      patch({
        busy: false,
        error: err instanceof Error ? err.message : "Case studio failed",
      });
    }
  }, [client, patch, state.maxMarking]);

  useEffect(() => {
    void reloadStudio();
  }, [reloadStudio]);

  useEffect(() => {
    if (activeCaseId && !state.exportCaseId) {
      patch({ exportCaseId: activeCaseId });
    }
  }, [activeCaseId, patch, state.exportCaseId]);

  const rows = useMemo(
    () => filterPortfolioRows(studio?.cases ?? [], state.search),
    [studio, state.search],
  );

  const onCreateCase = async () => {
    const title = newName.trim();
    if (!title) {
      patch({ error: "Case name is required" });
      return;
    }
    patch({ busy: true, error: null });
    try {
      const created = await client.createInvestigation({
        title,
        summary: newDescription.trim(),
      });
      setNewName("");
      setNewDescription("");
      await onCasesChanged();
      onActivateCase(created.investigation.id);
      await reloadStudio();
    } catch (err) {
      patch({
        busy: false,
        error: err instanceof Error ? err.message : "Create case failed",
      });
    }
  };

  const onPreviewExport = async () => {
    if (!state.exportCaseId) {
      patch({ error: "Select an investigation to export" });
      return;
    }
    patch({ busy: true, error: null });
    try {
      const preview = await client.previewArchiveExport(state.exportCaseId, {
        max_marking: state.maxMarking || undefined,
      });
      patch({ exportPreview: preview, busy: false });
    } catch (err) {
      patch({
        busy: false,
        exportPreview: null,
        error: err instanceof Error ? err.message : "Export preview failed",
      });
    }
  };

  const onDownloadExport = () => {
    if (!state.exportPreview) {
      return;
    }
    const selected = cases.find((item) => item.investigation.id === state.exportCaseId);
    downloadFormat5Archive(state.exportPreview, selected?.investigation.name ?? "case");
  };

  const onLoadFile = async (file: File | undefined) => {
    if (!file) {
      return;
    }
    if (!acceptArchiveFileName(file.name)) {
      patch({ error: "Choose a local .json or .osint archive" });
      return;
    }
    const text = await file.text();
    patch({ importPayload: text, importPreview: null, error: null });
    setCommit(null);
  };

  const onDryRun = async () => {
    const syntax = checkArchiveJsonSyntax(state.importPayload);
    if (!syntax.ok) {
      patch({ error: syntax.message, importPreview: null });
      return;
    }
    patch({ busy: true, error: null });
    try {
      const preview = await client.previewArchiveImport({
        archive_json: state.importPayload,
        target_name: state.importTargetName.trim() || undefined,
      });
      patch({ importPreview: preview, busy: false });
      setCommit(null);
    } catch (err) {
      patch({
        busy: false,
        importPreview: null,
        error: err instanceof Error ? err.message : "Import dry-run failed",
      });
    }
  };

  const onCommitImport = async () => {
    if (!canCommitArchiveImport(state.importPreview, state.importPayload)) {
      patch({ error: "Run a clean dry-run preview before commit" });
      return;
    }
    patch({ busy: true, error: null });
    try {
      const report = await client.commitArchiveImport({
        archive_json: state.importPayload,
        target_name: state.importTargetName.trim() || undefined,
        confirm: true,
      });
      setCommit(report);
      await onCasesChanged();
      onActivateCase(report.investigation_id);
      await reloadStudio();
    } catch (err) {
      patch({
        busy: false,
        error: err instanceof Error ? err.message : "Import commit failed",
      });
    }
  };

  const kpis = studio?.kpis;
  const doctor = studio?.doctor;

  return (
    <div className="flex min-h-0 flex-1 flex-col" data-testid="case-archive-studio">
      <div
        className="border-b px-4 py-3"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      >
        <div
          className="text-[10px] font-semibold uppercase tracking-[0.16em]"
          style={{ color: "var(--text-faint)" }}
        >
          Case Portfolio & Archive Interop
        </div>
        <h2 className="text-[15px] font-semibold tracking-tight">
          Cases & Archives Studio
        </h2>
        <p className="mt-0.5 text-[12px]" style={{ color: "var(--text-muted)" }}>
          Diagnose the local store, export TLP-redacted Format 5 archives, and
          import only into a new case after a zero-writeback dry-run.
        </p>
        <div className="mt-3 flex flex-wrap items-center gap-2">
          <label className="text-[11px]" style={{ color: "var(--text-muted)" }}>
            TLP ceiling
            <select
              className="ml-2 rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
              style={{ borderColor: "var(--border)" }}
              value={state.maxMarking}
              onChange={(event) =>
                patch({
                  maxMarking: event.target.value as Marking | "",
                  exportPreview: null,
                })
              }
              data-testid="cases-max-marking"
            >
              <option value="">none</option>
              {CASE_ARCHIVE_MARKING_OPTIONS.map((marking) => (
                <option key={marking} value={marking}>
                  {marking}
                </option>
              ))}
            </select>
          </label>
        </div>
        <div className="mt-3 flex gap-1" data-testid="cases-tabs">
          {TABS.map((tab) => (
            <button
              key={tab.id}
              type="button"
              className="rounded-[3px] px-2.5 py-1.5 text-[11px] font-medium"
              style={{
                background: state.tab === tab.id ? "var(--accent-soft)" : "transparent",
                color: state.tab === tab.id ? "var(--text)" : "var(--text-muted)",
                boxShadow: state.tab === tab.id ? "inset 0 -2px 0 var(--accent)" : "none",
              }}
              onClick={() => patch({ tab: tab.id, error: null })}
              data-testid={`cases-tab-${tab.id}`}
            >
              {tab.label}
            </button>
          ))}
        </div>
      </div>

      <div className="min-h-0 flex-1 overflow-auto px-4 py-3">
        {state.error && (
          <div
            className="mb-3 rounded-[3px] border px-3 py-2 text-[12px]"
            style={{ borderColor: "rgba(205, 66, 70, 0.45)", color: "#cd4246" }}
            data-testid="cases-error"
          >
            {state.error}
          </div>
        )}

        {state.tab === "portfolio" && (
          <div data-testid="cases-portfolio-tab">
            <div className="mb-3 grid grid-cols-2 gap-2 md:grid-cols-5" data-testid="cases-kpi-strip">
              <Kpi label="Cases" value={kpis?.total_cases ?? 0} />
              <Kpi label="Entities" value={kpis?.total_entities ?? 0} />
              <Kpi label="Pending AI" value={kpis?.pending_ai_reviews ?? 0} />
              <Kpi
                label="Audit chains"
                value={doctor?.all_chains_valid ? "healthy" : "check"}
              />
              <Kpi
                label="Schema / Format"
                value={`V${doctor?.schema_version ?? 17} / F${doctor?.archive_format_version ?? 5}`}
              />
            </div>
            <div
              className="mb-3 rounded-[3px] border px-3 py-2 text-[11px]"
              style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
              data-testid="cases-doctor"
            >
              FTS5 {doctor?.fts5_index_health ?? "…"} · search_index{" "}
              {doctor?.search_index_rows ?? 0} · passive_only=
              {String(doctor?.safety.passive_only ?? true)} · never_auto_merge=
              {String(doctor?.safety.never_auto_merge ?? true)}
            </div>
            <div className="mb-3 flex flex-wrap gap-2">
              <input
                className="min-w-[220px] flex-1 rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px]"
                style={{ borderColor: "var(--border)" }}
                placeholder="Search cases"
                value={state.search}
                onChange={(event) => patch({ search: event.target.value })}
                data-testid="cases-search"
              />
            </div>
            <form
              className="mb-3 flex flex-wrap items-end gap-2 rounded-[3px] border p-3"
              style={{ borderColor: "var(--border)" }}
              onSubmit={(event) => {
                event.preventDefault();
                void onCreateCase();
              }}
              data-testid="cases-create-form"
            >
              <label className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                Name
                <input
                  className="mt-1 block rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
                  style={{ borderColor: "var(--border)" }}
                  value={newName}
                  onChange={(event) => setNewName(event.target.value)}
                  data-testid="cases-create-name"
                />
              </label>
              <label className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                Description
                <input
                  className="mt-1 block min-w-[220px] rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
                  style={{ borderColor: "var(--border)" }}
                  value={newDescription}
                  onChange={(event) => setNewDescription(event.target.value)}
                  data-testid="cases-create-description"
                />
              </label>
              <button
                type="submit"
                className="rounded-[3px] border px-3 py-1.5 text-[12px]"
                style={{ borderColor: "var(--accent)", color: "var(--accent)" }}
                data-testid="cases-create-submit"
              >
                Create New Case
              </button>
            </form>
            <table className="w-full text-left text-[12px]" data-testid="cases-table">
              <thead>
                <tr style={{ color: "var(--text-faint)" }}>
                  <th className="py-1 font-medium">Case</th>
                  <th className="py-1 font-medium">Counts</th>
                  <th className="py-1 font-medium">AI / Watch / Merges</th>
                  <th className="py-1 font-medium">Audit</th>
                  <th className="py-1 font-medium">Updated</th>
                  <th className="py-1 font-medium" />
                </tr>
              </thead>
              <tbody>
                {rows.map((row) => (
                  <tr key={row.investigation_id} className="border-t" style={{ borderColor: "var(--border)" }}>
                    <td className="py-2">
                      <div className="font-medium">{row.name}</div>
                      <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                        {row.description || "—"}
                      </div>
                      <MarkingPill marking={row.marking} />
                    </td>
                    <td className="py-2 mono text-[11px]">
                      E{row.entity_count} · R{row.relationship_count} · O{row.observation_count} · A
                      {row.assertion_count} · F{row.finding_count}
                    </td>
                    <td className="py-2 mono text-[11px]">
                      AI {row.pending_ai_proposal_count} · W {row.active_watch_alert_count} · M{" "}
                      {row.merge_ledger_count}
                    </td>
                    <td className="py-2">
                      <span
                        className="rounded-[2px] px-1.5 py-0.5 text-[10px] uppercase"
                        data-testid={`cases-audit-${row.investigation_id}`}
                        style={{
                          background:
                            row.audit_chain_status === "valid"
                              ? "var(--accent-soft)"
                              : "rgba(205, 66, 70, 0.12)",
                        }}
                      >
                        {auditChainLabel(row.audit_chain_status)}
                      </span>
                    </td>
                    <td className="py-2 text-[11px]">{formatTimestamp(row.updated_at)}</td>
                    <td className="py-2">
                      <button
                        type="button"
                        className="rounded-[3px] border px-2 py-1 text-[11px]"
                        style={{ borderColor: "var(--accent)", color: "var(--accent)" }}
                        onClick={() => onActivateCase(row.investigation_id)}
                        data-testid={`cases-activate-${row.investigation_id}`}
                      >
                        Activate Case
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}

        {state.tab === "export" && (
          <div data-testid="cases-export-tab">
            <div className="mb-3 flex flex-wrap items-end gap-2">
              <label className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                Investigation
                <select
                  className="mt-1 block min-w-[240px] rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
                  style={{ borderColor: "var(--border)" }}
                  value={state.exportCaseId}
                  onChange={(event) =>
                    patch({ exportCaseId: event.target.value, exportPreview: null })
                  }
                  data-testid="cases-export-case"
                >
                  <option value="">Select a case</option>
                  {cases.map((item) => (
                    <option key={item.investigation.id} value={item.investigation.id}>
                      {item.investigation.name}
                    </option>
                  ))}
                </select>
              </label>
              <button
                type="button"
                className="rounded-[3px] border px-3 py-1.5 text-[12px]"
                style={{ borderColor: "var(--accent)", color: "var(--accent)" }}
                onClick={() => void onPreviewExport()}
                data-testid="cases-preview-export"
              >
                Preview Export
              </button>
              <button
                type="button"
                className="rounded-[3px] border px-3 py-1.5 text-[12px]"
                style={{ borderColor: "var(--border)" }}
                onClick={onDownloadExport}
                disabled={!state.exportPreview}
                data-testid="cases-download-archive"
              >
                Download Format 5 JSON
              </button>
            </div>
            {state.exportPreview && (
              <div data-testid="cases-export-preview">
                <div
                  className="mb-2 text-[12px]"
                  data-testid="cases-export-digest"
                  style={{ color: "var(--text-muted)" }}
                >
                  SHA-256 {state.exportPreview.payload_sha256} · {state.exportPreview.byte_size}{" "}
                  bytes · tlp_compliant={String(state.exportPreview.tlp_compliant)} ·
                  zero_writeback={String(state.exportPreview.zero_writeback)}
                </div>
                <div className="mb-2 grid grid-cols-2 gap-2 md:grid-cols-5 text-[12px]">
                  <CountCard
                    label="Entities"
                    value={formatCountPair(
                      state.exportPreview.included.entities,
                      state.exportPreview.redacted.entities,
                    )}
                  />
                  <CountCard
                    label="Relationships"
                    value={formatCountPair(
                      state.exportPreview.included.relationships,
                      state.exportPreview.redacted.relationships,
                    )}
                  />
                  <CountCard
                    label="Observations"
                    value={formatCountPair(
                      state.exportPreview.included.observations,
                      state.exportPreview.redacted.observations,
                    )}
                  />
                  <CountCard
                    label="Assertions"
                    value={formatCountPair(
                      state.exportPreview.included.assertions,
                      state.exportPreview.redacted.assertions,
                    )}
                  />
                  <CountCard
                    label="Findings"
                    value={formatCountPair(
                      state.exportPreview.included.findings,
                      state.exportPreview.redacted.findings,
                    )}
                  />
                </div>
                <div className="mb-2 flex gap-2 text-[11px]" data-testid="cases-export-provenance">
                  {provenanceBadgeEntries(state.exportPreview.provenance_badges).map(
                    ([badge, count]) => (
                      <span key={badge} className="mono">
                        {badge} {count}
                      </span>
                    ),
                  )}
                </div>
              </div>
            )}
          </div>
        )}

        {state.tab === "import" && (
          <div data-testid="cases-import-tab">
            <div className="mb-2 flex flex-wrap gap-2">
              <button
                type="button"
                className="rounded-[3px] border px-3 py-1.5 text-[12px]"
                style={{ borderColor: "var(--border)" }}
                onClick={() => fileInputRef.current?.click()}
                data-testid="cases-load-file"
              >
                Load .json / .osint
              </button>
              <input
                ref={fileInputRef}
                type="file"
                accept=".json,.osint,.osint.json,application/json"
                className="hidden"
                onChange={(event) => {
                  const file = event.target.files?.[0];
                  void onLoadFile(file);
                }}
                data-testid="cases-file-input"
              />
              <button
                type="button"
                className="rounded-[3px] border px-3 py-1.5 text-[12px]"
                style={{ borderColor: "var(--accent)", color: "var(--accent)" }}
                onClick={() => void onDryRun()}
                data-testid="cases-dry-run"
              >
                Dry-Run Preview
              </button>
              <button
                type="button"
                className="rounded-[3px] border px-3 py-1.5 text-[12px]"
                style={{ borderColor: "var(--border)" }}
                disabled={!canCommitArchiveImport(state.importPreview, state.importPayload)}
                onClick={() => void onCommitImport()}
                data-testid="cases-commit-import"
              >
                Confirm Import into New Case
              </button>
            </div>
            <label className="mb-2 block text-[11px]" style={{ color: "var(--text-muted)" }}>
              Target case name override
              <input
                className="mt-1 block w-full rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
                style={{ borderColor: "var(--border)" }}
                value={state.importTargetName}
                onChange={(event) =>
                  patch({ importTargetName: event.target.value, importPreview: null })
                }
                data-testid="cases-target-name"
              />
            </label>
            <textarea
              className="mb-3 h-48 w-full rounded-[3px] border bg-transparent p-2 font-mono text-[11px]"
              style={{ borderColor: "var(--border)" }}
              value={state.importPayload}
              onChange={(event) =>
                patch({ importPayload: event.target.value, importPreview: null })
              }
              data-testid="cases-import-payload"
            />
            {state.importPreview && (
              <div data-testid="cases-import-preview">
                <div
                  className="mb-2 text-[12px]"
                  data-testid="cases-zero-writeback"
                  style={{ color: "var(--text-muted)" }}
                >
                  zero_writeback={String(state.importPreview.zero_writeback)} ·
                  never_overwrites_existing=
                  {String(state.importPreview.never_overwrites_existing)} · proposed{" "}
                  {state.importPreview.proposed_name} · remaps_ids=
                  {String(state.importPreview.remaps_ids)}
                </div>
                <div className="mb-2 text-[12px]">
                  Format {state.importPreview.source_format_version} · E
                  {state.importPreview.counts.entities} · R
                  {state.importPreview.counts.relationships} · O
                  {state.importPreview.counts.observations} · A
                  {state.importPreview.counts.assertions} · F
                  {state.importPreview.counts.findings}
                </div>
                <div className="mb-2 flex gap-2 text-[11px]" data-testid="cases-import-provenance">
                  {provenanceBadgeEntries(state.importPreview.provenance_badges).map(
                    ([badge, count]) => (
                      <span key={badge} className="mono">
                        {badge} {count}
                      </span>
                    ),
                  )}
                </div>
                <div className="text-[11px]" data-testid="cases-import-tlp">
                  {Object.entries(state.importPreview.tlp_distribution)
                    .sort(([left], [right]) => left.localeCompare(right))
                    .map(([marking, count]) => `${marking}:${count}`)
                    .join(" · ")}
                </div>
              </div>
            )}
            {commit && (
              <div className="mt-3 text-[12px]" data-testid="cases-commit-summary">
                Imported {commit.name} ({commit.investigation_id}) · SHA-256{" "}
                {commit.payload_sha256}
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
}

function Kpi({ label, value }: { label: string; value: string | number }) {
  return (
    <div
      className="rounded-[3px] border px-3 py-2"
      style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
    >
      <div className="text-[10px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
        {label}
      </div>
      <div className="text-[14px] font-semibold">{value}</div>
    </div>
  );
}

function CountCard({ label, value }: { label: string; value: string }) {
  return (
    <div className="rounded-[3px] border px-2 py-1.5" style={{ borderColor: "var(--border)" }}>
      <div className="text-[10px] uppercase" style={{ color: "var(--text-faint)" }}>
        {label}
      </div>
      <div>{value}</div>
    </div>
  );
}
