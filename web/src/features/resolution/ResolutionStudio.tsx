import { useCallback, useEffect, useState } from "react";
import type { ApiClient } from "../../api/client";
import type {
  Marking,
  ResolutionStudioCandidate,
  ResolutionStudioEntitySnapshot,
  ResolutionStudioPropertyConflict,
  ResolutionStudioView,
} from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import { formatTimestamp } from "../../lib/format";
import {
  RESOLUTION_CEILING_OPTIONS,
  RESOLUTION_KIND_OPTIONS,
  RESOLUTION_SCORE_STEPS,
  absorbedIdForSurvivor,
  canConfirmMerge,
  canMarkNotSame,
  createInitialResolutionState,
  defaultSurvivorId,
  downloadResolutionExport,
  filterResolutionCandidates,
  filterResolutionConflicts,
  filterResolutionRejections,
  findResolutionCandidate,
  formatResolutionQueueCsv,
  formatResolutionQueueJson,
  patchResolutionState,
  resolutionExportFilename,
  scoreBarWidth,
  syncResolutionMarkingCeiling,
  type ResolutionStudioState,
  type ResolutionStudioTab,
} from "./resolutionState";

type Props = {
  client: ApiClient;
  caseId: string;
  caseMarking?: Marking;
  onSelectEntity: (entityId: string) => void;
  onOpenInGraph: (entityId: string) => void;
  onOpenMergeLedger: () => void;
};

const TABS: Array<{ id: ResolutionStudioTab; label: string }> = [
  { id: "candidates", label: "Duplicate Candidates" },
  { id: "conflicts", label: "Property Conflicts" },
  { id: "registry", label: "Not-Same Registry" },
];

export function ResolutionStudio({
  client,
  caseId,
  caseMarking = "unmarked",
  onSelectEntity,
  onOpenInGraph,
  onOpenMergeLedger,
}: Props) {
  const [ui, setUi] = useState<ResolutionStudioState>(() =>
    createInitialResolutionState(caseMarking),
  );
  const [view, setView] = useState<ResolutionStudioView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [banner, setBanner] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const patch = useCallback((partial: Partial<ResolutionStudioState>) => {
    setUi((current) => patchResolutionState(current, partial));
  }, []);

  useEffect(() => {
    setUi((current) => syncResolutionMarkingCeiling(current, caseMarking));
  }, [caseMarking]);

  const reload = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const studio = await client.getResolutionStudio(caseId, {
        maxMarking: ui.maxMarking || undefined,
        minScore: ui.minScore,
        entityKind: ui.entityKind === "all" ? undefined : ui.entityKind,
      });
      setView(studio);
      setUi((current) => {
        const visible = filterResolutionCandidates(studio.candidates, current.searchQuery);
        const selected =
          findResolutionCandidate(visible, current.selectedPairId) ?? visible[0] ?? null;
        return patchResolutionState(current, {
          selectedPairId: selected?.pair_id ?? null,
          survivorId: selected ? defaultSurvivorId(selected) : null,
          confirmMerge: false,
        });
      });
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to load resolution studio");
    } finally {
      setBusy(false);
    }
  }, [caseId, client, ui.entityKind, ui.maxMarking, ui.minScore]);

  useEffect(() => {
    void reload();
  }, [reload]);

  const candidates = filterResolutionCandidates(view?.candidates ?? [], ui.searchQuery);
  const selected = findResolutionCandidate(candidates, ui.selectedPairId);
  const conflicts = filterResolutionConflicts(view?.property_conflicts ?? [], ui.searchQuery);
  const rejections = filterResolutionRejections(view?.rejections ?? [], ui.searchQuery);

  const onConfirmMerge = async () => {
    if (!selected || !ui.survivorId) {
      setError("pick a survivor entity");
      return;
    }
    if (!canConfirmMerge(ui.survivorId, ui.rationale, ui.confirmMerge)) {
      setError("merge requires a survivor, rationale, and explicit confirmation");
      return;
    }
    const absorbedId = absorbedIdForSurvivor(selected, ui.survivorId);
    if (!absorbedId) {
      setError("survivor must be one of the candidate entities");
      return;
    }
    setBusy(true);
    setError(null);
    setBanner(null);
    try {
      await client.mergeEntities(caseId, {
        survivor_id: ui.survivorId,
        absorbed_id: absorbedId,
        reason: ui.rationale.trim(),
      });
      setBanner("Reversible V17 merge recorded. Nothing auto-merged.");
      patch({ rationale: "", confirmMerge: false });
      await reload();
    } catch (err) {
      setError(err instanceof Error ? err.message : "merge failed");
      setBusy(false);
    }
  };

  const onMarkNotSame = async () => {
    if (!selected) {
      setError("select a candidate pair");
      return;
    }
    if (!canMarkNotSame(ui.rationale)) {
      setError("not-same requires an analyst rationale");
      return;
    }
    setBusy(true);
    setError(null);
    setBanner(null);
    try {
      await client.rejectResolution(caseId, {
        entity_a: selected.left.id,
        entity_b: selected.right.id,
        reason: ui.rationale.trim(),
      });
      setBanner("Recorded not-same. Pair will not resurface.");
      patch({ rationale: "", confirmMerge: false });
      await reload();
    } catch (err) {
      setError(err instanceof Error ? err.message : "not-same failed");
      setBusy(false);
    }
  };

  const exportQueue = (format: "csv" | "json") => {
    if (!view) {
      return;
    }
    const content =
      format === "csv" ? formatResolutionQueueCsv(view) : formatResolutionQueueJson(view);
    downloadResolutionExport(
      content,
      resolutionExportFilename(caseId, format),
      format === "csv" ? "text/csv; charset=utf-8" : "application/json",
    );
  };

  return (
    <div className="flex h-full min-h-0 flex-col animate-fade-rise" data-testid="resolution-studio">
      <header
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
            Entity Resolution &amp; Conflict Triage Studio
          </h2>
          <p className="mt-0.5 text-[12px]" style={{ color: "var(--text-muted)" }}>
            Candidate pairs never auto-merge. Every merge writes the reversible V17 ledger after
            explicit analyst confirmation.
          </p>
        </div>
        {view && (
          <div className="flex flex-wrap gap-1 text-[10px]" data-testid="resolution-kpis">
            <Kpi label="candidates" value={view.kpis.candidate_pair_count} />
            <Kpi label="high ≥0.8" value={view.kpis.high_confidence_pair_count} />
            <Kpi label="not-same" value={view.kpis.not_same_rejection_count} />
            <Kpi label="ledger" value={view.kpis.active_merge_ledger_count} />
            <Kpi label="conflicts" value={view.kpis.property_conflict_count} />
            <span
              className="rounded-[2px] border px-1.5 py-0.5"
              style={{ borderColor: "var(--border)", color: "var(--ok)" }}
            >
              never auto-merge
            </span>
            <span
              className="rounded-[2px] border px-1.5 py-0.5"
              style={{ borderColor: "var(--border)", color: "var(--ok)" }}
            >
              reversible V17 ledger
            </span>
          </div>
        )}
      </header>

      <div
        className="flex flex-wrap items-center gap-2 border-b px-4 py-2"
        style={{ borderColor: "var(--border)" }}
      >
        {TABS.map((tab) => (
          <button
            key={tab.id}
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[11px]"
            style={{
              borderColor: ui.tab === tab.id ? "var(--accent)" : "var(--border)",
              color: ui.tab === tab.id ? "var(--text)" : "var(--text-muted)",
            }}
            onClick={() => patch({ tab: tab.id })}
            data-testid={`resolution-tab-${tab.id}`}
          >
            {tab.label}
          </button>
        ))}
        <label className="ml-auto flex items-center gap-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
          TLP ceiling
          <select
            className="rounded-[3px] border bg-transparent px-1 py-0.5"
            style={{ borderColor: "var(--border)" }}
            value={ui.maxMarking}
            onChange={(event) =>
              patch({ maxMarking: event.target.value as Marking | "" })
            }
            data-testid="resolution-max-marking"
          >
            <option value="">Case default</option>
            {RESOLUTION_CEILING_OPTIONS.map((marking) => (
              <option key={marking} value={marking}>
                {marking}
              </option>
            ))}
          </select>
        </label>
      </div>

      {error && (
        <div className="px-4 py-2 text-[12px]" style={{ color: "var(--danger)" }} data-testid="resolution-error">
          {error}
        </div>
      )}
      {banner && (
        <div
          className="px-4 py-2 text-[12px]"
          style={{ background: "var(--accent-soft)" }}
          data-testid="resolution-banner"
        >
          {banner}
        </div>
      )}

      {ui.tab === "candidates" && (
        <CandidatesPane
          ui={ui}
          candidates={candidates}
          selected={selected}
          busy={busy}
          onPatch={patch}
          onConfirmMerge={() => void onConfirmMerge()}
          onMarkNotSame={() => void onMarkNotSame()}
          onSelectEntity={onSelectEntity}
          onOpenInGraph={onOpenInGraph}
          onOpenMergeLedger={onOpenMergeLedger}
        />
      )}
      {ui.tab === "conflicts" && (
        <ConflictsPane
          rows={conflicts}
          query={ui.searchQuery}
          onQuery={(searchQuery) => patch({ searchQuery })}
          onSelectEntity={onSelectEntity}
          onOpenInGraph={onOpenInGraph}
        />
      )}
      {ui.tab === "registry" && (
        <RegistryPane
          rows={rejections}
          query={ui.searchQuery}
          onQuery={(searchQuery) => patch({ searchQuery })}
          onExport={exportQueue}
        />
      )}
    </div>
  );
}

function Kpi({ label, value }: { label: string; value: string | number }) {
  return (
    <span
      className="rounded-[2px] border px-1.5 py-0.5"
      style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
    >
      {label} {value}
    </span>
  );
}

function CandidatesPane({
  ui,
  candidates,
  selected,
  busy,
  onPatch,
  onConfirmMerge,
  onMarkNotSame,
  onSelectEntity,
  onOpenInGraph,
  onOpenMergeLedger,
}: {
  ui: ResolutionStudioState;
  candidates: ResolutionStudioCandidate[];
  selected: ResolutionStudioCandidate | null;
  busy: boolean;
  onPatch: (partial: Partial<ResolutionStudioState>) => void;
  onConfirmMerge: () => void;
  onMarkNotSame: () => void;
  onSelectEntity: (entityId: string) => void;
  onOpenInGraph: (entityId: string) => void;
  onOpenMergeLedger: () => void;
}) {
  return (
    <div className="grid min-h-0 flex-1 grid-cols-1 gap-0 lg:grid-cols-[minmax(280px,36%)_1fr]">
      <section className="scroll-thin overflow-auto border-r p-3" style={{ borderColor: "var(--border)" }}>
        <div className="mb-2 flex flex-wrap gap-2">
          <input
            className="min-w-[140px] flex-1 rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
            style={{ borderColor: "var(--border)" }}
            placeholder="Search candidates"
            value={ui.searchQuery}
            onChange={(event) => onPatch({ searchQuery: event.target.value })}
            data-testid="resolution-search"
          />
          <select
            className="rounded-[3px] border bg-transparent px-1 py-1 text-[11px]"
            style={{ borderColor: "var(--border)" }}
            value={String(ui.minScore)}
            onChange={(event) => onPatch({ minScore: Number(event.target.value) })}
            data-testid="resolution-min-score"
          >
            {RESOLUTION_SCORE_STEPS.map((score) => (
              <option key={score} value={score}>
                min {score}
              </option>
            ))}
          </select>
          <select
            className="rounded-[3px] border bg-transparent px-1 py-1 text-[11px]"
            style={{ borderColor: "var(--border)" }}
            value={ui.entityKind}
            onChange={(event) => onPatch({ entityKind: event.target.value })}
            data-testid="resolution-kind"
          >
            {RESOLUTION_KIND_OPTIONS.map((kind) => (
              <option key={kind} value={kind}>
                {kind}
              </option>
            ))}
          </select>
        </div>
        {candidates.length === 0 && (
          <div className="px-1 py-6 text-[12px]" style={{ color: "var(--text-faint)" }}>
            No candidate pairs under the current filters. Raise the TLP ceiling if a pair is
            withheld.
          </div>
        )}
        <ul className="space-y-1" data-testid="resolution-candidate-list">
          {candidates.map((candidate) => (
            <li key={candidate.pair_id}>
              <button
                type="button"
                className="w-full rounded-[3px] border px-2 py-2 text-left"
                style={{
                  borderColor:
                    ui.selectedPairId === candidate.pair_id ? "var(--accent)" : "var(--border)",
                  background:
                    ui.selectedPairId === candidate.pair_id ? "var(--accent-soft)" : "var(--bg-2)",
                }}
                onClick={() =>
                  onPatch({
                    selectedPairId: candidate.pair_id,
                    survivorId: defaultSurvivorId(candidate),
                    confirmMerge: false,
                  })
                }
                data-testid={`resolution-candidate-${candidate.pair_id}`}
              >
                <div className="flex items-center justify-between gap-2">
                  <span className="truncate text-[12px] font-medium">
                    {candidate.left.label} ↔ {candidate.right.label}
                  </span>
                  <span className="mono text-[10px]">{candidate.score.toFixed(2)}</span>
                </div>
                <div className="mt-1 h-1.5 overflow-hidden rounded-[2px]" style={{ background: "var(--bg-1)" }}>
                  <div
                    className="h-full"
                    style={{
                      width: scoreBarWidth(candidate.score),
                      background: candidate.high_confidence ? "var(--accent)" : "var(--text-faint)",
                    }}
                  />
                </div>
              </button>
            </li>
          ))}
        </ul>
      </section>
      <section className="scroll-thin overflow-auto p-3" data-testid="resolution-compare">
        {!selected && (
          <div className="text-[12px]" style={{ color: "var(--text-faint)" }}>
            Select a candidate pair to compare.
          </div>
        )}
        {selected && (
          <ComparePane
            candidate={selected}
            ui={ui}
            busy={busy}
            onPatch={onPatch}
            onConfirmMerge={onConfirmMerge}
            onMarkNotSame={onMarkNotSame}
            onSelectEntity={onSelectEntity}
            onOpenInGraph={onOpenInGraph}
            onOpenMergeLedger={onOpenMergeLedger}
          />
        )}
      </section>
    </div>
  );
}

function ComparePane({
  candidate,
  ui,
  busy,
  onPatch,
  onConfirmMerge,
  onMarkNotSame,
  onSelectEntity,
  onOpenInGraph,
  onOpenMergeLedger,
}: {
  candidate: ResolutionStudioCandidate;
  ui: ResolutionStudioState;
  busy: boolean;
  onPatch: (partial: Partial<ResolutionStudioState>) => void;
  onConfirmMerge: () => void;
  onMarkNotSame: () => void;
  onSelectEntity: (entityId: string) => void;
  onOpenInGraph: (entityId: string) => void;
  onOpenMergeLedger: () => void;
}) {
  return (
    <div className="space-y-3">
      <div className="text-[12px]" style={{ color: "var(--text-muted)" }}>
        {candidate.reason}
      </div>
      <div className="grid gap-2 md:grid-cols-2">
        <EntityCard
          title="Left"
          entity={candidate.left}
          selected={ui.survivorId === candidate.left.id}
          onSelect={() => onPatch({ survivorId: candidate.left.id, confirmMerge: false })}
          onInspect={() => onSelectEntity(candidate.left.id)}
          onGraph={() => onOpenInGraph(candidate.left.id)}
        />
        <EntityCard
          title="Right"
          entity={candidate.right}
          selected={ui.survivorId === candidate.right.id}
          onSelect={() => onPatch({ survivorId: candidate.right.id, confirmMerge: false })}
          onInspect={() => onSelectEntity(candidate.right.id)}
          onGraph={() => onOpenInGraph(candidate.right.id)}
        />
      </div>
      <div data-testid="resolution-breakdown">
        <div className="mb-1 text-[10px] font-semibold uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
          Deterministic score breakdown
        </div>
        <BreakdownBar label="composite" value={candidate.score} />
        <BreakdownBar label="name similarity" value={candidate.breakdown.name_similarity} />
        <div className="mt-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
          shared identifiers {candidate.breakdown.shared_identifiers.length} · shared neighbors{" "}
          {candidate.breakdown.shared_neighbors.shared_count} · field matches{" "}
          {candidate.breakdown.field_matches.length} · field conflicts{" "}
          {candidate.breakdown.field_conflicts.length}
        </div>
        {candidate.breakdown.shared_neighbors.sample_neighbors.length > 0 && (
          <div className="mt-1 text-[11px]">
            Shared neighbors: {candidate.breakdown.shared_neighbors.sample_neighbors.join(", ")}
          </div>
        )}
      </div>
      <div data-testid="resolution-merge-preview">
        <div className="mb-1 text-[10px] font-semibold uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
          Pre-merge impact preview (read-only)
        </div>
        <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
          consolidating fields {candidate.merge_preview.consolidating_fields.length} · conflicting
          fields {candidate.merge_preview.conflicting_fields.length} · edges{" "}
          {candidate.merge_preview.consolidating_edges.length}
        </div>
        {candidate.merge_preview.conflicting_fields.map((delta) => (
          <div key={delta.key} className="mt-1 text-[11px]">
            conflict {delta.key}: {delta.left_value ?? "—"} vs {delta.right_value ?? "—"}
          </div>
        ))}
      </div>
      <label className="flex flex-col gap-1 text-[11px]">
        Analyst rationale
        <input
          className="rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px]"
          style={{ borderColor: "var(--border)" }}
          value={ui.rationale}
          onChange={(event) => onPatch({ rationale: event.target.value })}
          data-testid="resolution-rationale"
        />
      </label>
      <label className="flex items-center gap-2 text-[11px]">
        <input
          type="checkbox"
          checked={ui.confirmMerge}
          onChange={(event) => onPatch({ confirmMerge: event.target.checked })}
          data-testid="resolution-confirm-merge"
        />
        I confirm this reversible merge. Candidate pairs never auto-merge.
      </label>
      <div className="flex flex-wrap gap-2">
        <button
          type="button"
          className="rounded-[3px] px-3 py-1.5 text-[12px] font-medium disabled:opacity-40"
          style={{ background: "var(--accent)", color: "#f4f8ff" }}
          disabled={busy || !canConfirmMerge(ui.survivorId, ui.rationale, ui.confirmMerge)}
          onClick={onConfirmMerge}
          data-testid="resolution-merge"
        >
          Confirm Reversible Merge
        </button>
        <button
          type="button"
          className="rounded-[3px] px-3 py-1.5 text-[12px] disabled:opacity-40"
          style={{ border: "1px solid var(--border)", color: "var(--danger)" }}
          disabled={busy || !canMarkNotSame(ui.rationale)}
          onClick={onMarkNotSame}
          data-testid="resolution-not-same"
        >
          Mark Not-Same
        </button>
        <button
          type="button"
          className="rounded-[3px] border px-3 py-1.5 text-[12px]"
          style={{ borderColor: "var(--border)" }}
          onClick={onOpenMergeLedger}
          data-testid="resolution-open-ledger"
        >
          Open Merge Ledger
        </button>
      </div>
    </div>
  );
}

function EntityCard({
  title,
  entity,
  selected,
  onSelect,
  onInspect,
  onGraph,
}: {
  title: string;
  entity: ResolutionStudioEntitySnapshot;
  selected: boolean;
  onSelect: () => void;
  onInspect: () => void;
  onGraph: () => void;
}) {
  return (
    <div
      className="rounded-[3px] border p-2"
      style={{
        borderColor: selected ? "var(--accent)" : "var(--border)",
        background: selected ? "var(--accent-soft)" : "var(--bg-2)",
      }}
    >
      <div className="text-[10px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
        {selected ? `${title} · survivor` : title}
      </div>
      <button type="button" className="mt-1 text-left" onClick={onSelect}>
        <div className="text-[13px] font-medium">{entity.label}</div>
        <div className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
          {entity.short_ref} · {entity.kind} · {entity.neighbor_count} neighbors
        </div>
      </button>
      <div className="mt-1 flex flex-wrap items-center gap-1">
        <ProvenanceBadge provenance={entity.provenance} />
        <MarkingPill marking={entity.marking} />
      </div>
      <ul className="mt-2 space-y-0.5">
        {entity.identifier_summary.map((field) => (
          <li key={`${field.key}:${field.value}`} className="mono text-[10px]">
            {field.key}={field.value}
          </li>
        ))}
      </ul>
      <div className="mt-2 flex gap-2">
        <button
          type="button"
          className="text-[11px]"
          style={{ color: "var(--accent)" }}
          onClick={onInspect}
          data-testid={`resolution-inspect-${entity.id}`}
        >
          Inspect Entity
        </button>
        <button
          type="button"
          className="text-[11px]"
          style={{ color: "var(--accent)" }}
          onClick={onGraph}
          data-testid={`resolution-graph-${entity.id}`}
        >
          Open in Graph
        </button>
      </div>
    </div>
  );
}

function BreakdownBar({ label, value }: { label: string; value: number }) {
  return (
    <div className="mb-1">
      <div className="flex justify-between text-[10px]" style={{ color: "var(--text-muted)" }}>
        <span>{label}</span>
        <span className="mono">{value.toFixed(2)}</span>
      </div>
      <div className="h-1.5 overflow-hidden rounded-[2px]" style={{ background: "var(--bg-2)" }}>
        <div className="h-full" style={{ width: scoreBarWidth(value), background: "var(--accent)" }} />
      </div>
    </div>
  );
}

function ConflictsPane({
  rows,
  query,
  onQuery,
  onSelectEntity,
  onOpenInGraph,
}: {
  rows: ResolutionStudioPropertyConflict[];
  query: string;
  onQuery: (value: string) => void;
  onSelectEntity: (entityId: string) => void;
  onOpenInGraph: (entityId: string) => void;
}) {
  return (
    <div className="scroll-thin min-h-0 flex-1 overflow-auto p-3" data-testid="resolution-conflicts">
      <input
        className="mb-3 w-full max-w-md rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
        style={{ borderColor: "var(--border)" }}
        placeholder="Search property conflicts"
        value={query}
        onChange={(event) => onQuery(event.target.value)}
        data-testid="resolution-conflict-search"
      />
      {rows.length === 0 && (
        <div className="text-[12px]" style={{ color: "var(--text-faint)" }}>
          No property conflicts under the current ceiling.
        </div>
      )}
      <div className="space-y-2">
        {rows.map((row) => (
          <div
            key={`${row.entity_id}:${row.key}`}
            className="rounded-[3px] border p-2"
            style={{ borderColor: "var(--border)" }}
            data-testid={`resolution-conflict-${row.entity_id}-${row.key}`}
          >
            <div className="flex flex-wrap items-center gap-2">
              <span className="text-[12px] font-medium">{row.entity_label}</span>
              <span className="mono text-[10px]">{row.key}</span>
              <MarkingPill marking={row.entity_marking} />
            </div>
            <div className="mt-2 grid gap-2 md:grid-cols-2">
              {row.assertions.map((assertion) => (
                <div
                  key={assertion.assertion_id}
                  className="rounded-[2px] border px-2 py-1 text-[11px]"
                  style={{ borderColor: "var(--border)" }}
                >
                  <div className="flex items-center gap-1">
                    <ProvenanceBadge provenance={assertion.provenance} />
                    {assertion.admiralty && (
                      <span className="mono text-[10px]">{assertion.admiralty}</span>
                    )}
                    <span className="text-[10px]" style={{ color: "var(--text-faint)" }}>
                      {assertion.confidence}
                    </span>
                  </div>
                  <div className="mt-0.5 break-all">{assertion.value}</div>
                  <div className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                    {assertion.assertion_ref} · {formatTimestamp(assertion.asserted_at)}
                  </div>
                </div>
              ))}
            </div>
            <div className="mt-2 flex gap-2">
              <button
                type="button"
                className="text-[11px]"
                style={{ color: "var(--accent)" }}
                onClick={() => onSelectEntity(row.entity_id)}
              >
                Inspect Entity
              </button>
              <button
                type="button"
                className="text-[11px]"
                style={{ color: "var(--accent)" }}
                onClick={() => onOpenInGraph(row.entity_id)}
              >
                Open in Graph
              </button>
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}

function RegistryPane({
  rows,
  query,
  onQuery,
  onExport,
}: {
  rows: ResolutionStudioView["rejections"];
  query: string;
  onQuery: (value: string) => void;
  onExport: (format: "csv" | "json") => void;
}) {
  return (
    <div className="scroll-thin min-h-0 flex-1 overflow-auto p-3" data-testid="resolution-registry">
      <div className="mb-3 flex flex-wrap gap-2">
        <input
          className="min-w-[180px] flex-1 rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
          style={{ borderColor: "var(--border)" }}
          placeholder="Search not-same registry"
          value={query}
          onChange={(event) => onQuery(event.target.value)}
          data-testid="resolution-registry-search"
        />
        <button
          type="button"
          className="rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          onClick={() => onExport("json")}
          data-testid="resolution-export-json"
        >
          Export JSON
        </button>
        <button
          type="button"
          className="rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          onClick={() => onExport("csv")}
          data-testid="resolution-export-csv"
        >
          Export CSV
        </button>
      </div>
      {rows.length === 0 && (
        <div className="text-[12px]" style={{ color: "var(--text-faint)" }}>
          No recorded not-same rejections.
        </div>
      )}
      <ul className="space-y-1">
        {rows.map((row) => (
          <li
            key={`${row.entity_a}:${row.entity_b}`}
            className="rounded-[3px] border px-2 py-2 text-[12px]"
            style={{ borderColor: "var(--border)" }}
          >
            <div className="font-medium">
              {row.label_a} ≠ {row.label_b}
            </div>
            <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
              {row.reason ?? "no rationale"} · {formatTimestamp(row.created_at)}
            </div>
          </li>
        ))}
      </ul>
    </div>
  );
}
