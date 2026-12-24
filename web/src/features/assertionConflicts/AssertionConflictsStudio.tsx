import { useCallback, useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import type {
  AssertionConflictGroup,
  AssertionConflictResolveView,
  AssertionConflictStudioView,
  Marking,
} from "../../api/types";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import {
  CONFLICT_KIND_PILLS,
  PROVENANCE_PILLS,
  SEVERITY_PILLS,
  canApply,
  canPreview,
  clampRationale,
  clampSearch,
  createInitialAssertionConflictsState,
  downloadAssertionConflictsExport,
  previewFingerprint,
  selectedConflictGroup,
  toAssertionConflictStudioQuery,
  toResolveRequest,
  type AssertionConflictsUiState,
} from "./assertionConflictsState";

type Props = {
  client: ApiClient;
  caseId: string;
  caseMarking?: Marking;
  asOf?: string;
  knownAt?: string;
  selectedEntityId: string | null;
  onSelectEntity: (entityId: string) => void;
  onOpenDossier360: (entityId: string) => void;
  onOpenEvidenceVault: () => void;
  onOpenGraph: (entityId: string) => void;
  onRefreshCase?: () => void;
};

const CONTROL = "rounded-[3px] border px-2 py-1 text-[12px]";

export function AssertionConflictsStudio({
  client,
  caseId,
  caseMarking = "tlp:clear",
  asOf = "",
  knownAt = "",
  selectedEntityId,
  onSelectEntity,
  onOpenDossier360,
  onOpenEvidenceVault,
  onOpenGraph,
  onRefreshCase,
}: Props) {
  const [ui, setUi] = useState<AssertionConflictsUiState>(() =>
    createInitialAssertionConflictsState(asOf, knownAt),
  );
  const [view, setView] = useState<AssertionConflictStudioView | null>(null);
  const [preview, setPreview] = useState<AssertionConflictResolveView | null>(null);
  const [result, setResult] = useState<AssertionConflictResolveView | null>(null);
  const [previewKey, setPreviewKey] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const patch = useCallback((partial: Partial<AssertionConflictsUiState>) => {
    setUi((current) => ({ ...current, ...partial }));
  }, []);

  const load = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const next = await client.getAssertionConflictStudio(
        caseId,
        toAssertionConflictStudioQuery(ui, { markingCeiling: caseMarking }),
      );
      setView(next);
    } catch (caught) {
      setView(null);
      setError(caught instanceof Error ? caught.message : "assertion conflict studio failed");
    } finally {
      setBusy(false);
    }
  }, [caseId, caseMarking, client, ui]);

  useEffect(() => {
    void load();
  }, [load]);

  const group = useMemo(
    () => selectedConflictGroup(view, ui.selectedGroupId),
    [ui.selectedGroupId, view],
  );
  const fingerprint = previewFingerprint(ui, group, caseMarking);
  const previewEnabled = canPreview(ui, group) && !busy;
  const applyEnabled = canApply(ui, previewKey, fingerprint, preview !== null) && !busy;

  const runResolve = useCallback(
    async (dryRun: boolean) => {
      if (!group) {
        return;
      }
      setBusy(true);
      setError(null);
      try {
        const next = await client.resolveAssertionConflict(
          caseId,
          toResolveRequest(ui, group, caseMarking, dryRun),
        );
        if (dryRun) {
          setPreview(next);
          setPreviewKey(fingerprint);
          setResult(null);
        } else {
          setResult(next);
          setPreview(null);
          setPreviewKey("");
          onRefreshCase?.();
          await load();
        }
      } catch (caught) {
        setError(caught instanceof Error ? caught.message : "assertion conflict resolve failed");
      } finally {
        setBusy(false);
      }
    },
    [caseId, caseMarking, client, fingerprint, group, load, onRefreshCase, ui],
  );

  return (
    <div className="flex h-full min-h-0 flex-col gap-3 p-3" data-testid="assertion-conflicts-studio">
      <header className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <div className="text-[13px] font-semibold">Property Assertions & Conflict Resolution</div>
          <div className="text-[11px]" style={{ color: "var(--text-faint)" }}>
            Advisory winners only · dry-run then audited apply · AI never relabelled COL
          </div>
        </div>
        <div className="flex flex-wrap gap-1">
          <button
            type="button"
            className={CONTROL}
            onClick={() => view && downloadAssertionConflictsExport(view, caseId, "json")}
            data-testid="assertion-conflicts-export-json"
          >
            JSON
          </button>
          <button
            type="button"
            className={CONTROL}
            onClick={() => view && downloadAssertionConflictsExport(view, caseId, "csv")}
            data-testid="assertion-conflicts-export-csv"
          >
            CSV
          </button>
          <button
            type="button"
            className={CONTROL}
            onClick={() => view && downloadAssertionConflictsExport(view, caseId, "md")}
            data-testid="assertion-conflicts-export-md"
          >
            Markdown
          </button>
        </div>
      </header>

      {view && (
        <div className="grid grid-cols-2 gap-2 md:grid-cols-5" data-testid="assertion-conflicts-kpis">
          <Kpi label="Assertions" value={view.summary.total_assertions} />
          <Kpi label="Active conflicts" value={view.summary.active_conflicts} />
          <Kpi label="High severity" value={view.summary.high_severity_conflicts} />
          <Kpi label="AI vs Collected" value={view.summary.ai_vs_collected_conflicts} />
          <Kpi label="Affected entities" value={view.summary.affected_entities} />
        </div>
      )}

      <div className="flex flex-wrap gap-2">
        <input
          className={CONTROL}
          placeholder="Search visible conflicts"
          value={ui.search}
          onChange={(event) => patch({ search: clampSearch(event.target.value) })}
          data-testid="assertion-conflicts-search"
        />
        <select
          className={CONTROL}
          value={ui.severity}
          onChange={(event) =>
            patch({ severity: event.target.value as AssertionConflictsUiState["severity"] })
          }
          data-testid="assertion-conflicts-severity"
        >
          <option value="">All severities</option>
          {SEVERITY_PILLS.map((pill) => (
            <option key={pill} value={pill}>
              {pill}
            </option>
          ))}
        </select>
        <select
          className={CONTROL}
          value={ui.conflictKind}
          onChange={(event) =>
            patch({ conflictKind: event.target.value as AssertionConflictsUiState["conflictKind"] })
          }
          data-testid="assertion-conflicts-kind"
        >
          <option value="">All kinds</option>
          {CONFLICT_KIND_PILLS.map((pill) => (
            <option key={pill} value={pill}>
              {pill}
            </option>
          ))}
        </select>
        <input
          className={CONTROL}
          placeholder="Entity kind"
          value={ui.entityKind}
          onChange={(event) => patch({ entityKind: event.target.value })}
          data-testid="assertion-conflicts-entity-kind"
        />
        <input
          className={CONTROL}
          placeholder="Attribute key"
          value={ui.key}
          onChange={(event) => patch({ key: event.target.value })}
          data-testid="assertion-conflicts-key"
        />
        <select
          className={CONTROL}
          value={ui.provenance}
          onChange={(event) =>
            patch({ provenance: event.target.value as AssertionConflictsUiState["provenance"] })
          }
          data-testid="assertion-conflicts-provenance"
        >
          <option value="">All provenance</option>
          {PROVENANCE_PILLS.map((pill) => (
            <option key={pill} value={pill}>
              {pill}
            </option>
          ))}
        </select>
        <label className="flex items-center gap-1 text-[12px]">
          <input
            type="checkbox"
            checked={ui.includeResolved}
            onChange={(event) => patch({ includeResolved: event.target.checked })}
            data-testid="assertion-conflicts-include-resolved"
          />
          Include resolved
        </label>
      </div>

      {error && (
        <div className="text-[12px]" style={{ color: "var(--danger)" }} data-testid="assertion-conflicts-error">
          {error}
        </div>
      )}

      {result && (
        <div
          className="rounded-[3px] border px-2 py-1 text-[12px]"
          style={{ borderColor: "var(--border)" }}
          data-testid="assertion-conflicts-result"
        >
          Applied {result.operation}. Audit {result.audit_event_id ?? "pending"}. Original assertions
          preserved. AI never relabelled COL.
        </div>
      )}

      <div className="grid min-h-0 flex-1 gap-3 lg:grid-cols-[minmax(0,1fr)_minmax(0,1.2fr)]">
        <section className="min-h-0 overflow-auto rounded-[3px] border" style={{ borderColor: "var(--border)" }}>
          <div className="border-b px-2 py-1 text-[11px] font-semibold" style={{ borderColor: "var(--border)" }}>
            Conflict queue
          </div>
          {(view?.conflicts ?? []).map((item) => (
            <button
              key={item.group_id}
              type="button"
              className="flex w-full flex-col gap-1 border-b px-2 py-2 text-left text-[12px]"
              style={{
                borderColor: "var(--border)",
                background:
                  group?.group_id === item.group_id || selectedEntityId === item.entity_id
                    ? "var(--bg-elevated)"
                    : undefined,
              }}
              onClick={() => {
                patch({
                  selectedGroupId: item.group_id,
                  selectedAssertionId: item.recommended_winner.assertion_id,
                });
                onSelectEntity(item.entity_id);
              }}
              data-testid={`assertion-conflicts-row-${item.group_id}`}
            >
              <div className="flex items-center justify-between gap-2">
                <span className="font-semibold">{item.entity_label}</span>
                <span>{item.severity}</span>
              </div>
              <div style={{ color: "var(--text-faint)" }}>
                {item.key} · {item.conflict_kind} · {item.distinct_value_count} values
              </div>
            </button>
          ))}
        </section>

        <section className="min-h-0 overflow-auto rounded-[3px] border p-3" style={{ borderColor: "var(--border)" }}>
          {group ? (
            <ConflictDetail
              group={group}
              ui={ui}
              preview={preview}
              previewEnabled={previewEnabled}
              applyEnabled={applyEnabled}
              onPatch={patch}
              onPreview={() => void runResolve(true)}
              onApply={() => void runResolve(false)}
              onOpenDossier360={onOpenDossier360}
              onOpenEvidenceVault={onOpenEvidenceVault}
              onOpenGraph={onOpenGraph}
            />
          ) : (
            <div className="text-[12px]" style={{ color: "var(--text-faint)" }}>
              No visible conflicts for the current filters.
            </div>
          )}
        </section>
      </div>
    </div>
  );
}

function Kpi({ label, value }: { label: string; value: number }) {
  return (
    <div className="rounded-[3px] border px-2 py-1" style={{ borderColor: "var(--border)" }}>
      <div className="text-[10px]" style={{ color: "var(--text-faint)" }}>
        {label}
      </div>
      <div className="text-[16px] font-semibold">{value}</div>
    </div>
  );
}

function ConflictDetail({
  group,
  ui,
  preview,
  previewEnabled,
  applyEnabled,
  onPatch,
  onPreview,
  onApply,
  onOpenDossier360,
  onOpenEvidenceVault,
  onOpenGraph,
}: {
  group: AssertionConflictGroup;
  ui: AssertionConflictsUiState;
  preview: AssertionConflictResolveView | null;
  previewEnabled: boolean;
  applyEnabled: boolean;
  onPatch: (partial: Partial<AssertionConflictsUiState>) => void;
  onPreview: () => void;
  onApply: () => void;
  onOpenDossier360: (entityId: string) => void;
  onOpenEvidenceVault: () => void;
  onOpenGraph: (entityId: string) => void;
}) {
  return (
    <div className="flex flex-col gap-3" data-testid="assertion-conflicts-detail">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <div className="text-[13px] font-semibold">
            {group.entity_label} · {group.key}
          </div>
          <div className="text-[11px]" style={{ color: "var(--text-faint)" }}>
            {group.conflict_kind} · {group.severity}
            {group.resolved ? " · resolved" : ""}
          </div>
        </div>
        <div className="flex flex-wrap gap-1">
          <button type="button" className={CONTROL} onClick={() => onOpenDossier360(group.entity_id)}>
            Dossier 360
          </button>
          <button type="button" className={CONTROL} onClick={onOpenEvidenceVault}>
            Evidence Vault
          </button>
          <button type="button" className={CONTROL} onClick={() => onOpenGraph(group.entity_id)}>
            Graph Canvas
          </button>
        </div>
      </div>

      <div
        className="rounded-[3px] border px-2 py-1 text-[11px]"
        style={{ borderColor: "var(--border)" }}
        data-testid="assertion-conflicts-advisory"
      >
        Advisory winner: {group.recommended_winner.value} ({group.recommended_winner.provenance_badge})
        — never auto-applied. {group.recommended_winner.reason}
      </div>

      <div className="grid gap-2 md:grid-cols-2">
        {group.candidates.map((candidate) => (
          <label
            key={candidate.assertion_id}
            className="rounded-[3px] border p-2 text-[12px]"
            style={{
              borderColor:
                ui.selectedAssertionId === candidate.assertion_id ? "var(--accent)" : "var(--border)",
            }}
            data-testid={`assertion-conflicts-candidate-${candidate.assertion_id}`}
          >
            <div className="mb-1 flex items-center gap-2">
              <input
                type="radio"
                name="assertion-winner"
                checked={ui.selectedAssertionId === candidate.assertion_id}
                onChange={() => onPatch({ selectedAssertionId: candidate.assertion_id })}
              />
              <ProvenanceBadge provenance={candidate.provenance_badge} />
              {candidate.assertion_id === group.recommended_winner.assertion_id && (
                <span className="text-[10px] font-semibold">ADVISORY</span>
              )}
            </div>
            <div className="font-semibold">{candidate.value}</div>
            <div style={{ color: "var(--text-faint)" }}>
              NATO {candidate.nato_grade ?? "ungraded"} · {candidate.confidence} · evidence{" "}
              {candidate.evidence_count}
            </div>
            <div style={{ color: "var(--text-faint)" }}>
              valid {candidate.valid_from ?? "open"} → {candidate.valid_to ?? "open"} · recorded{" "}
              {candidate.recorded_at}
            </div>
          </label>
        ))}
      </div>

      <div className="flex flex-wrap gap-2">
        <select
          className={CONTROL}
          value={ui.operation}
          onChange={(event) =>
            onPatch({ operation: event.target.value as AssertionConflictsUiState["operation"] })
          }
          data-testid="assertion-conflicts-operation"
        >
          <option value="confirm_winner">Confirm winner (insert ANL)</option>
          <option value="retire_assertion">Retire assertion</option>
        </select>
        {ui.operation === "confirm_winner" && (
          <label className="flex items-center gap-1 text-[12px]">
            <input
              type="checkbox"
              checked={ui.supersedeCompeting}
              onChange={(event) => onPatch({ supersedeCompeting: event.target.checked })}
              data-testid="assertion-conflicts-supersede"
            />
            Close competing valid_to
          </label>
        )}
      </div>
      <textarea
        className={`${CONTROL} min-h-[72px] w-full`}
        placeholder="Required analyst rationale"
        value={ui.rationale}
        onChange={(event) => onPatch({ rationale: clampRationale(event.target.value) })}
        data-testid="assertion-conflicts-rationale"
      />
      <div className="flex flex-wrap gap-2">
        <button
          type="button"
          className={CONTROL}
          disabled={!previewEnabled}
          onClick={onPreview}
          data-testid="assertion-conflicts-preview"
        >
          Dry-Run Preview
        </button>
        <button
          type="button"
          className={CONTROL}
          disabled={!applyEnabled}
          onClick={onApply}
          data-testid="assertion-conflicts-apply"
        >
          Audited Apply
        </button>
      </div>
      {preview && (
        <pre
          className="overflow-auto rounded-[3px] border p-2 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          data-testid="assertion-conflicts-preview-panel"
        >
          {JSON.stringify(preview, null, 2)}
        </pre>
      )}
    </div>
  );
}
