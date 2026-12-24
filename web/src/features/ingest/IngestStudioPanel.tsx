import { useRef, useState } from "react";
import type { ApiClient } from "../../api/client";
import type { Marking } from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import {
  INGEST_FORMAT_OPTIONS,
  INGEST_MARKING_OPTIONS,
  acceptLocalFileName,
  buildIngestRequest,
  canCommitPreview,
  createInitialIngestState,
  previewSummary,
  samplePayload,
  type IngestStudioState,
} from "./ingestState";

type Props = {
  client: ApiClient;
  caseId: string;
  caseMarking?: Marking;
  onSelectEntity: (entityId: string) => void;
};

export function IngestStudioPanel({
  client,
  caseId,
  caseMarking = "tlp:clear",
  onSelectEntity,
}: Props) {
  const [state, setState] = useState<IngestStudioState>(() => {
    const initial = createInitialIngestState();
    return {
      ...initial,
      defaultMarking: caseMarking === "unmarked" ? "tlp:clear" : caseMarking,
    };
  });
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  const patch = (partial: Partial<IngestStudioState>) => {
    setState((current) => ({ ...current, ...partial }));
  };

  const onFormatChange = (format: IngestStudioState["format"]) => {
    patch({
      format,
      payload: samplePayload(format),
      preview: null,
      commit: null,
      error: null,
    });
  };

  const onLoadSample = () => {
    patch({
      payload: samplePayload(state.format),
      preview: null,
      commit: null,
      error: null,
    });
  };

  const onPickFile = async (file: File | undefined) => {
    if (!file) {
      return;
    }
    if (!acceptLocalFileName(file.name)) {
      patch({ error: "Choose a local .csv or .json file" });
      return;
    }
    try {
      const text = await file.text();
      const lowered = file.name.toLowerCase();
      const format = lowered.endsWith(".csv") ? "csv" : "json";
      patch({
        format,
        payload: text,
        preview: null,
        commit: null,
        error: null,
        sourceLabel: state.sourceLabel.trim() || file.name,
      });
    } catch (err) {
      patch({
        error: err instanceof Error ? err.message : "could not read file",
      });
    }
  };

  const onPreview = async () => {
    if (!state.sourceLabel.trim()) {
      patch({ error: "Source label is required" });
      return;
    }
    patch({ busy: true, error: null, commit: null });
    try {
      const preview = await client.previewIngest(caseId, buildIngestRequest(state));
      patch({ preview, busy: false });
    } catch (err) {
      patch({
        busy: false,
        error: err instanceof Error ? err.message : "preview failed",
        preview: null,
      });
    }
  };

  const onCommit = async () => {
    if (!canCommitPreview(state.preview)) {
      return;
    }
    patch({ busy: true, error: null });
    try {
      const commit = await client.commitIngest(caseId, buildIngestRequest(state));
      patch({ commit, busy: false, preview: null });
    } catch (err) {
      patch({
        busy: false,
        error: err instanceof Error ? err.message : "commit failed",
      });
    }
  };

  const summary = state.preview ? previewSummary(state.preview) : null;
  const commitEnabled = canCommitPreview(state.preview) && !state.busy;

  return (
    <div className="flex min-h-0 flex-1 flex-col" data-testid="ingest-studio">
      <div
        className="border-b px-4 py-3"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      >
        <div
          className="text-[10px] font-semibold uppercase tracking-[0.16em]"
          style={{ color: "var(--text-faint)" }}
        >
          Structured Evidence
        </div>
        <h3 className="text-[14px] font-semibold tracking-tight">Ingest Studio</h3>
        <p className="mt-0.5 text-[12px]" style={{ color: "var(--text-muted)" }}>
          Dry-run CSV / JSON / STIX 2.1 imports with EXT or ANL provenance — never COL or AI.
        </p>
      </div>

      <div className="min-h-0 flex-1 overflow-auto px-4 py-3">
        <div className="flex flex-wrap items-end gap-3">
          <label className="flex flex-col gap-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
            Format
            <select
              className="rounded-[3px] border px-2 py-1.5 text-[12px]"
              style={{
                borderColor: "var(--border)",
                background: "var(--bg-0)",
                color: "var(--text)",
              }}
              value={state.format}
              onChange={(event) =>
                onFormatChange(event.target.value as IngestStudioState["format"])
              }
              data-testid="ingest-format"
            >
              {INGEST_FORMAT_OPTIONS.map((option) => (
                <option key={option.id} value={option.id}>
                  {option.label}
                </option>
              ))}
            </select>
          </label>
          <button
            type="button"
            className="rounded-[3px] border px-2.5 py-1.5 text-[11px] font-medium"
            style={{ borderColor: "var(--border)", color: "var(--text)" }}
            onClick={onLoadSample}
            data-testid="ingest-load-sample"
          >
            Load Sample
          </button>
          <label className="flex flex-col gap-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
            Source label
            <input
              className="rounded-[3px] border px-2 py-1.5 text-[12px]"
              style={{
                borderColor: "var(--border)",
                background: "var(--bg-0)",
                color: "var(--text)",
                minWidth: "14rem",
              }}
              value={state.sourceLabel}
              onChange={(event) => patch({ sourceLabel: event.target.value })}
              placeholder="vendor-feed-2024-09"
              data-testid="ingest-source-label"
            />
          </label>
          <label className="flex flex-col gap-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
            Provenance
            <select
              className="rounded-[3px] border px-2 py-1.5 text-[12px]"
              style={{
                borderColor: "var(--border)",
                background: "var(--bg-0)",
                color: "var(--text)",
              }}
              value={state.provenance}
              onChange={(event) =>
                patch({
                  provenance: event.target.value as IngestStudioState["provenance"],
                })
              }
              data-testid="ingest-provenance"
            >
              <option value="external">EXT — Extracted / external feed</option>
              <option value="analyst">ANL — Analyst-authored</option>
            </select>
          </label>
          <label className="flex flex-col gap-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
            Default marking
            <select
              className="rounded-[3px] border px-2 py-1.5 text-[12px]"
              style={{
                borderColor: "var(--border)",
                background: "var(--bg-0)",
                color: "var(--text)",
              }}
              value={state.defaultMarking}
              onChange={(event) =>
                patch({ defaultMarking: event.target.value as Marking })
              }
              data-testid="ingest-default-marking"
            >
              {INGEST_MARKING_OPTIONS.map((marking) => (
                <option key={marking} value={marking}>
                  {marking.toUpperCase()}
                </option>
              ))}
            </select>
          </label>
          <button
            type="button"
            className="rounded-[3px] border px-2.5 py-1.5 text-[11px] font-medium"
            style={{ borderColor: "var(--border)", color: "var(--text)" }}
            onClick={() => fileInputRef.current?.click()}
            data-testid="ingest-pick-file"
          >
            Load local file
          </button>
          <input
            ref={fileInputRef}
            type="file"
            accept=".csv,.json,text/csv,application/json"
            className="hidden"
            data-testid="ingest-file-input"
            onChange={(event) => {
              const file = event.target.files?.[0];
              void onPickFile(file);
              event.target.value = "";
            }}
          />
        </div>

        <label
          className="mt-3 flex flex-col gap-1 text-[11px]"
          style={{ color: "var(--text-muted)" }}
        >
          Payload
          <textarea
            className="mono min-h-[220px] w-full rounded-[3px] border px-3 py-2 text-[12px] leading-5"
            style={{
              borderColor: "var(--border)",
              background: "#0b0f14",
              color: "#d7dee8",
            }}
            value={state.payload}
            onChange={(event) =>
              patch({ payload: event.target.value, preview: null, commit: null })
            }
            spellCheck={false}
            data-testid="ingest-payload"
          />
        </label>

        <div className="mt-3 flex flex-wrap gap-2">
          <button
            type="button"
            className="rounded-[3px] px-3 py-1.5 text-[12px] font-semibold"
            style={{
              background: "var(--accent)",
              color: "#0b0f14",
              opacity: state.busy ? 0.6 : 1,
            }}
            disabled={state.busy}
            onClick={() => void onPreview()}
            data-testid="ingest-preview-btn"
          >
            Dry-Run Preview
          </button>
          <button
            type="button"
            className="rounded-[3px] border px-3 py-1.5 text-[12px] font-semibold"
            style={{
              borderColor: commitEnabled ? "var(--accent)" : "var(--border)",
              color: commitEnabled ? "var(--accent)" : "var(--text-faint)",
              opacity: commitEnabled ? 1 : 0.55,
            }}
            disabled={!commitEnabled}
            onClick={() => void onCommit()}
            data-testid="ingest-commit-btn"
          >
            Approve &amp; Commit Import
          </button>
        </div>

        {state.error && (
          <div
            className="mt-3 rounded-[3px] border px-3 py-2 text-[12px]"
            style={{
              borderColor: "rgba(190, 55, 55, 0.45)",
              background: "rgba(190, 55, 55, 0.12)",
              color: "#e05b5b",
            }}
            data-testid="ingest-error"
          >
            {state.error}
          </div>
        )}

        {state.commit && (
          <div
            className="mt-3 rounded-[3px] border px-3 py-3"
            style={{
              borderColor: "rgba(60, 160, 110, 0.4)",
              background: "rgba(60, 160, 110, 0.1)",
            }}
            data-testid="ingest-commit-banner"
          >
            <div className="text-[12px] font-semibold">
              Import committed · {state.commit.created_entities} new entit
              {state.commit.created_entities === 1 ? "y" : "ies"} ·{" "}
              {state.commit.created_relationships} link
              {state.commit.created_relationships === 1 ? "" : "s"} · matched{" "}
              {state.commit.matched_existing_entities}
            </div>
            <div className="mt-2 flex flex-wrap gap-1.5">
              {state.commit.entity_refs.map((ref) => (
                <button
                  key={ref.id}
                  type="button"
                  className="mono rounded-[2px] border px-1.5 py-0.5 text-[11px]"
                  style={{
                    borderColor: "var(--border)",
                    color: "var(--accent)",
                    background: "var(--bg-0)",
                  }}
                  onClick={() => onSelectEntity(ref.id)}
                  data-testid={`ingest-entity-chip-${ref.short_ref}`}
                >
                  {ref.short_ref} · {ref.value}
                </button>
              ))}
            </div>
          </div>
        )}

        {summary && state.preview && (
          <div className="mt-4" data-testid="ingest-preview">
            <div className="grid grid-cols-2 gap-2 sm:grid-cols-5">
              {(
                [
                  ["New Entities", summary.newEntities],
                  ["Matched Existing", summary.matchedExisting],
                  ["New Links", summary.newLinks],
                  ["Row Errors", summary.rowErrors],
                  ["Schema Warnings", summary.schemaWarnings],
                ] as const
              ).map(([label, value]) => (
                <div
                  key={label}
                  className="rounded-[3px] border px-2.5 py-2"
                  style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
                  data-testid={`ingest-kpi-${label.toLowerCase().replace(/\s+/g, "-")}`}
                >
                  <div
                    className="text-[10px] uppercase tracking-[0.12em]"
                    style={{ color: "var(--text-faint)" }}
                  >
                    {label}
                  </div>
                  <div className="mono mt-1 text-[18px] font-semibold">{value}</div>
                </div>
              ))}
            </div>

            {state.preview.row_errors.length > 0 && (
              <ul
                className="mt-3 space-y-1 rounded-[3px] border px-3 py-2 text-[12px]"
                style={{
                  borderColor: "rgba(190, 55, 55, 0.4)",
                  background: "rgba(190, 55, 55, 0.08)",
                  color: "#e05b5b",
                }}
                data-testid="ingest-row-errors"
              >
                {state.preview.row_errors.map((error, index) => (
                  <li key={`${error.line ?? "x"}-${index}`}>
                    {error.line != null ? `Line ${error.line}: ` : ""}
                    {error.message}
                  </li>
                ))}
              </ul>
            )}

            {state.preview.schema_warnings.length > 0 && (
              <ul
                className="mt-3 space-y-1 rounded-[3px] border px-3 py-2 text-[12px]"
                style={{
                  borderColor: "rgba(200, 150, 40, 0.4)",
                  background: "rgba(200, 150, 40, 0.08)",
                  color: "#c9a03a",
                }}
                data-testid="ingest-schema-warnings"
              >
                {state.preview.schema_warnings.map((warning) => (
                  <li key={warning}>{warning}</li>
                ))}
              </ul>
            )}

            {state.preview.skipped_warnings.length > 0 && (
              <ul
                className="mt-3 space-y-1 text-[12px]"
                style={{ color: "var(--text-muted)" }}
                data-testid="ingest-skipped-warnings"
              >
                {state.preview.skipped_warnings.map((warning) => (
                  <li key={warning}>{warning}</li>
                ))}
              </ul>
            )}

            <div className="mt-4 overflow-auto">
              <table className="w-full min-w-[640px] border-collapse text-left text-[12px]">
                <thead>
                  <tr style={{ color: "var(--text-faint)" }}>
                    <th className="border-b px-2 py-1.5 font-medium" style={{ borderColor: "var(--border)" }}>
                      Status
                    </th>
                    <th className="border-b px-2 py-1.5 font-medium" style={{ borderColor: "var(--border)" }}>
                      Kind
                    </th>
                    <th className="border-b px-2 py-1.5 font-medium" style={{ borderColor: "var(--border)" }}>
                      Value
                    </th>
                    <th className="border-b px-2 py-1.5 font-medium" style={{ borderColor: "var(--border)" }}>
                      Marking
                    </th>
                  </tr>
                </thead>
                <tbody>
                  {[...state.preview.new_entities, ...state.preview.existing_entities].map(
                    (entity) => (
                      <tr
                        key={`${entity.status}-${entity.kind}-${entity.value}`}
                        data-testid={`ingest-entity-row-${entity.value}`}
                      >
                        <td className="border-b px-2 py-1.5 mono" style={{ borderColor: "var(--border)" }}>
                          {entity.status}
                        </td>
                        <td className="border-b px-2 py-1.5" style={{ borderColor: "var(--border)" }}>
                          {entity.kind}
                        </td>
                        <td className="border-b px-2 py-1.5 mono" style={{ borderColor: "var(--border)" }}>
                          {entity.value}
                          {entity.existing_ref ? ` · ${entity.existing_ref}` : ""}
                        </td>
                        <td className="border-b px-2 py-1.5" style={{ borderColor: "var(--border)" }}>
                          <MarkingPill marking={entity.marking as Marking} />
                        </td>
                      </tr>
                    ),
                  )}
                  {state.preview.new_relationships.map((relationship) => (
                    <tr
                      key={`${relationship.from_value}-${relationship.relation}-${relationship.to_value}`}
                      data-testid={`ingest-rel-row-${relationship.relation}`}
                    >
                      <td className="border-b px-2 py-1.5 mono" style={{ borderColor: "var(--border)" }}>
                        {relationship.already_present ? "link-exists" : "new-link"}
                      </td>
                      <td className="border-b px-2 py-1.5" style={{ borderColor: "var(--border)" }}>
                        {relationship.relation}
                      </td>
                      <td
                        className="border-b px-2 py-1.5 mono"
                        style={{ borderColor: "var(--border)" }}
                        colSpan={2}
                      >
                        {relationship.from_kind}:{relationship.from_value} →{" "}
                        {relationship.to_kind}:{relationship.to_value}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
