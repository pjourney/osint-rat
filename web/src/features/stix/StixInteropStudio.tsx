import { useEffect, useMemo, useRef, useState } from "react";
import type { ApiClient } from "../../api/client";
import type { Marking, StixImportCommitReport } from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import {
  STIX_MARKING_OPTIONS,
  STIX_SAMPLE_BUNDLE,
  acceptStixFileName,
  canCommitStixPreview,
  checkJsonSyntax,
  createInitialStixState,
  downloadIndicatorsCsv,
  downloadStixBundle,
  filterIndicatorRows,
  formatBundleJson,
  groupImportConflicts,
  importPreviewSummary,
  typeCountEntries,
  uniqueStixTypes,
  type StixStudioState,
} from "./stixState";

type Props = {
  client: ApiClient;
  caseId: string;
  caseMarking?: Marking;
  onSelectEntity: (entityId: string) => void;
  onOpenInGraph: (entityId: string) => void;
};

export function StixInteropStudio({
  client,
  caseId,
  caseMarking = "tlp:clear",
  onSelectEntity,
  onOpenInGraph,
}: Props) {
  const [state, setState] = useState<StixStudioState>(() =>
    createInitialStixState(caseMarking),
  );
  const [commit, setCommit] = useState<StixImportCommitReport | null>(null);
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  const patch = (partial: Partial<StixStudioState>) => {
    setState((current) => ({ ...current, ...partial }));
  };

  useEffect(() => {
    let cancelled = false;
    const load = async () => {
      patch({ busy: true, error: null });
      try {
        const preview = await client.previewStix(caseId, {
          max_marking: state.maxMarking,
        });
        if (!cancelled) {
          patch({ preview, busy: false });
        }
      } catch (err) {
        if (!cancelled) {
          patch({
            busy: false,
            preview: null,
            error: err instanceof Error ? err.message : "STIX preview failed",
          });
        }
      }
    };
    void load();
    return () => {
      cancelled = true;
    };
  }, [client, caseId, state.maxMarking]);

  const indicators = state.preview?.indicators ?? [];
  const filtered = useMemo(
    () =>
      filterIndicatorRows(
        indicators,
        state.query,
        state.typeFilter,
        state.tlpFilter,
      ),
    [indicators, state.query, state.typeFilter, state.tlpFilter],
  );
  const typeOptions = uniqueStixTypes(indicators);
  const counts = typeCountEntries(state.preview?.summary.counts_by_type);
  const importSummary = state.importPreview
    ? importPreviewSummary(state.importPreview)
    : null;
  const conflicts = state.importPreview
    ? groupImportConflicts(state.importPreview)
    : null;
  const commitEnabled = canCommitStixPreview(state.importPreview) && !state.busy;

  const onPickFile = async (file: File | undefined) => {
    if (!file) {
      return;
    }
    if (!acceptStixFileName(file.name)) {
      patch({ error: "Choose a local .json STIX 2.1 bundle" });
      return;
    }
    try {
      const text = await file.text();
      patch({
        importPayload: text,
        importPreview: null,
        error: null,
      });
      setCommit(null);
    } catch (err) {
      patch({
        error: err instanceof Error ? err.message : "could not read file",
      });
    }
  };

  const onDryRun = async () => {
    const syntax = checkJsonSyntax(state.importPayload);
    if (!syntax.ok) {
      patch({ error: syntax.message, importPreview: null });
      return;
    }
    patch({ busy: true, error: null });
    setCommit(null);
    try {
      const parsed: unknown = JSON.parse(state.importPayload);
      const preview = await client.previewStixImport(caseId, {
        bundle: parsed,
        source_label: "stix-interop-studio",
        provenance: "external",
      });
      patch({ importPreview: preview, busy: false });
    } catch (err) {
      patch({
        busy: false,
        importPreview: null,
        error: err instanceof Error ? err.message : "dry-run failed",
      });
    }
  };

  const onCommit = async () => {
    if (!canCommitStixPreview(state.importPreview)) {
      return;
    }
    patch({ busy: true, error: null });
    try {
      const parsed: unknown = JSON.parse(state.importPayload);
      const report = await client.commitStixImport(caseId, {
        bundle: parsed,
        source_label: "stix-interop-studio",
        provenance: "external",
        confirm: true,
      });
      setCommit(report);
      patch({ busy: false, importPreview: null });
    } catch (err) {
      patch({
        busy: false,
        error: err instanceof Error ? err.message : "commit failed",
      });
    }
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col" data-testid="stix-studio">
      <div
        className="border-b px-4 py-3"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      >
        <div
          className="text-[10px] font-semibold uppercase tracking-[0.16em]"
          style={{ color: "var(--text-faint)" }}
        >
          Threat-Intel Interoperability
        </div>
        <h2 className="text-[15px] font-semibold tracking-tight">
          STIX 2.1 Indicator Studio
        </h2>
        <p className="mt-0.5 text-[12px]" style={{ color: "var(--text-muted)" }}>
          Inspect, redact, and export STIX 2.1 bundles. Imports stay EXT, dry-run
          first, and never auto-merge duplicates.
        </p>
        <div className="mt-3 flex gap-1" data-testid="stix-tabs">
          {(
            [
              ["export", "Export & Indicator Explorer"],
              ["import", "STIX 2.1 Import & Validation"],
            ] as const
          ).map(([id, label]) => (
            <button
              key={id}
              type="button"
              className="rounded-[3px] px-2.5 py-1.5 text-[11px] font-medium"
              style={{
                background: state.tab === id ? "var(--accent-soft)" : "transparent",
                color: state.tab === id ? "var(--text)" : "var(--text-muted)",
                boxShadow:
                  state.tab === id ? "inset 0 -2px 0 var(--accent)" : "none",
              }}
              onClick={() => patch({ tab: id, error: null })}
              data-testid={`stix-tab-${id}`}
            >
              {label}
            </button>
          ))}
        </div>
      </div>

      <div className="min-h-0 flex-1 overflow-auto px-4 py-3">
        {state.error && (
          <div
            className="mb-3 rounded-[3px] border px-3 py-2 text-[12px]"
            style={{
              borderColor: "rgba(205, 66, 70, 0.45)",
              color: "#cd4246",
            }}
            data-testid="stix-error"
          >
            {state.error}
          </div>
        )}

        {state.tab === "export" && (
          <div data-testid="stix-export-tab">
            <div className="flex flex-wrap items-end gap-3">
              <label
                className="flex flex-col gap-1 text-[11px]"
                style={{ color: "var(--text-muted)" }}
              >
                TLP ceiling
                <select
                  className="rounded-[3px] border px-2 py-1.5 text-[12px]"
                  style={{
                    borderColor: "var(--border)",
                    background: "var(--bg-0)",
                    color: "var(--text)",
                  }}
                  value={state.maxMarking}
                  onChange={(event) =>
                    patch({ maxMarking: event.target.value as Marking })
                  }
                  data-testid="stix-max-marking"
                >
                  {STIX_MARKING_OPTIONS.map((option) => (
                    <option key={option} value={option}>
                      {option}
                    </option>
                  ))}
                </select>
              </label>
              <button
                type="button"
                className="rounded-[3px] border px-2.5 py-1.5 text-[11px] font-medium"
                style={{ borderColor: "var(--border)", color: "var(--text)" }}
                onClick={() => {
                  if (state.preview) {
                    downloadStixBundle(state.preview.bundle, caseId);
                  }
                }}
                disabled={!state.preview}
                data-testid="stix-download-bundle"
              >
                Download STIX 2.1 (.json)
              </button>
              <button
                type="button"
                className="rounded-[3px] border px-2.5 py-1.5 text-[11px] font-medium"
                style={{ borderColor: "var(--border)", color: "var(--text)" }}
                onClick={() => downloadIndicatorsCsv(filtered, caseId)}
                disabled={filtered.length === 0}
                data-testid="stix-download-csv"
              >
                Export Indicators (.csv)
              </button>
            </div>

            {state.preview && (
              <div
                className="mt-3 rounded-[3px] border px-3 py-2 text-[12px]"
                style={{
                  borderColor: "var(--border)",
                  background: "var(--bg-1)",
                }}
                data-testid="stix-redaction-banner"
              >
                TLP ceiling {state.preview.summary.max_marking_applied} ·{" "}
                {state.preview.summary.redacted_entities_omitted} entit
                {state.preview.summary.redacted_entities_omitted === 1
                  ? "y"
                  : "ies"}{" "}
                omitted · {state.preview.summary.total_objects} objects ·{" "}
                {state.preview.summary.tlp_compliant
                  ? "TLP compliant"
                  : "TLP review required"}
                <div className="mt-1 flex flex-wrap gap-1.5">
                  {counts.map((item) => (
                    <span
                      key={item.type}
                      className="rounded-[2px] px-1.5 py-0.5 text-[10px] mono"
                      style={{
                        background: "var(--accent-soft)",
                        color: "var(--text-muted)",
                      }}
                    >
                      {item.type} {item.count}
                    </span>
                  ))}
                </div>
              </div>
            )}

            <div className="mt-3 flex flex-wrap gap-2">
              <input
                className="min-w-[180px] flex-1 rounded-[3px] border px-2 py-1.5 text-[12px]"
                style={{
                  borderColor: "var(--border)",
                  background: "var(--bg-0)",
                  color: "var(--text)",
                }}
                placeholder="Filter indicators"
                value={state.query}
                onChange={(event) => patch({ query: event.target.value })}
                data-testid="stix-indicator-search"
              />
              <select
                className="rounded-[3px] border px-2 py-1.5 text-[12px]"
                style={{
                  borderColor: "var(--border)",
                  background: "var(--bg-0)",
                  color: "var(--text)",
                }}
                value={state.typeFilter}
                onChange={(event) => patch({ typeFilter: event.target.value })}
                data-testid="stix-type-filter"
              >
                <option value="all">All types</option>
                {typeOptions.map((type) => (
                  <option key={type} value={type}>
                    {type}
                  </option>
                ))}
              </select>
              <select
                className="rounded-[3px] border px-2 py-1.5 text-[12px]"
                style={{
                  borderColor: "var(--border)",
                  background: "var(--bg-0)",
                  color: "var(--text)",
                }}
                value={state.tlpFilter}
                onChange={(event) => patch({ tlpFilter: event.target.value })}
                data-testid="stix-tlp-filter"
              >
                <option value="all">All TLP</option>
                {STIX_MARKING_OPTIONS.map((option) => (
                  <option key={option} value={option}>
                    {option}
                  </option>
                ))}
              </select>
            </div>

            <div className="mt-3 overflow-auto">
              <table
                className="w-full min-w-[720px] border-collapse text-left text-[12px]"
                data-testid="stix-indicator-table"
              >
                <thead>
                  <tr style={{ color: "var(--text-faint)" }}>
                    <th className="border-b px-2 py-1.5 font-medium" style={{ borderColor: "var(--border)" }}>
                      Type
                    </th>
                    <th className="border-b px-2 py-1.5 font-medium" style={{ borderColor: "var(--border)" }}>
                      Name / pattern
                    </th>
                    <th className="border-b px-2 py-1.5 font-medium" style={{ borderColor: "var(--border)" }}>
                      TLP
                    </th>
                    <th className="border-b px-2 py-1.5 font-medium" style={{ borderColor: "var(--border)" }}>
                      Provenance
                    </th>
                    <th className="border-b px-2 py-1.5 font-medium" style={{ borderColor: "var(--border)" }}>
                      Actions
                    </th>
                  </tr>
                </thead>
                <tbody>
                  {filtered.map((row) => (
                    <tr key={row.stix_id}>
                      <td className="border-b px-2 py-1.5 mono" style={{ borderColor: "var(--border)" }}>
                        {row.stix_type}
                      </td>
                      <td className="border-b px-2 py-1.5" style={{ borderColor: "var(--border)" }}>
                        {row.pattern ?? row.value ?? row.name}
                      </td>
                      <td className="border-b px-2 py-1.5" style={{ borderColor: "var(--border)" }}>
                        <MarkingPill marking={(row.marking as Marking) || "unmarked"} />
                      </td>
                      <td className="border-b px-2 py-1.5" style={{ borderColor: "var(--border)" }}>
                        <ProvenanceBadge provenance={row.provenance} />
                      </td>
                      <td className="border-b px-2 py-1.5" style={{ borderColor: "var(--border)" }}>
                        {row.entity_id && (
                          <span className="flex gap-1">
                            <button
                              type="button"
                              className="rounded-[3px] border px-1.5 py-0.5 text-[10px]"
                              style={{ borderColor: "var(--border)" }}
                              onClick={() => onSelectEntity(row.entity_id ?? "")}
                              data-testid={`stix-inspect-${row.stix_id}`}
                            >
                              Inspect Entity
                            </button>
                            <button
                              type="button"
                              className="rounded-[3px] border px-1.5 py-0.5 text-[10px]"
                              style={{ borderColor: "var(--border)" }}
                              onClick={() => onOpenInGraph(row.entity_id ?? "")}
                              data-testid={`stix-graph-${row.stix_id}`}
                            >
                              Open in Graph
                            </button>
                          </span>
                        )}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>

            <pre
              className="mt-3 max-h-[280px] overflow-auto rounded-[3px] border p-3 text-[11px] mono"
              style={{
                borderColor: "var(--border)",
                background: "var(--bg-0)",
                color: "var(--text-muted)",
              }}
              data-testid="stix-bundle-json"
            >
              {state.preview ? formatBundleJson(state.preview.bundle) : "Loading STIX preview…"}
            </pre>
          </div>
        )}

        {state.tab === "import" && (
          <div data-testid="stix-import-tab">
            <div className="flex flex-wrap gap-2">
              <button
                type="button"
                className="rounded-[3px] border px-2.5 py-1.5 text-[11px] font-medium"
                style={{ borderColor: "var(--border)", color: "var(--text)" }}
                onClick={() =>
                  patch({
                    importPayload: STIX_SAMPLE_BUNDLE,
                    importPreview: null,
                    error: null,
                  })
                }
                data-testid="stix-load-sample"
              >
                Load Sample
              </button>
              <button
                type="button"
                className="rounded-[3px] border px-2.5 py-1.5 text-[11px] font-medium"
                style={{ borderColor: "var(--border)", color: "var(--text)" }}
                onClick={() => fileInputRef.current?.click()}
                data-testid="stix-load-file"
              >
                Load local .json
              </button>
              <input
                ref={fileInputRef}
                type="file"
                accept=".json,application/json"
                className="hidden"
                onChange={(event) => {
                  void onPickFile(event.target.files?.[0]);
                }}
                data-testid="stix-file-input"
              />
              <button
                type="button"
                className="rounded-[3px] border px-2.5 py-1.5 text-[11px] font-medium"
                style={{ borderColor: "var(--border)", color: "var(--text)" }}
                onClick={() => {
                  void onDryRun();
                }}
                disabled={state.busy}
                data-testid="stix-dry-run"
              >
                Validate & Dry-Run Preview
              </button>
              <button
                type="button"
                className="rounded-[3px] px-2.5 py-1.5 text-[11px] font-medium"
                style={{
                  background: commitEnabled ? "var(--accent)" : "var(--bg-1)",
                  color: commitEnabled ? "#f4f8ff" : "var(--text-faint)",
                }}
                onClick={() => {
                  void onCommit();
                }}
                disabled={!commitEnabled}
                data-testid="stix-commit"
              >
                Commit to Investigation (EXT Provenance)
              </button>
            </div>

            <textarea
              className="mt-3 min-h-[180px] w-full rounded-[3px] border p-2 text-[12px] mono"
              style={{
                borderColor: "var(--border)",
                background: "var(--bg-0)",
                color: "var(--text)",
              }}
              value={state.importPayload}
              onChange={(event) =>
                patch({
                  importPayload: event.target.value,
                  importPreview: null,
                })
              }
              data-testid="stix-import-payload"
            />

            {state.importPreview && importSummary && conflicts && (
              <div className="mt-3" data-testid="stix-import-preview">
                <div
                  className="rounded-[3px] border px-3 py-2 text-[12px]"
                  style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
                  data-testid="stix-zero-writeback"
                >
                  Dry-run only (`zero_writeback: {String(state.importPreview.zero_writeback)}`) ·
                  provenance {state.importPreview.provenance} · never auto-merge:{" "}
                  {String(state.importPreview.never_auto_merge)}
                </div>
                <div className="mt-2 text-[12px]" style={{ color: "var(--text-muted)" }}>
                  {importSummary.newEntities} new · {importSummary.duplicates} potential
                  duplicates · {importSummary.relationships} relationships ·{" "}
                  {importSummary.skipped} skipped
                </div>

                {conflicts.duplicates.length > 0 && (
                  <div
                    className="mt-3 rounded-[3px] border px-3 py-2 text-[12px]"
                    style={{
                      borderColor: "rgba(200, 150, 40, 0.4)",
                      background: "rgba(200, 150, 40, 0.08)",
                    }}
                    data-testid="stix-duplicate-warnings"
                  >
                    Potential duplicates are flagged for human review and are never
                    auto-merged.
                    <ul className="mt-1 space-y-1">
                      {conflicts.duplicates.map((item) => (
                        <li key={`${item.kind}:${item.value}`}>
                          {item.kind} {item.value}
                          {item.existing_ref ? ` ↔ ${item.existing_ref}` : ""}
                        </li>
                      ))}
                    </ul>
                  </div>
                )}

                <table
                  className="mt-3 w-full min-w-[640px] border-collapse text-left text-[12px]"
                  data-testid="stix-candidate-table"
                >
                  <thead>
                    <tr style={{ color: "var(--text-faint)" }}>
                      <th className="border-b px-2 py-1.5 font-medium" style={{ borderColor: "var(--border)" }}>
                        Kind
                      </th>
                      <th className="border-b px-2 py-1.5 font-medium" style={{ borderColor: "var(--border)" }}>
                        Value
                      </th>
                      <th className="border-b px-2 py-1.5 font-medium" style={{ borderColor: "var(--border)" }}>
                        TLP
                      </th>
                      <th className="border-b px-2 py-1.5 font-medium" style={{ borderColor: "var(--border)" }}>
                        Provenance
                      </th>
                      <th className="border-b px-2 py-1.5 font-medium" style={{ borderColor: "var(--border)" }}>
                        Status
                      </th>
                    </tr>
                  </thead>
                  <tbody>
                    {state.importPreview.candidates.map((item) => (
                      <tr key={`${item.kind}:${item.value}`}>
                        <td className="border-b px-2 py-1.5" style={{ borderColor: "var(--border)" }}>
                          {item.kind}
                        </td>
                        <td className="border-b px-2 py-1.5" style={{ borderColor: "var(--border)" }}>
                          {item.value}
                        </td>
                        <td className="border-b px-2 py-1.5" style={{ borderColor: "var(--border)" }}>
                          <MarkingPill marking={(item.marking as Marking) || "unmarked"} />
                        </td>
                        <td className="border-b px-2 py-1.5" style={{ borderColor: "var(--border)" }}>
                          <ProvenanceBadge provenance={item.provenance} />
                        </td>
                        <td className="border-b px-2 py-1.5" style={{ borderColor: "var(--border)" }}>
                          {item.potential_duplicate ? "potential_duplicate" : item.status}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>

                {state.importPreview.relationships.length > 0 && (
                  <ul
                    className="mt-3 space-y-1 text-[12px]"
                    data-testid="stix-candidate-relationships"
                  >
                    {state.importPreview.relationships.map((item) => (
                      <li key={`${item.from_value}-${item.relation}-${item.to_value}`}>
                        {item.from_kind} {item.from_value} — {item.relation} → {item.to_kind}{" "}
                        {item.to_value}
                        {item.already_present ? " (already present)" : ""}
                      </li>
                    ))}
                  </ul>
                )}

                {state.importPreview.skipped.length > 0 && (
                  <ul
                    className="mt-3 space-y-1 text-[12px]"
                    style={{ color: "var(--text-muted)" }}
                    data-testid="stix-skipped-types"
                  >
                    {state.importPreview.skipped.map((item) => (
                      <li key={`${item.stix_type}:${item.stix_id ?? ""}`}>
                        {item.stix_type}: {item.reason}
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            )}

            {commit && (
              <div
                className="mt-3 rounded-[3px] border px-3 py-2 text-[12px]"
                style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
                data-testid="stix-commit-summary"
              >
                Committed {commit.created_entities} entit
                {commit.created_entities === 1 ? "y" : "ies"} with {commit.provenance}{" "}
                provenance. {commit.skipped_duplicates} duplicate
                {commit.skipped_duplicates === 1 ? "" : "s"} left unmerged. Audit{" "}
                {commit.audit_entry_id} · {commit.audit_hash.slice(0, 12)}
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
