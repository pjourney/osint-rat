import { useCallback, useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import type { Marking, ProposalStudioCard, ProposalStudioView } from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import { formatTimestamp } from "../../lib/format";
import { isEditableTarget } from "../../lib/shortcuts";
import {
  CONFIDENCE_STEPS,
  PROPOSAL_CEILING_OPTIONS,
  PROPOSAL_KIND_FILTERS,
  PROPOSAL_STATUS_FILTERS,
  canConfirmBatch,
  confidenceMeterWidth,
  createInitialProposalState,
  downloadProposalExport,
  filterProposalCards,
  findProposalCard,
  formatProposalQueueCsv,
  formatProposalQueueJson,
  moveProposalSelection,
  patchProposalState,
  pendingSelectableIds,
  proposalExportFilename,
  studioStatusLabel,
  toggleProposalChecked,
  type ProposalStudioState,
  type ProposalStudioTab,
} from "./proposalState";

type Props = {
  client: ApiClient;
  caseId: string;
  caseMarking?: Marking;
  refreshToken?: number;
  onChanged?: () => void;
  onSelectEntity?: (entityId: string) => void;
  onOpenInGraph?: (entityId: string) => void;
};

const TABS: Array<{ id: ProposalStudioTab; label: string }> = [
  { id: "triage", label: "Triage Queue" },
  { id: "inspector", label: "Diff & Evidence" },
  { id: "audit", label: "Decision Audit Log" },
];

export function ProposalStudio({
  client,
  caseId,
  caseMarking = "unmarked",
  refreshToken = 0,
  onChanged,
  onSelectEntity,
  onOpenInGraph,
}: Props) {
  const [ui, setUi] = useState<ProposalStudioState>(() =>
    createInitialProposalState(caseMarking),
  );
  const [view, setView] = useState<ProposalStudioView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const patch = useCallback((partial: Partial<ProposalStudioState>) => {
    setUi((current) => patchProposalState(current, partial));
  }, []);

  const reload = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const studio = await client.getProposalStudio(caseId, {
        maxMarking: ui.maxMarking || undefined,
        status: ui.statusFilter,
        kind: ui.kindFilter === "all" ? undefined : ui.kindFilter,
        minConfidence: ui.minConfidence,
      });
      setView(studio);
      setUi((current) => {
        const visible = filterProposalCards(studio.proposals, current.searchQuery);
        const selectedId =
          current.selectedId && visible.some((card) => card.id === current.selectedId)
            ? current.selectedId
            : (visible[0]?.id ?? null);
        return patchProposalState(current, { selectedId });
      });
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to load proposal studio");
      setView(null);
    } finally {
      setBusy(false);
    }
  }, [caseId, client, ui.kindFilter, ui.maxMarking, ui.minConfidence, ui.statusFilter]);

  useEffect(() => {
    void reload();
  }, [reload, refreshToken]);

  const cards = useMemo(
    () => filterProposalCards(view?.proposals ?? [], ui.searchQuery),
    [ui.searchQuery, view],
  );
  const selected = findProposalCard(cards, ui.selectedId);

  useEffect(() => {
    function onKey(event: KeyboardEvent) {
      if (isEditableTarget(event.target)) {
        return;
      }
      if (event.key === "j" || event.key === "J") {
        event.preventDefault();
        patch({ selectedId: moveProposalSelection(cards, ui.selectedId, 1) });
      }
      if (event.key === "k" || event.key === "K") {
        event.preventDefault();
        patch({ selectedId: moveProposalSelection(cards, ui.selectedId, -1) });
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [cards, patch, ui.selectedId]);

  async function decideSelected(decision: "approve" | "reject") {
    if (!canConfirmBatch(ui.selectedIds, ui.rationale, decision)) {
      setError("Select pending proposals and enter a rationale before deciding.");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await client.batchDecideProposals(caseId, {
        confirm: true,
        decision,
        proposal_ids: ui.selectedIds,
        rationale: ui.rationale.trim(),
      });
      patch({ selectedIds: [], rationale: "" });
      await reload();
      onChanged?.();
    } catch (err) {
      setError(err instanceof Error ? err.message : "batch decide failed");
    } finally {
      setBusy(false);
    }
  }

  function decideOne(card: ProposalStudioCard) {
    patch({
      selectedIds: [card.id],
      selectedId: card.id,
    });
  }

  function exportQueue(format: "csv" | "json") {
    if (!view) {
      return;
    }
    if (format === "csv") {
      downloadProposalExport(
        formatProposalQueueCsv(cards),
        proposalExportFilename(caseId, "csv"),
        "text/csv;charset=utf-8",
      );
      return;
    }
    downloadProposalExport(
      formatProposalQueueJson({ ...view, proposals: cards }),
      proposalExportFilename(caseId, "json"),
      "application/json",
    );
  }

  return (
    <div
      className="scroll-thin flex h-full flex-col overflow-hidden animate-fade-rise"
      data-testid="proposal-studio"
    >
      <header className="border-b px-4 py-3" style={{ borderColor: "var(--border)" }}>
        <div className="text-[10px] uppercase tracking-[0.16em]" style={{ color: "var(--text-faint)" }}>
          AI Proposal & Analyst Review Queue
        </div>
        <h1 className="mt-1 text-[20px] font-semibold tracking-tight">Human-in-the-loop Studio</h1>
        <p className="mt-1 max-w-3xl text-[12px]" style={{ color: "var(--text-muted)" }}>
          AI proposals never mutate the case until an analyst explicitly approves them. Approved
          inference stays labelled AI and is never relabelled as collected fact.
        </p>
        {view && (
          <div className="mt-3 flex flex-wrap gap-2 text-[11px]" data-testid="proposal-kpis">
            <Kpi label="Pending" value={view.kpis.pending} />
            <Kpi label="Approved" value={view.kpis.approved} />
            <Kpi label="Rejected" value={view.kpis.rejected} />
            <Kpi label="Avg confidence" value={view.kpis.average_confidence.toFixed(2)} />
            <Kpi label="Redacted" value={view.kpis.redacted_count} />
            <span
              className="rounded-[2px] border px-1.5 py-0.5"
              style={{ borderColor: "var(--border)", color: "var(--ok)" }}
            >
              zero silent writeback
            </span>
            <span
              className="rounded-[2px] border px-1.5 py-0.5"
              style={{ borderColor: "var(--border)", color: "var(--ok)" }}
            >
              AI never relabelled COL
            </span>
          </div>
        )}
      </header>

      <div className="flex flex-wrap items-center gap-2 border-b px-4 py-2" style={{ borderColor: "var(--border)" }}>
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
            data-testid={`proposal-tab-${tab.id}`}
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
            data-testid="proposal-max-marking"
          >
            <option value="">Case default</option>
            {PROPOSAL_CEILING_OPTIONS.map((marking) => (
              <option key={marking} value={marking}>
                {marking}
              </option>
            ))}
          </select>
        </label>
      </div>

      {error && (
        <div className="px-4 py-2 text-[12px]" style={{ color: "var(--danger)" }} data-testid="proposal-error">
          {error}
        </div>
      )}

      {ui.tab === "triage" && (
        <TriageQueue
          ui={ui}
          cards={cards}
          selected={selected}
          busy={busy}
          onPatch={patch}
          onDecideOne={decideOne}
          onConfirm={decideSelected}
        />
      )}
      {ui.tab === "inspector" && (
        <DiffInspector
          card={selected}
          onSelectEntity={onSelectEntity}
          onOpenInGraph={onOpenInGraph}
        />
      )}
      {ui.tab === "audit" && (
        <AuditLog
          view={view}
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

function TriageQueue({
  ui,
  cards,
  selected,
  busy,
  onPatch,
  onDecideOne,
  onConfirm,
}: {
  ui: ProposalStudioState;
  cards: ProposalStudioCard[];
  selected: ProposalStudioCard | null;
  busy: boolean;
  onPatch: (partial: Partial<ProposalStudioState>) => void;
  onDecideOne: (card: ProposalStudioCard) => void;
  onConfirm: (decision: "approve" | "reject") => Promise<void>;
}) {
  const pendingIds = pendingSelectableIds(cards);
  return (
    <div className="grid min-h-0 flex-1 grid-cols-1 gap-0 lg:grid-cols-[minmax(280px,38%)_1fr]">
      <section className="scroll-thin overflow-auto border-r p-3" style={{ borderColor: "var(--border)" }}>
        <div className="mb-2 flex flex-wrap gap-2">
          {PROPOSAL_STATUS_FILTERS.map((status) => (
            <button
              key={status}
              type="button"
              className="rounded-[3px] border px-2 py-0.5 text-[10px] uppercase"
              style={{
                borderColor: ui.statusFilter === status ? "var(--accent)" : "var(--border)",
              }}
              onClick={() => onPatch({ statusFilter: status })}
              data-testid={`proposal-status-${status}`}
            >
              {status}
            </button>
          ))}
        </div>
        <div className="mb-2 flex flex-wrap gap-2">
          <select
            className="rounded-[3px] border bg-transparent px-1 py-0.5 text-[11px]"
            style={{ borderColor: "var(--border)" }}
            value={ui.kindFilter}
            onChange={(event) =>
              onPatch({
                kindFilter: event.target.value as ProposalStudioState["kindFilter"],
              })
            }
            data-testid="proposal-kind-filter"
          >
            {PROPOSAL_KIND_FILTERS.map((kind) => (
              <option key={kind} value={kind}>
                {kind}
              </option>
            ))}
          </select>
          <label className="flex items-center gap-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
            Min confidence
            <select
              className="rounded-[3px] border bg-transparent px-1 py-0.5"
              style={{ borderColor: "var(--border)" }}
              value={String(ui.minConfidence)}
              onChange={(event) => onPatch({ minConfidence: Number(event.target.value) })}
              data-testid="proposal-min-confidence"
            >
              {CONFIDENCE_STEPS.map((step) => (
                <option key={step} value={step}>
                  {step.toFixed(2)}
                </option>
              ))}
            </select>
          </label>
        </div>
        <input
          className="mb-2 w-full rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
          style={{ borderColor: "var(--border)" }}
          placeholder="Search proposals"
          value={ui.searchQuery}
          onChange={(event) => onPatch({ searchQuery: event.target.value })}
          data-testid="proposal-search"
        />
        <div className="mb-2 text-[11px]" style={{ color: "var(--text-faint)" }} data-testid="proposal-pending-count">
          {pendingIds.length} pending in view · j/k to move
        </div>
        {cards.length === 0 && (
          <div className="text-[12px]" style={{ color: "var(--text-faint)" }}>
            No proposals match the current filters.
          </div>
        )}
        <ul className="space-y-2">
          {cards.map((card) => {
            const checked = ui.selectedIds.includes(card.id);
            const active = selected?.id === card.id;
            return (
              <li key={card.id}>
                <article
                  className="rounded-[3px] border px-2 py-2"
                  style={{
                    borderColor: active ? "var(--accent)" : "var(--border)",
                    background: "var(--bg-1)",
                  }}
                  data-testid={`proposal-${card.id}`}
                >
                  <div className="flex items-start gap-2">
                    <input
                      type="checkbox"
                      checked={checked}
                      disabled={card.status !== "pending"}
                      onChange={() =>
                        onPatch({
                          selectedIds: toggleProposalChecked(ui.selectedIds, card.id),
                        })
                      }
                      data-testid={`proposal-check-${card.id}`}
                    />
                    <button
                      type="button"
                      className="min-w-0 flex-1 text-left"
                      onClick={() => onPatch({ selectedId: card.id, tab: "inspector" })}
                    >
                      <div className="flex flex-wrap items-center gap-1">
                        <span className="mono text-[11px] font-semibold">{card.short_ref}</span>
                        <span className="text-[10px] uppercase" style={{ color: "var(--text-faint)" }}>
                          {card.kind}
                        </span>
                        <ProvenanceBadge provenance={card.provenance} />
                        <MarkingPill marking={card.marking} />
                      </div>
                      <div className="mt-1 text-[12px]">{card.summary}</div>
                      <div className="mt-1 text-[10px]" style={{ color: "var(--text-muted)" }}>
                        {studioStatusLabel(card.studio_status)} · {card.confidence_label} ·{" "}
                        {formatTimestamp(card.created_at)}
                      </div>
                    </button>
                  </div>
                  {card.status === "pending" && (
                    <div className="mt-2 flex gap-2">
                      <button
                        type="button"
                        className="rounded-[3px] border px-2 py-0.5 text-[11px]"
                        style={{ borderColor: "rgba(35,133,81,0.55)", color: "var(--ok)" }}
                        disabled={busy}
                        onClick={() => onDecideOne(card)}
                        data-testid={`approve-${card.id}`}
                      >
                        Approve
                      </button>
                      <button
                        type="button"
                        className="rounded-[3px] border px-2 py-0.5 text-[11px]"
                        style={{ borderColor: "rgba(205,66,70,0.55)", color: "var(--danger)" }}
                        disabled={busy}
                        onClick={() => onDecideOne(card)}
                        data-testid={`reject-${card.id}`}
                      >
                        Reject
                      </button>
                    </div>
                  )}
                </article>
              </li>
            );
          })}
        </ul>
      </section>
      <section className="scroll-thin overflow-auto p-3">
        <DiffInspector card={selected} />
        <div
          className="mt-3 rounded-[3px] border p-3"
          style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
          data-testid="proposal-batch-bar"
        >
          <div className="text-[11px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
            Batch decision
          </div>
          <p className="mt-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
            Explicit confirm is required. Merge proposals never auto-apply.
          </p>
          <textarea
            className="mt-2 w-full rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
            style={{ borderColor: "var(--border)" }}
            rows={2}
            placeholder="Analyst rationale (required)"
            value={ui.rationale}
            onChange={(event) => onPatch({ rationale: event.target.value })}
            data-testid="proposal-rationale"
          />
          <div className="mt-2 flex flex-wrap gap-2">
            <button
              type="button"
              className="rounded-[3px] border px-2 py-1 text-[11px]"
              style={{ borderColor: "rgba(35,133,81,0.55)", color: "var(--ok)" }}
              disabled={busy || !canConfirmBatch(ui.selectedIds, ui.rationale, "approve")}
              onClick={() => void onConfirm("approve")}
              data-testid="proposal-batch-approve"
            >
              Confirm Approve ({ui.selectedIds.length})
            </button>
            <button
              type="button"
              className="rounded-[3px] border px-2 py-1 text-[11px]"
              style={{ borderColor: "rgba(205,66,70,0.55)", color: "var(--danger)" }}
              disabled={busy || !canConfirmBatch(ui.selectedIds, ui.rationale, "reject")}
              onClick={() => void onConfirm("reject")}
              data-testid="proposal-batch-reject"
            >
              Confirm Reject ({ui.selectedIds.length})
            </button>
          </div>
        </div>
      </section>
    </div>
  );
}

function DiffInspector({
  card,
  onSelectEntity,
  onOpenInGraph,
}: {
  card: ProposalStudioCard | null;
  onSelectEntity?: (entityId: string) => void;
  onOpenInGraph?: (entityId: string) => void;
}) {
  if (!card) {
    return (
      <div className="p-4 text-[12px]" style={{ color: "var(--text-faint)" }} data-testid="proposal-inspector-empty">
        Select a proposal to inspect the before/after diff.
      </div>
    );
  }
  return (
    <div className="space-y-3 p-1" data-testid="proposal-inspector">
      <div className="flex flex-wrap items-center gap-2">
        <span className="mono text-[12px] font-semibold">{card.short_ref}</span>
        <ProvenanceBadge provenance={card.provenance} title="AI inference lineage" />
        <MarkingPill marking={card.marking} />
        <span className="text-[11px]" style={{ color: "var(--text-muted)" }}>
          {studioStatusLabel(card.studio_status)}
        </span>
      </div>
      <p className="text-[12px]">{card.diff.summary}</p>
      <div>
        <div className="mb-1 text-[10px] uppercase" style={{ color: "var(--text-faint)" }}>
          Confidence {card.confidence_label}
        </div>
        <div className="h-1.5 rounded-[2px]" style={{ background: "var(--bg-2)" }}>
          <div
            className="h-1.5 rounded-[2px]"
            style={{ width: confidenceMeterWidth(card.confidence), background: "var(--ai)" }}
            data-testid="proposal-confidence-meter"
          />
        </div>
      </div>
      <div className="grid gap-2 md:grid-cols-2">
        <DiffColumn title="Current case" fields={card.diff.before} testId="proposal-diff-before" />
        <DiffColumn title="If approved" fields={card.diff.after} testId="proposal-diff-after" />
      </div>
      <div>
        <div className="mb-1 text-[10px] uppercase" style={{ color: "var(--text-faint)" }}>
          Supporting evidence
        </div>
        {card.evidence.length === 0 && (
          <div className="text-[11px]" style={{ color: "var(--text-faint)" }}>
            No visible evidence citations under the current TLP ceiling.
          </div>
        )}
        <ul className="space-y-1">
          {card.evidence.map((item) => (
            <li
              key={`${item.kind}-${item.id}`}
              className="rounded-[2px] border px-2 py-1 text-[11px]"
              style={{ borderColor: "var(--border)" }}
            >
              <span className="mono">{item.reference}</span> · {item.label}{" "}
              <MarkingPill marking={item.marking} />
            </li>
          ))}
        </ul>
      </div>
      {card.target_entity_ids.length > 0 && (
        <div className="flex flex-wrap gap-2">
          {card.target_entity_ids.map((entityId) => (
            <span key={entityId} className="flex gap-1">
              <button
                type="button"
                className="rounded-[3px] border px-2 py-0.5 text-[11px]"
                style={{ borderColor: "var(--border)" }}
                onClick={() => onSelectEntity?.(entityId)}
                data-testid={`inspect-entity-${entityId}`}
              >
                Inspect Entity
              </button>
              <button
                type="button"
                className="rounded-[3px] border px-2 py-0.5 text-[11px]"
                style={{ borderColor: "var(--border)" }}
                onClick={() => onOpenInGraph?.(entityId)}
                data-testid={`open-graph-${entityId}`}
              >
                Open in Graph
              </button>
            </span>
          ))}
        </div>
      )}
    </div>
  );
}

function DiffColumn({
  title,
  fields,
  testId,
}: {
  title: string;
  fields: ProposalStudioCard["diff"]["before"];
  testId: string;
}) {
  return (
    <div
      className="rounded-[3px] border p-2"
      style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      data-testid={testId}
    >
      <div className="mb-1 text-[10px] uppercase" style={{ color: "var(--text-faint)" }}>
        {title}
      </div>
      <dl className="space-y-1 text-[11px]">
        {fields.map((item) => (
          <div key={`${item.field}-${item.change}-${item.value}`}>
            <dt className="mono" style={{ color: "var(--text-faint)" }}>
              {item.field} · {item.change}
            </dt>
            <dd>{item.value || "—"}</dd>
          </div>
        ))}
      </dl>
    </div>
  );
}

function AuditLog({
  view,
  onExport,
}: {
  view: ProposalStudioView | null;
  onExport: (format: "csv" | "json") => void;
}) {
  const rows = view?.audit ?? [];
  return (
    <div className="scroll-thin flex-1 overflow-auto p-4" data-testid="proposal-audit">
      <div className="mb-3 flex flex-wrap gap-2">
        <button
          type="button"
          className="rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          onClick={() => onExport("json")}
          data-testid="proposal-export-json"
        >
          Export JSON
        </button>
        <button
          type="button"
          className="rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          onClick={() => onExport("csv")}
          data-testid="proposal-export-csv"
        >
          Export CSV
        </button>
      </div>
      {rows.length === 0 && (
        <div className="text-[12px]" style={{ color: "var(--text-faint)" }}>
          No decided proposals in the current TLP-redacted queue.
        </div>
      )}
      <ul className="space-y-2">
        {rows.map((row) => (
          <li
            key={row.proposal_id}
            className="rounded-[3px] border px-3 py-2 text-[12px]"
            style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
          >
            <div className="mono text-[11px]">
              {row.short_ref} · {row.before_status} → {row.after_status}
            </div>
            <div>{row.summary}</div>
            <div className="mt-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
              {row.decided_by ?? "—"} · {row.decided_at ? formatTimestamp(row.decided_at) : "—"}
              {row.rationale ? ` · ${row.rationale}` : ""}
            </div>
          </li>
        ))}
      </ul>
    </div>
  );
}
