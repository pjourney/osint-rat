import { useCallback, useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import type {
  Entity,
  EntityMergeRecord,
  ObjectSummary,
  ResolutionSuggestionView,
} from "../../api/types";
import { deriveEntityMergeStatus } from "../../api/types";
import {
  absorbedSnapshotSummary,
  buildCompareFields,
  canSubmitMerge,
  canSubmitUnmerge,
  createEmptyCompareDraft,
  entityToCompareCandidate,
  filterMergesByStatus,
  formatEntityId,
  mergeActor,
  mergeCreatedAt,
  objectSummaryToCompareCandidate,
  provenanceGlyph,
  survivorChipLabel,
  type MergeCompareCandidate,
  type MergeCompareDraft,
  type MergeComparePrefill,
  type MergeStatusFilter,
} from "./mergeState";

type Props = {
  client: ApiClient;
  caseId: string;
  entities?: Entity[];
  comparePrefill?: MergeComparePrefill | null;
  onComparePrefillConsumed?: () => void;
  onSelectEntity: (entityId: string) => void;
  /** Compact embedding inside Resolution Review. */
  embedded?: boolean;
};

const EMPTY_ENTITIES: Entity[] = [];

function MergeStatusBadge({ record }: { record: EntityMergeRecord }) {
  const status = deriveEntityMergeStatus(record);
  const isActive = status === "active";
  return (
    <span
      className="mono rounded-[2px] px-1.5 py-[1px] text-[10px] font-semibold uppercase tracking-wide"
      style={{
        background: isActive ? "var(--accent-soft)" : "var(--bg-2)",
        color: isActive ? "var(--accent)" : "var(--text-faint)",
        border: `1px solid ${isActive ? "var(--accent)" : "var(--border)"}`,
      }}
      data-testid={`merge-status-${record.id}`}
    >
      {isActive ? "ACTIVE" : "UNMERGED"}
    </span>
  );
}

function CandidatePicker({
  label,
  value,
  options,
  onChange,
  testId,
}: {
  label: string;
  value: string;
  options: MergeCompareCandidate[];
  onChange: (id: string) => void;
  testId: string;
}) {
  return (
    <label className="flex min-w-0 flex-1 flex-col gap-1 text-[11px]">
      <span style={{ color: "var(--text-faint)" }}>{label}</span>
      <select
        className="rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px]"
        style={{ borderColor: "var(--border)" }}
        value={value}
        onChange={(event) => onChange(event.target.value)}
        data-testid={testId}
      >
        <option value="">Select entity…</option>
        {options.map((option) => (
          <option key={option.id} value={option.id}>
            {option.reference} · {option.label || option.value} ({option.kind})
          </option>
        ))}
      </select>
    </label>
  );
}

export function MergeLedgerPanel({
  client,
  caseId,
  entities = EMPTY_ENTITIES,
  comparePrefill = null,
  onComparePrefillConsumed,
  onSelectEntity,
  embedded = false,
}: Props) {
  const [merges, setMerges] = useState<EntityMergeRecord[]>([]);
  const [statusFilter, setStatusFilter] = useState<MergeStatusFilter>("all");
  const [draft, setDraft] = useState<MergeCompareDraft>(() => createEmptyCompareDraft());
  const [compareOpen, setCompareOpen] = useState(false);
  const [entityCatalog, setEntityCatalog] = useState<Entity[]>(entities);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [banner, setBanner] = useState<string | null>(null);
  const [restoredEntityId, setRestoredEntityId] = useState<string | null>(null);
  const [unmergeTargetId, setUnmergeTargetId] = useState<string | null>(null);
  const [unmergeReason, setUnmergeReason] = useState("");

  const reload = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const [mergePage, entityPage] = await Promise.all([
        client.listMerges(caseId),
        entities.length > 0
          ? Promise.resolve({ entities })
          : client.listEntities(caseId),
      ]);
      setMerges(mergePage.merges);
      setEntityCatalog(entityPage.entities);
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to load merge ledger");
    } finally {
      setBusy(false);
    }
  }, [caseId, client, entities]);

  useEffect(() => {
    void reload();
  }, [reload]);

  useEffect(() => {
    if (!comparePrefill) {
      return;
    }
    setDraft(createEmptyCompareDraft(comparePrefill));
    setCompareOpen(true);
    onComparePrefillConsumed?.();
  }, [comparePrefill, onComparePrefillConsumed]);

  const filteredMerges = useMemo(
    () => filterMergesByStatus(merges, statusFilter),
    [merges, statusFilter],
  );

  const candidates = useMemo(
    () => entityCatalog.map(entityToCompareCandidate),
    [entityCatalog],
  );

  const survivor = useMemo(
    () => candidates.find((item) => item.id === draft.survivorId) ?? null,
    [candidates, draft.survivorId],
  );
  const absorbed = useMemo(
    () => candidates.find((item) => item.id === draft.absorbedId) ?? null,
    [candidates, draft.absorbedId],
  );

  const compareFields = useMemo(() => {
    if (!survivor || !absorbed) {
      return [];
    }
    return buildCompareFields(survivor, absorbed);
  }, [survivor, absorbed]);

  const onConfirmMerge = async () => {
    if (!canSubmitMerge(draft)) {
      setError("Pick distinct survivor/absorbed entities and enter a rationale.");
      return;
    }
    setBusy(true);
    setError(null);
    setBanner(null);
    try {
      const result = await client.mergeEntities(caseId, {
        survivor_id: draft.survivorId,
        absorbed_id: draft.absorbedId,
        reason: draft.reason.trim(),
      });
      setBanner(
        `Reversible merge recorded — survivor ${result.survivor.reference || formatEntityId(result.survivor.id)}. Safe unmerge stays on the ledger.`,
      );
      setCompareOpen(false);
      setDraft(createEmptyCompareDraft());
      setRestoredEntityId(null);
      await reload();
    } catch (err) {
      setError(err instanceof Error ? err.message : "merge failed");
      setBusy(false);
    }
  };

  const onConfirmUnmerge = async (record: EntityMergeRecord) => {
    if (!canSubmitUnmerge(unmergeReason)) {
      setError("Unmerge requires an analyst rationale.");
      return;
    }
    setBusy(true);
    setError(null);
    setBanner(null);
    try {
      const result = await client.unmergeEntities(caseId, record.id, {
        reason: unmergeReason.trim(),
      });
      setRestoredEntityId(result.restored_entity.id);
      setBanner(
        `Restored ${absorbedSnapshotSummary(result.restored_entity)} — jump to Ontology / Entity Inspector.`,
      );
      setUnmergeTargetId(null);
      setUnmergeReason("");
      await reload();
    } catch (err) {
      setError(err instanceof Error ? err.message : "unmerge failed");
      setBusy(false);
    }
  };

  return (
    <div
      className={`flex min-h-0 flex-1 flex-col ${embedded ? "" : "animate-fade-rise"}`}
      data-testid="merge-ledger-studio"
    >
      {error && (
        <div
          className="border-b px-4 py-2 text-[12px]"
          style={{ borderColor: "var(--border)", color: "var(--danger)" }}
          data-testid="merge-studio-error"
        >
          {error}
        </div>
      )}
      {banner && (
        <div
          className="flex flex-wrap items-center gap-2 border-b px-4 py-2 text-[12px]"
          style={{
            borderColor: "var(--border)",
            background: "var(--accent-soft)",
          }}
          data-testid="merge-studio-banner"
        >
          <span>{banner}</span>
          {restoredEntityId && (
            <button
              type="button"
              className="mono rounded-[3px] px-2 py-0.5 text-[11px] font-medium"
              style={{ background: "var(--accent)", color: "#f4f8ff" }}
              onClick={() => onSelectEntity(restoredEntityId)}
              data-testid="jump-restored-entity"
            >
              Open restored {formatEntityId(restoredEntityId)}
            </button>
          )}
        </div>
      )}

      {!embedded && (
        <div
          className="flex flex-wrap items-end justify-between gap-3 border-b px-4 py-3"
          style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
        >
          <div>
            <div
              className="text-[10px] font-semibold uppercase tracking-[0.16em]"
              style={{ color: "var(--text-faint)" }}
            >
              Identity Resolution
            </div>
            <h2 className="text-[15px] font-semibold tracking-tight">
              Merge Ledger &amp; Safe Unmerge Studio
            </h2>
            <p className="mt-0.5 text-[12px]" style={{ color: "var(--text-muted)" }}>
              Human-in-the-loop only — every merge and unmerge needs an explicit rationale.
            </p>
          </div>
          <button
            type="button"
            className="rounded-[3px] px-3 py-1.5 text-[12px] font-medium"
            style={{ background: "var(--accent)", color: "#f4f8ff" }}
            onClick={() => {
              setCompareOpen(true);
              setError(null);
            }}
            data-testid="open-compare-merge"
          >
            Compare &amp; Merge…
          </button>
        </div>
      )}

      {compareOpen && (
        <section
          className="border-b px-4 py-3"
          style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
          data-testid="merge-compare-drawer"
        >
          <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
            <h3 className="text-[12px] font-semibold uppercase tracking-wider">
              Side-by-Side Merge Compare
            </h3>
            <button
              type="button"
              className="text-[11px]"
              style={{ color: "var(--text-muted)" }}
              onClick={() => setCompareOpen(false)}
              data-testid="close-compare-merge"
            >
              Close
            </button>
          </div>
          <div className="flex flex-wrap gap-3">
            <CandidatePicker
              label="Survivor (kept)"
              value={draft.survivorId}
              options={candidates}
              onChange={(survivorId) => setDraft((prev) => ({ ...prev, survivorId }))}
              testId="compare-survivor"
            />
            <CandidatePicker
              label="Absorbed"
              value={draft.absorbedId}
              options={candidates}
              onChange={(absorbedId) => setDraft((prev) => ({ ...prev, absorbedId }))}
              testId="compare-absorbed"
            />
          </div>
          {survivor && absorbed && (
            <div
              className="mt-3 overflow-hidden rounded-[3px] border"
              style={{ borderColor: "var(--border)" }}
              data-testid="compare-diff-table"
            >
              <div
                className="grid grid-cols-[140px_1fr_1fr] gap-0 border-b text-[10px] font-semibold uppercase tracking-wider"
                style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
              >
                <div className="px-2 py-1.5">Field</div>
                <div className="px-2 py-1.5">
                  Survivor {survivor.reference}
                  <span className="ml-1 mono normal-case tracking-normal">
                    ({provenanceGlyph(survivor.provenance)})
                  </span>
                </div>
                <div className="px-2 py-1.5">
                  Absorbed {absorbed.reference}
                  <span className="ml-1 mono normal-case tracking-normal">
                    ({provenanceGlyph(absorbed.provenance)})
                  </span>
                </div>
              </div>
              {compareFields.map((field) => (
                <div
                  key={field.key}
                  className="grid grid-cols-[140px_1fr_1fr] gap-0 border-b text-[12px]"
                  style={{
                    borderColor: "var(--border)",
                    background: field.differs ? "var(--accent-soft)" : "transparent",
                  }}
                  data-testid={`compare-row-${field.key}`}
                >
                  <div className="px-2 py-1.5 text-[11px]" style={{ color: "var(--text-faint)" }}>
                    {field.label}
                  </div>
                  <div className="break-all px-2 py-1.5">{field.survivor}</div>
                  <div className="break-all px-2 py-1.5">{field.absorbed}</div>
                </div>
              ))}
            </div>
          )}
          <div className="mt-3 flex flex-wrap items-end gap-2">
            <label className="min-w-[240px] flex-1 text-[11px]">
              <span style={{ color: "var(--text-faint)" }}>Analyst rationale (required)</span>
              <input
                className="mt-1 w-full rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px]"
                style={{ borderColor: "var(--border)" }}
                placeholder="Why are these the same identity?"
                value={draft.reason}
                onChange={(event) =>
                  setDraft((prev) => ({ ...prev, reason: event.target.value }))
                }
                data-testid="compare-reason"
              />
            </label>
            <button
              type="button"
              className="rounded-[3px] px-3 py-1.5 text-[12px] font-medium"
              style={{
                background: canSubmitMerge(draft) ? "var(--accent)" : "var(--bg-2)",
                color: canSubmitMerge(draft) ? "#f4f8ff" : "var(--text-faint)",
              }}
              disabled={busy || !canSubmitMerge(draft)}
              onClick={() => void onConfirmMerge()}
              data-testid="confirm-reversible-merge"
            >
              Confirm Reversible Merge
            </button>
          </div>
          <p className="mt-2 text-[11px]" style={{ color: "var(--text-muted)" }}>
            This writes an immutable V17 ledger row and can be safely unmerged later from this
            studio. Nothing auto-merges.
          </p>
        </section>
      )}

      <div
        className="flex flex-wrap items-center justify-between gap-2 border-b px-4 py-2"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      >
        <div>
          <h3 className="text-[12px] font-semibold uppercase tracking-wider">
            Immutable Merge Ledger
          </h3>
          <p className="text-[11px]" style={{ color: "var(--text-muted)" }}>
            Pairwise absorbs — Safe Unmerge restores the absorbed entity with provenance intact.
          </p>
        </div>
        <div className="flex gap-1" data-testid="merge-status-filter">
          {(
            [
              ["all", "All"],
              ["active", "Active"],
              ["unmerged", "Unmerged"],
            ] as const
          ).map(([id, label]) => (
            <button
              key={id}
              type="button"
              className="rounded-[3px] px-2 py-1 text-[11px]"
              style={{
                background: statusFilter === id ? "var(--accent-soft)" : "transparent",
                color: statusFilter === id ? "var(--accent)" : "var(--text-muted)",
                border: `1px solid ${statusFilter === id ? "var(--accent)" : "var(--border)"}`,
              }}
              onClick={() => setStatusFilter(id)}
              data-testid={`merge-filter-${id}`}
            >
              {label}
            </button>
          ))}
        </div>
        {embedded && (
          <button
            type="button"
            className="rounded-[3px] px-2.5 py-1 text-[11px] font-medium"
            style={{ border: "1px solid var(--accent)", color: "var(--accent)" }}
            onClick={() => setCompareOpen(true)}
            data-testid="open-compare-merge-embedded"
          >
            Compare &amp; Merge…
          </button>
        )}
      </div>

      <ul className="min-h-0 flex-1 overflow-auto" data-testid="merge-ledger-list">
        {filteredMerges.length === 0 && !busy && (
          <li className="px-4 py-6 text-[12px]" style={{ color: "var(--text-faint)" }}>
            No recorded merges{statusFilter === "all" ? " yet" : ` with status ${statusFilter}`}.
          </li>
        )}
        {filteredMerges.map((record) => {
          const isActive = deriveEntityMergeStatus(record) === "active";
          const confirming = unmergeTargetId === record.id;
          const survivorSummary: ObjectSummary | undefined = record.survivor;
          return (
            <li
              key={record.id}
              className="border-b px-4 py-3"
              style={{ borderColor: "var(--border)" }}
              data-testid={`merge-row-${record.id}`}
            >
              <div className="flex flex-wrap items-center gap-2">
                <MergeStatusBadge record={record} />
                <span className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                  {new Date(mergeCreatedAt(record)).toLocaleString()}
                </span>
              </div>
              <div className="mt-2 flex flex-wrap items-center gap-2 text-[12px]">
                <button
                  type="button"
                  className="mono rounded-[3px] border px-2 py-0.5 font-medium"
                  style={{ borderColor: "var(--accent)", color: "var(--accent)" }}
                  onClick={() => onSelectEntity(record.kept_entity_id)}
                  data-testid={`survivor-chip-${record.id}`}
                >
                  {survivorChipLabel(record)}
                  {survivorSummary ? ` · ${survivorSummary.kind}` : ""}
                </button>
                <span style={{ color: "var(--text-faint)" }}>← absorbed</span>
                <span className="mono" data-testid={`absorbed-summary-${record.id}`}>
                  {absorbedSnapshotSummary(record.absorbed_entity)}
                </span>
              </div>
              <div className="mt-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
                {record.reason}
              </div>
              <div className="mt-1 text-[10px]" style={{ color: "var(--text-faint)" }}>
                by {mergeActor(record)}
              </div>
              {isActive && !confirming && (
                <button
                  type="button"
                  className="mt-2 rounded-[3px] px-2.5 py-1 text-[11px] font-medium"
                  style={{ border: "1px solid var(--danger)", color: "var(--danger)" }}
                  onClick={() => {
                    setUnmergeTargetId(record.id);
                    setUnmergeReason("");
                    setError(null);
                  }}
                  disabled={busy}
                  data-testid={`unmerge-${record.id}`}
                >
                  Safe Unmerge…
                </button>
              )}
              {confirming && (
                <div
                  className="mt-2 space-y-2 rounded-[3px] border px-2 py-2"
                  style={{ borderColor: "var(--danger)", background: "var(--bg-2)" }}
                  data-testid={`unmerge-confirm-${record.id}`}
                >
                  <p className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                    Restore{" "}
                    <span className="mono">
                      {absorbedSnapshotSummary(record.absorbed_entity)}
                    </span>{" "}
                    and reverse repointed assertions for this absorb?
                  </p>
                  <input
                    className="w-full rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
                    style={{ borderColor: "var(--border)" }}
                    placeholder="Required unmerge rationale"
                    value={unmergeReason}
                    onChange={(event) => setUnmergeReason(event.target.value)}
                    data-testid={`unmerge-reason-${record.id}`}
                  />
                  <div className="flex flex-wrap gap-2">
                    <button
                      type="button"
                      className="rounded-[3px] px-2.5 py-1 text-[11px] font-medium"
                      style={{
                        background: canSubmitUnmerge(unmergeReason)
                          ? "var(--danger)"
                          : "var(--bg-1)",
                        color: canSubmitUnmerge(unmergeReason)
                          ? "#f4f8ff"
                          : "var(--text-faint)",
                      }}
                      onClick={() => void onConfirmUnmerge(record)}
                      disabled={busy || !canSubmitUnmerge(unmergeReason)}
                      data-testid={`unmerge-confirm-btn-${record.id}`}
                    >
                      Confirm Safe Unmerge
                    </button>
                    <button
                      type="button"
                      className="rounded-[3px] px-2.5 py-1 text-[11px]"
                      style={{ border: "1px solid var(--border)" }}
                      onClick={() => {
                        setUnmergeTargetId(null);
                        setUnmergeReason("");
                      }}
                      disabled={busy}
                      data-testid={`unmerge-cancel-${record.id}`}
                    >
                      Cancel
                    </button>
                  </div>
                </div>
              )}
              {!isActive && record.unmerge_reason && (
                <div
                  className="mt-2 text-[10px] italic"
                  style={{ color: "var(--text-faint)" }}
                >
                  Unmerged: {record.unmerge_reason}
                </div>
              )}
            </li>
          );
        })}
      </ul>
    </div>
  );
}

/** Prefill helper for Resolution Suggestion cards. */
export function prefillFromSuggestion(
  suggestion: ResolutionSuggestionView,
  survivorId: string,
): MergeComparePrefill | null {
  const absorbed = suggestion.entities.find((entity) => entity.id !== survivorId);
  if (!absorbed) {
    return null;
  }
  return {
    survivorId,
    absorbedId: absorbed.id,
    reason: suggestion.reason,
  };
}

export function suggestionEntityCandidate(
  summary: ObjectSummary,
): MergeCompareCandidate {
  return objectSummaryToCompareCandidate(summary);
}
