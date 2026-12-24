import { useCallback, useEffect, useState } from "react";
import type { ApiClient } from "../../api/client";
import type {
  AbsorbedEntitySnapshot,
  EntityMergeRecord,
  MatchEvidence,
  ObjectSummary,
  PropertyConflict,
  ResolutionSuggestionView,
} from "../../api/types";
import { deriveEntityMergeStatus } from "../../api/types";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";

type Props = {
  client: ApiClient;
  caseId: string;
  onSelectEntity: (entityId: string) => void;
};

function snapshotKindLabel(snapshot: AbsorbedEntitySnapshot): string {
  return typeof snapshot.kind === "string" ? snapshot.kind : snapshot.kind.other;
}

function formatEntityId(id: string): string {
  return id.length > 8 ? `${id.slice(0, 8)}…` : id;
}

function evidenceLine(evidence: MatchEvidence): string {
  switch (evidence.type) {
    case "canonical_value_match":
      return `${evidence.kind}: ${evidence.left_value} ≈ ${evidence.right_value} (${evidence.canonical})`;
    case "username_profile_url":
      return `username ${evidence.username} ↔ ${evidence.profile_url}`;
    case "normalized_name":
      return `${evidence.entity_kind} name ≈ ${evidence.normalized}`;
    case "shared_identifier":
      return `${evidence.key}=${evidence.canonical}`;
    case "shared_neighbors":
      return `${evidence.shared_count} shared neighbors`;
  }
}

function ConflictPanel({ conflicts }: { conflicts: PropertyConflict[] }) {
  if (conflicts.length === 0) {
    return (
      <div className="text-[11px]" style={{ color: "var(--text-faint)" }}>
        No property conflicts.
      </div>
    );
  }
  return (
    <div className="space-y-2" data-testid="conflict-panel">
      {conflicts.map((conflict) => (
        <div
          key={conflict.key}
          className="rounded-[3px] border px-2 py-1.5"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
        >
          <div className="mono text-[11px] font-semibold">{conflict.key}</div>
          <div className="mt-1 grid gap-1 sm:grid-cols-2">
            {conflict.assertions.map((assertion) => (
              <div
                key={assertion.assertion_id}
                className="rounded-[2px] border px-1.5 py-1 text-[11px]"
                style={{ borderColor: "var(--border)" }}
              >
                <div className="flex items-center gap-1">
                  <ProvenanceBadge provenance={assertion.provenance} />
                  <span className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                    {assertion.entity_id.slice(0, 8)}
                  </span>
                </div>
                <div className="mt-0.5 break-all">{assertion.value}</div>
              </div>
            ))}
          </div>
        </div>
      ))}
    </div>
  );
}

function EntityChip({
  entity,
  selected,
  onSelect,
  onOpen,
}: {
  entity: ObjectSummary;
  selected: boolean;
  onSelect: () => void;
  onOpen: () => void;
}) {
  return (
    <div
      className="flex items-center gap-1 rounded-[3px] border px-2 py-1"
      style={{
        borderColor: selected ? "var(--accent)" : "var(--border)",
        background: selected ? "var(--accent-soft)" : "var(--bg-2)",
      }}
    >
      <button
        type="button"
        className="min-w-0 text-left"
        onClick={onSelect}
        data-testid={`survivor-${entity.id}`}
      >
        <div className="truncate text-[12px] font-medium">
          {entity.label || entity.value}
        </div>
        <div className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
          {entity.reference} · {entity.kind}
        </div>
      </button>
      <button
        type="button"
        className="mono shrink-0 text-[10px]"
        style={{ color: "var(--accent)" }}
        onClick={onOpen}
        data-testid={`open-entity-${entity.id}`}
      >
        inspect
      </button>
    </div>
  );
}

function MergeStatusBadge({ record }: { record: EntityMergeRecord }) {
  const status = deriveEntityMergeStatus(record);
  const label = status === "active" ? "ACTIVE" : "UNMERGED";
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
      {label}
    </span>
  );
}

export function ResolutionTab({ client, caseId, onSelectEntity }: Props) {
  const [suggestions, setSuggestions] = useState<ResolutionSuggestionView[]>([]);
  const [merges, setMerges] = useState<EntityMergeRecord[]>([]);
  const [survivors, setSurvivors] = useState<Record<string, string>>({});
  const [reason, setReason] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [banner, setBanner] = useState<string | null>(null);
  const [unmergeTargetId, setUnmergeTargetId] = useState<string | null>(null);
  const [unmergeReason, setUnmergeReason] = useState("");

  const suggestionKey = (suggestion: ResolutionSuggestionView): string =>
    suggestion.entities
      .map((entity) => entity.id)
      .sort()
      .join(":");

  const reload = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const [page, mergePage] = await Promise.all([
        client.listResolutionSuggestions(caseId),
        client.listEntityMerges(caseId),
      ]);
      setSuggestions(page.suggestions);
      setMerges(mergePage.merges);
      setSurvivors((prev) => {
        const next = { ...prev };
        for (const suggestion of page.suggestions) {
          const key = suggestion.entities
            .map((entity) => entity.id)
            .sort()
            .join(":");
          if (!next[key] && suggestion.entities[0]) {
            next[key] = suggestion.entities[0].id;
          }
        }
        return next;
      });
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to load suggestions");
    } finally {
      setBusy(false);
    }
  }, [caseId, client]);

  useEffect(() => {
    void reload();
  }, [reload]);

  const onConfirmMerge = async (suggestion: ResolutionSuggestionView) => {
    const key = suggestionKey(suggestion);
    const canonicalId = survivors[key] ?? suggestion.entities[0]?.id;
    if (!canonicalId || suggestion.entities.length < 2) {
      setError("pick a survivor entity");
      return;
    }
    const labels = suggestion.entities
      .map((entity) => entity.reference || entity.label || entity.value)
      .join(" + ");
    const confirmed = window.confirm(
      `Confirm merge of ${labels} into survivor ${canonicalId.slice(0, 8)}…?\n\nThis writes a resolution bag and cannot be undone without an explicit unresolve.`,
    );
    if (!confirmed) {
      return;
    }
    setBusy(true);
    setError(null);
    setBanner(null);
    try {
      const result = await client.mergeResolution(caseId, {
        entity_ids: suggestion.entities.map((entity) => entity.id),
        canonical_id: canonicalId,
        reason: reason.trim() || suggestion.reason,
      });
      setBanner(
        `Merged into ${result.resolution.canonical_id.slice(0, 8)}… (${result.conflicts.length} conflict key(s) preserved)`,
      );
      setReason("");
      await reload();
    } catch (err) {
      setError(err instanceof Error ? err.message : "merge failed");
      setBusy(false);
    }
  };

  const onStartUnmerge = (mergeId: string) => {
    setUnmergeTargetId(mergeId);
    setUnmergeReason("");
    setError(null);
  };

  const onCancelUnmerge = () => {
    setUnmergeTargetId(null);
    setUnmergeReason("");
  };

  const onConfirmUnmerge = async (record: EntityMergeRecord) => {
    setBusy(true);
    setError(null);
    setBanner(null);
    try {
      const result = await client.unmergeResolution(caseId, {
        merge_id: record.id,
        reason: unmergeReason.trim() || undefined,
      });
      setBanner(
        `Restored absorbed entity ${formatEntityId(result.restored_entity.id)} (${snapshotKindLabel(result.restored_entity)})`,
      );
      setUnmergeTargetId(null);
      setUnmergeReason("");
      await reload();
    } catch (err) {
      setError(err instanceof Error ? err.message : "unmerge failed");
      setBusy(false);
    }
  };

  const onMarkNotSame = async (suggestion: ResolutionSuggestionView) => {
    if (suggestion.entities.length < 2) {
      setError("suggestion needs two entities");
      return;
    }
    const left = suggestion.entities[0]!;
    const right = suggestion.entities[1]!;
    setBusy(true);
    setError(null);
    setBanner(null);
    try {
      await client.rejectResolution(caseId, {
        entity_a: left.id,
        entity_b: right.id,
        reason: reason.trim() || "not the same identity",
      });
      setBanner(
        `Marked ${left.reference} / ${right.reference} as not-same — pair will not resurface`,
      );
      setReason("");
      await reload();
    } catch (err) {
      setError(err instanceof Error ? err.message : "reject failed");
      setBusy(false);
    }
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col" data-testid="resolution-tab">
      {error && (
        <div
          className="border-b px-4 py-2 text-[12px]"
          style={{ borderColor: "var(--border)", color: "var(--danger)" }}
          data-testid="resolution-error"
        >
          {error}
        </div>
      )}
      {banner && (
        <div
          className="border-b px-4 py-2 text-[12px]"
          style={{
            borderColor: "var(--border)",
            background: "var(--accent-soft)",
          }}
          data-testid="resolution-banner"
        >
          {banner}
        </div>
      )}
      <div
        className="flex flex-wrap items-center justify-between gap-2 border-b px-4 py-2"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      >
        <div>
          <h3 className="text-[12px] font-semibold uppercase tracking-wider">
            Entity Resolution Review
          </h3>
          <p className="text-[11px]" style={{ color: "var(--text-muted)" }}>
            Human-in-the-loop only — nothing auto-merges.
          </p>
        </div>
        <input
          className="min-w-[220px] flex-1 rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px]"
          style={{ borderColor: "var(--border)" }}
          placeholder="Optional analyst reason"
          value={reason}
          onChange={(event) => setReason(event.target.value)}
          data-testid="resolution-reason"
        />
      </div>
      <div className="grid min-h-0 flex-1 gap-0 lg:grid-cols-[1fr_minmax(280px,36%)]">
      <ul className="min-h-0 overflow-auto border-b lg:border-b-0 lg:border-r" style={{ borderColor: "var(--border)" }} data-testid="suggestion-list">
        {suggestions.length === 0 && !busy && (
          <li className="px-4 py-8 text-[12px]" style={{ color: "var(--text-faint)" }}>
            No merge suggestions.
          </li>
        )}
        {suggestions.map((suggestion) => {
          const key = suggestionKey(suggestion);
          const survivor = survivors[key] ?? suggestion.entities[0]?.id ?? "";
          return (
            <li
              key={key}
              className="border-b px-4 py-4"
              style={{ borderColor: "var(--border)" }}
              data-testid={`suggestion-${key}`}
            >
              <div className="flex flex-wrap items-center gap-2">
                <span
                  className="mono rounded-[2px] px-1.5 py-[1px] text-[10px] font-semibold"
                  style={{
                    background: "var(--bg-2)",
                    border: "1px solid var(--border)",
                  }}
                >
                  score {suggestion.score}
                </span>
                <span
                  className="rounded-[2px] px-1.5 py-[1px] text-[10px] uppercase tracking-wide"
                  style={{
                    background: "var(--accent-soft)",
                    color: "var(--accent)",
                  }}
                  data-testid="suggestion-rule"
                >
                  {suggestion.rule}
                </span>
              </div>
              <div className="mt-1 text-[13px]">{suggestion.reason}</div>
              <div className="mt-2 flex flex-wrap gap-2">
                {suggestion.entities.map((entity) => (
                  <EntityChip
                    key={entity.id}
                    entity={entity}
                    selected={survivor === entity.id}
                    onSelect={() =>
                      setSurvivors((prev) => ({ ...prev, [key]: entity.id }))
                    }
                    onOpen={() => onSelectEntity(entity.id)}
                  />
                ))}
              </div>
              <div className="mt-3">
                <div
                  className="mb-1 text-[10px] font-semibold uppercase tracking-wider"
                  style={{ color: "var(--text-faint)" }}
                >
                  Match evidence
                </div>
                <ul className="space-y-1" data-testid="evidence-list">
                  {suggestion.evidence.map((item, index) => (
                    <li
                      key={`${item.type}-${index}`}
                      className="text-[11px]"
                      style={{ color: "var(--text-muted)" }}
                    >
                      {evidenceLine(item)}
                    </li>
                  ))}
                </ul>
              </div>
              <div className="mt-3">
                <div
                  className="mb-1 text-[10px] font-semibold uppercase tracking-wider"
                  style={{ color: "var(--text-faint)" }}
                >
                  Property conflicts
                </div>
                <ConflictPanel conflicts={suggestion.conflicts} />
              </div>
              <div className="mt-3 flex flex-wrap gap-2">
                <button
                  type="button"
                  className="rounded-[3px] px-3 py-1.5 text-[12px] font-medium"
                  style={{ background: "var(--accent)", color: "#f4f8ff" }}
                  onClick={() => void onConfirmMerge(suggestion)}
                  disabled={busy}
                  data-testid={`confirm-merge-${key}`}
                >
                  Confirm Merge
                </button>
                <button
                  type="button"
                  className="rounded-[3px] px-3 py-1.5 text-[12px]"
                  style={{ border: "1px solid var(--border)", color: "var(--danger)" }}
                  onClick={() => void onMarkNotSame(suggestion)}
                  disabled={busy}
                  data-testid={`mark-not-same-${key}`}
                >
                  Mark Not-Same
                </button>
              </div>
            </li>
          );
        })}
      </ul>
      <section
        className="flex min-h-0 flex-col overflow-hidden"
        data-testid="merge-ledger-panel"
      >
        <div
          className="border-b px-4 py-2"
          style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
        >
          <h3 className="text-[12px] font-semibold uppercase tracking-wider">
            Merge Ledger
          </h3>
          <p className="text-[11px]" style={{ color: "var(--text-muted)" }}>
            Immutable pairwise absorbs — safe unmerge restores the absorbed entity.
          </p>
        </div>
        <ul className="min-h-0 flex-1 overflow-auto" data-testid="merge-ledger-list">
          {merges.length === 0 && !busy && (
            <li className="px-4 py-6 text-[12px]" style={{ color: "var(--text-faint)" }}>
              No recorded merges yet.
            </li>
          )}
          {merges.map((record) => {
            const absorbed = record.absorbed_entity;
            const confirming = unmergeTargetId === record.id;
            const isActive = deriveEntityMergeStatus(record) === "active";
            return (
              <li
                key={record.id}
                className="border-b px-4 py-3"
                style={{ borderColor: "var(--border)" }}
                data-testid={`merge-row-${record.id}`}
              >
                <div className="flex flex-wrap items-center gap-2">
                  <MergeStatusBadge record={record} />
                  <span
                    className="mono text-[10px]"
                    style={{ color: "var(--text-faint)" }}
                  >
                    {new Date(record.merged_at).toLocaleString()}
                  </span>
                </div>
                <div className="mt-2 text-[12px]">
                  <span className="mono font-medium" data-testid={`kept-${record.id}`}>
                    {formatEntityId(record.kept_entity_id)}
                  </span>
                  <span className="mx-1.5" style={{ color: "var(--text-faint)" }}>
                    ↔
                  </span>
                  <span className="mono font-medium" data-testid={`absorbed-${record.id}`}>
                    {formatEntityId(record.absorbed_entity_id)}
                  </span>
                </div>
                <div
                  className="mt-1 mono text-[11px]"
                  style={{ color: "var(--text-muted)" }}
                >
                  {snapshotKindLabel(absorbed)} · {absorbed.canonical_value || absorbed.label}
                </div>
                <div className="mt-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
                  {record.reason}
                </div>
                <div
                  className="mt-1 text-[10px]"
                  style={{ color: "var(--text-faint)" }}
                >
                  by {record.merged_by}
                </div>
                {isActive && !confirming && (
                  <button
                    type="button"
                    className="mt-2 rounded-[3px] px-2.5 py-1 text-[11px] font-medium"
                    style={{ border: "1px solid var(--danger)", color: "var(--danger)" }}
                    onClick={() => onStartUnmerge(record.id)}
                    disabled={busy}
                    data-testid={`unmerge-${record.id}`}
                  >
                    Unmerge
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
                      <span className="mono">{formatEntityId(record.absorbed_entity_id)}</span> and
                      reverse repointed assertions for this absorb?
                    </p>
                    <input
                      className="w-full rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
                      style={{ borderColor: "var(--border)" }}
                      placeholder="Optional unmerge reason"
                      value={unmergeReason}
                      onChange={(event) => setUnmergeReason(event.target.value)}
                      data-testid={`unmerge-reason-${record.id}`}
                    />
                    <div className="flex flex-wrap gap-2">
                      <button
                        type="button"
                        className="rounded-[3px] px-2.5 py-1 text-[11px] font-medium"
                        style={{ background: "var(--danger)", color: "#f4f8ff" }}
                        onClick={() => void onConfirmUnmerge(record)}
                        disabled={busy}
                        data-testid={`unmerge-confirm-btn-${record.id}`}
                      >
                        Confirm Unmerge
                      </button>
                      <button
                        type="button"
                        className="rounded-[3px] px-2.5 py-1 text-[11px]"
                        style={{ border: "1px solid var(--border)" }}
                        onClick={onCancelUnmerge}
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
      </section>
      </div>
    </div>
  );
}
