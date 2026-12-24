import { useCallback, useEffect, useState } from "react";
import type { ApiClient } from "../../api/client";
import type {
  MatchEvidence,
  ObjectSummary,
  PropertyConflict,
  ResolutionSuggestionView,
} from "../../api/types";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import {
  MergeLedgerPanel,
  prefillFromSuggestion,
  type MergeComparePrefill,
} from "../merges";

type Props = {
  client: ApiClient;
  caseId: string;
  onSelectEntity: (entityId: string) => void;
};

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

export function ResolutionTab({ client, caseId, onSelectEntity }: Props) {
  const [suggestions, setSuggestions] = useState<ResolutionSuggestionView[]>([]);
  const [survivors, setSurvivors] = useState<Record<string, string>>({});
  const [reason, setReason] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [banner, setBanner] = useState<string | null>(null);
  const [comparePrefill, setComparePrefill] = useState<MergeComparePrefill | null>(null);

  const suggestionKey = (suggestion: ResolutionSuggestionView): string =>
    suggestion.entities
      .map((entity) => entity.id)
      .sort()
      .join(":");

  const reload = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const page = await client.listResolutionSuggestions(caseId);
      setSuggestions(page.suggestions);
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

  const onCompareAndMerge = (suggestion: ResolutionSuggestionView) => {
    const key = suggestionKey(suggestion);
    const survivorId = survivors[key] ?? suggestion.entities[0]?.id;
    if (!survivorId) {
      setError("pick a survivor entity");
      return;
    }
    const prefill = prefillFromSuggestion(suggestion, survivorId);
    if (!prefill) {
      setError("suggestion needs two entities");
      return;
    }
    if (reason.trim()) {
      prefill.reason = reason.trim();
    }
    setComparePrefill(prefill);
    setError(null);
    setBanner(null);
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
                  onClick={() => onCompareAndMerge(suggestion)}
                  disabled={busy}
                  data-testid={`compare-merge-${key}`}
                >
                  Compare &amp; Merge…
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
      <section className="flex min-h-0 flex-col overflow-hidden" data-testid="merge-ledger-panel">
        <MergeLedgerPanel
          client={client}
          caseId={caseId}
          comparePrefill={comparePrefill}
          onComparePrefillConsumed={() => setComparePrefill(null)}
          onSelectEntity={onSelectEntity}
          embedded
        />
      </section>
      </div>
    </div>
  );
}
