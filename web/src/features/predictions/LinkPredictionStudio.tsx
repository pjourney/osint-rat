import {
  useCallback,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import type { ApiClient } from "../../api/client";
import type {
  Entity,
  Hypothesis,
  LinkPredictionReport,
  Marking,
  PredictedLink,
} from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import {
  MARKING_CEILING_OPTIONS,
  MIN_COMMON_OPTIONS,
  PREDICT_LIMIT_OPTIONS,
  SCORE_TIER_OPTIONS,
  buildAchHypothesisDraft,
  collectKindPairs,
  computePredictionTelemetry,
  createInitialPredictionUiState,
  highlightEntityIdsForLead,
  rankAndFilterPredictions,
  selectPredictionLead,
  setPredictionEntityId,
  setPredictionKindPair,
  setPredictionLimit,
  setPredictionMaxMarking,
  setPredictionMinCommon,
  setPredictionSearch,
  setPredictionTier,
  tierTone,
  type MinCommonOption,
  type PredictLimitOption,
  type ScoreTier,
} from "./predictionState";

type Props = {
  client: ApiClient;
  caseId: string;
  entities: Entity[];
  caseMarking?: Marking;
  onSelectEntity: (entityId: string) => void;
  onHighlightInGraph?: (entityIds: string[]) => void;
  onOpenHypotheses?: () => void;
};

export function LinkPredictionStudio({
  client,
  caseId,
  entities,
  caseMarking = "tlp:clear",
  onSelectEntity,
  onHighlightInGraph,
  onOpenHypotheses,
}: Props) {
  const [ui, setUi] = useState(() => createInitialPredictionUiState(caseMarking));
  const [report, setReport] = useState<LinkPredictionReport | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [draftLead, setDraftLead] = useState<PredictedLink | null>(null);
  const [draftTitle, setDraftTitle] = useState("");
  const [draftStatement, setDraftStatement] = useState("");
  const [draftNotes, setDraftNotes] = useState("");
  const [draftBusy, setDraftBusy] = useState(false);
  const [draftError, setDraftError] = useState<string | null>(null);
  const [createdHypothesis, setCreatedHypothesis] = useState<Hypothesis | null>(null);

  const reload = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const next = await client.graphPredict(caseId, {
        entityId: ui.entityId || undefined,
        minCommon: ui.minCommon,
        limit: ui.limit,
        maxMarking: ui.maxMarking,
      });
      setReport(next);
    } catch (err) {
      setError(err instanceof Error ? err.message : "link prediction failed");
    } finally {
      setBusy(false);
    }
  }, [caseId, client, ui.entityId, ui.limit, ui.maxMarking, ui.minCommon]);

  useEffect(() => {
    void reload();
  }, [reload]);

  const ranked = useMemo(() => rankAndFilterPredictions(report, ui), [report, ui]);
  const telemetry = useMemo(
    () => computePredictionTelemetry(ranked, ui.maxMarking),
    [ranked, ui.maxMarking],
  );
  const kindPairs = useMemo(
    () => collectKindPairs(report?.predictions ?? []),
    [report],
  );

  const openDraft = useCallback((lead: PredictedLink) => {
    const draft = buildAchHypothesisDraft(lead);
    setDraftLead(lead);
    setDraftTitle(draft.title);
    setDraftStatement(draft.statement);
    setDraftNotes(draft.notes);
    setDraftError(null);
    setCreatedHypothesis(null);
  }, []);

  const closeDraft = useCallback(() => {
    setDraftLead(null);
    setDraftError(null);
    setCreatedHypothesis(null);
    setDraftBusy(false);
  }, []);

  const submitDraft = useCallback(async () => {
    if (!draftTitle.trim()) {
      setDraftError("Title is required.");
      return;
    }
    setDraftBusy(true);
    setDraftError(null);
    try {
      const statementParts = [draftStatement.trim()];
      if (draftNotes.trim()) {
        statementParts.push(`Notes: ${draftNotes.trim()}`);
      }
      const created = await client.createHypothesis(caseId, {
        title: draftTitle.trim(),
        statement: statementParts.filter((part) => part.length > 0).join("\n\n"),
      });
      setCreatedHypothesis(created);
    } catch (err) {
      setDraftError(err instanceof Error ? err.message : "failed to create hypothesis");
    } finally {
      setDraftBusy(false);
    }
  }, [caseId, client, draftNotes, draftStatement, draftTitle]);

  const highlightPair = useCallback(
    (lead: PredictedLink) => {
      const ids = highlightEntityIdsForLead(lead);
      if (onHighlightInGraph) {
        onHighlightInGraph(ids);
        return;
      }
      if (ids[0]) {
        onSelectEntity(ids[0]);
      }
    },
    [onHighlightInGraph, onSelectEntity],
  );

  return (
    <div className="space-y-4" data-testid="link-prediction-studio">
      <div
        className="rounded-[3px] border px-3 py-2 text-[11px]"
        style={{
          borderColor: "var(--border)",
          background: "var(--bg-1)",
          color: "var(--text-muted)",
        }}
        data-testid="predict-analytical-banner"
      >
        ANL analytical leads · structural evidence only · never auto-links · never writes
        store · ACH promotion requires explicit analyst confirmation
      </div>

      <section
        className="grid gap-2 rounded-[3px] border px-3 py-3 sm:grid-cols-2 lg:grid-cols-5"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
        data-testid="predict-telemetry"
      >
        <TelemetryCell label="Candidates" value={String(telemetry.totalCandidates)} />
        <TelemetryCell label="Strong leads" value={String(telemetry.strongLeads)} />
        <TelemetryCell
          label="Avg shared neighbors"
          value={telemetry.averageSharedNeighbors.toFixed(2)}
        />
        <div>
          <div className="text-[10px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
            TLP ceiling
          </div>
          <div className="mt-1">
            <MarkingPill marking={telemetry.activeCeiling} />
          </div>
        </div>
        <div className="flex items-end">
          <span
            className="mono rounded-[2px] border px-2 py-1 text-[10px] font-semibold tracking-wider"
            style={{
              borderColor: "var(--anl)",
              color: "var(--anl)",
              background: "color-mix(in srgb, var(--anl) 12%, transparent)",
            }}
            data-testid="predict-anl-badge"
          >
            ANL · Lead Only · No Auto-Link
          </span>
        </div>
      </section>

      <section
        className="flex flex-wrap items-end gap-3 rounded-[3px] border px-3 py-3"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
        data-testid="predict-controls"
      >
        <Control label="Anchor entity">
          <select
            value={ui.entityId}
            onChange={(event) => setUi((state) => setPredictionEntityId(state, event.target.value))}
            className="field rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", minWidth: 200 }}
            data-testid="predict-entity-filter"
          >
            <option value="">All entities</option>
            {entities.map((entity) => (
              <option key={entity.id} value={entity.id}>
                E-{entity.seq} · {entity.label || entity.value}
              </option>
            ))}
          </select>
        </Control>
        <Control label="Score tier">
          <select
            value={ui.tier}
            onChange={(event) =>
              setUi((state) =>
                setPredictionTier(state, event.target.value as ScoreTier | "all"),
              )
            }
            className="field rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)" }}
            data-testid="predict-tier-filter"
          >
            {SCORE_TIER_OPTIONS.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        </Control>
        <Control label="Kind pair">
          <select
            value={ui.kindPair}
            onChange={(event) =>
              setUi((state) => setPredictionKindPair(state, event.target.value))
            }
            className="field rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", minWidth: 160 }}
            data-testid="predict-kind-pair"
          >
            <option value="">All pairs</option>
            {kindPairs.map((pair) => (
              <option key={pair} value={pair}>
                {pair}
              </option>
            ))}
          </select>
        </Control>
        <Control label="Min shared neighbors">
          <select
            value={ui.minCommon}
            onChange={(event) =>
              setUi((state) =>
                setPredictionMinCommon(state, Number(event.target.value) as MinCommonOption),
              )
            }
            className="field rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)" }}
            data-testid="predict-min-common"
          >
            {MIN_COMMON_OPTIONS.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        </Control>
        <Control label="Limit">
          <select
            value={ui.limit}
            onChange={(event) =>
              setUi((state) =>
                setPredictionLimit(state, Number(event.target.value) as PredictLimitOption),
              )
            }
            className="field rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)" }}
            data-testid="predict-limit"
          >
            {PREDICT_LIMIT_OPTIONS.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        </Control>
        <Control label="TLP ceiling">
          <select
            value={ui.maxMarking}
            onChange={(event) =>
              setUi((state) =>
                setPredictionMaxMarking(state, event.target.value as Marking),
              )
            }
            className="field rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)" }}
            data-testid="predict-ceiling"
          >
            {MARKING_CEILING_OPTIONS.map((marking) => (
              <option key={marking} value={marking}>
                {marking.toUpperCase()}
              </option>
            ))}
          </select>
        </Control>
        <Control label="Search">
          <input
            value={ui.search}
            onChange={(event) =>
              setUi((state) => setPredictionSearch(state, event.target.value))
            }
            placeholder="Label, kind, neighbor…"
            className="field rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", minWidth: 160 }}
            data-testid="predict-search"
          />
        </Control>
        <button
          type="button"
          className="rounded-[3px] border px-3 py-1.5 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          onClick={() => void reload()}
          disabled={busy}
          data-testid="predict-refresh"
        >
          {busy ? "Refreshing…" : "Refresh"}
        </button>
      </section>

      {error && (
        <div className="text-[12px]" style={{ color: "var(--danger)" }} data-testid="predict-error">
          {error}
        </div>
      )}

      {report && (
        <div
          className="flex flex-wrap gap-3 text-[11px]"
          style={{ color: "var(--text-muted)" }}
          data-testid="predict-invariants"
        >
          <span>analytical_lead_only={String(report.analytical_lead_only)}</span>
          <span>never_auto_link={String(report.never_auto_link)}</span>
          <span>never_writes_store={String(report.never_writes_store)}</span>
          <span>rank_by={report.rank_by}</span>
          <span>candidate_count={report.candidate_count}</span>
        </div>
      )}

      <section className="space-y-2" data-testid="predict-ranked-list">
        {ranked.length === 0 && (
          <div className="text-[12px]" style={{ color: "var(--text-muted)" }}>
            {busy ? "Computing missing-edge leads…" : "No predicted leads under current filters."}
          </div>
        )}
        {ranked.map((item) => {
          const selected = ui.selectedLeadKey === item.key;
          return (
            <article
              key={item.key}
              className="rounded-[3px] border px-3 py-3"
              style={{
                borderColor: selected ? "var(--accent)" : "var(--border)",
                background: selected ? "var(--accent-soft)" : "var(--bg-1)",
              }}
              data-testid={`predict-card-${item.key}`}
              onClick={() =>
                setUi((state) => selectPredictionLead(state, item.key))
              }
            >
              <div className="flex flex-wrap items-start justify-between gap-3">
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <span
                      className="mono text-[10px] font-semibold uppercase tracking-wider"
                      style={{ color: tierTone(item.tier) }}
                      data-testid={`predict-tier-${item.key}`}
                    >
                      {item.tier}
                    </span>
                    <ProvenanceBadge provenance="analytical" />
                    <span className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                      {item.kindPair}
                    </span>
                  </div>
                  <div className="mt-1 flex flex-wrap items-center gap-2 text-[13px] font-medium">
                    <span data-testid={`predict-from-${item.key}`}>{item.lead.from_label}</span>
                    <span style={{ color: "var(--text-faint)" }}>↔</span>
                    <span data-testid={`predict-to-${item.key}`}>{item.lead.to_label}</span>
                  </div>
                  <div className="mt-1 flex flex-wrap gap-1.5">
                    <KindPill kind={item.lead.from_kind} />
                    <KindPill kind={item.lead.to_kind} />
                  </div>
                </div>
                <div className="w-40 shrink-0">
                  <div className="mb-1 flex items-center justify-between text-[10px]" style={{ color: "var(--text-muted)" }}>
                    <span>Composite</span>
                    <span className="mono">{item.scorePercent}%</span>
                  </div>
                  <div
                    className="h-1.5 overflow-hidden rounded-full"
                    style={{ background: "var(--bg-3)" }}
                    data-testid={`predict-meter-${item.key}`}
                  >
                    <div
                      className="h-full rounded-full"
                      style={{
                        width: `${item.scorePercent}%`,
                        background: tierTone(item.tier),
                      }}
                    />
                  </div>
                </div>
              </div>

              <div
                className="mt-3 grid gap-2 text-[11px] sm:grid-cols-2 lg:grid-cols-4"
                style={{ color: "var(--text-muted)" }}
                data-testid={`predict-metrics-${item.key}`}
              >
                <Metric label="Common neighbors" value={String(item.lead.common_neighbors)} />
                <Metric label="Adamic–Adar" value={item.lead.adamic_adar.toFixed(3)} />
                <Metric label="Jaccard" value={item.lead.jaccard.toFixed(3)} />
                <Metric
                  label="Preferential attachment"
                  value={item.lead.preferential_attachment.toFixed(1)}
                />
              </div>

              <div className="mt-3">
                <div className="mb-1 text-[10px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
                  Shared neighbor evidence
                </div>
                <div className="flex flex-wrap gap-1.5" data-testid={`predict-neighbors-${item.key}`}>
                  {item.lead.shared_neighbor_ids.length === 0 && (
                    <span className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                      No shared neighbors listed
                    </span>
                  )}
                  {item.lead.shared_neighbor_ids.map((neighborId, index) => (
                    <button
                      key={neighborId}
                      type="button"
                      className="rounded-[2px] border px-2 py-0.5 text-[10px] hover:underline"
                      style={{ borderColor: "var(--border)", color: "var(--accent)" }}
                      onClick={(event) => {
                        event.stopPropagation();
                        onSelectEntity(neighborId);
                      }}
                      data-testid={`predict-neighbor-${neighborId}`}
                    >
                      {item.lead.shared_neighbor_labels[index] || neighborId.slice(0, 8)}
                    </button>
                  ))}
                </div>
              </div>

              <div className="mt-3 flex flex-wrap gap-1.5">
                <ActionButton
                  label="Inspect A"
                  testId={`predict-inspect-a-${item.key}`}
                  onClick={() => onSelectEntity(item.lead.from_id)}
                />
                <ActionButton
                  label="Inspect B"
                  testId={`predict-inspect-b-${item.key}`}
                  onClick={() => onSelectEntity(item.lead.to_id)}
                />
                <ActionButton
                  label="Highlight Pair in Graph"
                  testId={`predict-highlight-${item.key}`}
                  onClick={() => highlightPair(item.lead)}
                />
                <ActionButton
                  label="Draft ACH Hypothesis"
                  testId={`predict-draft-${item.key}`}
                  accent
                  onClick={() => openDraft(item.lead)}
                />
              </div>
            </article>
          );
        })}
      </section>

      {draftLead && (
        <div
          className="fixed inset-0 z-40 flex items-end justify-center bg-black/40 p-4 sm:items-center"
          data-testid="predict-ach-drawer"
          role="dialog"
          aria-modal="true"
          aria-labelledby="predict-ach-title"
        >
          <div
            className="w-full max-w-xl animate-drawer-in rounded-[3px] border p-4 shadow-lg"
            style={{ borderColor: "var(--border)", background: "var(--bg-0)" }}
          >
            <div className="flex items-start justify-between gap-3">
              <div>
                <div className="text-[10px] uppercase tracking-[0.14em]" style={{ color: "var(--text-faint)" }}>
                  Human-in-the-loop ACH promotion
                </div>
                <h2 id="predict-ach-title" className="text-[15px] font-semibold">
                  Draft ACH Hypothesis
                </h2>
                <p className="mt-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
                  Prefill cites deterministic ANL scores and shared neighbors only. Creating a
                  hypothesis does not create a relationship.
                </p>
              </div>
              <button
                type="button"
                className="rounded-[3px] border px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--border)" }}
                onClick={closeDraft}
                data-testid="predict-ach-close"
              >
                Close
              </button>
            </div>

            {createdHypothesis ? (
              <div className="mt-4 space-y-3" data-testid="predict-ach-success">
                <div className="text-[12px]" style={{ color: "var(--ok)" }}>
                  Created hypothesis H-{createdHypothesis.seq}.
                </div>
                <div className="flex flex-wrap gap-2">
                  {onOpenHypotheses && (
                    <button
                      type="button"
                      className="rounded-[3px] border px-3 py-1.5 text-[11px]"
                      style={{
                        borderColor: "var(--accent)",
                        background: "var(--accent-soft)",
                      }}
                      onClick={() => {
                        onOpenHypotheses();
                        closeDraft();
                      }}
                      data-testid="predict-ach-open-hypotheses"
                    >
                      Open Hypotheses
                    </button>
                  )}
                  <button
                    type="button"
                    className="rounded-[3px] border px-3 py-1.5 text-[11px]"
                    style={{ borderColor: "var(--border)" }}
                    onClick={closeDraft}
                    data-testid="predict-ach-done"
                  >
                    Done
                  </button>
                </div>
              </div>
            ) : (
              <div className="mt-4 space-y-3">
                <label className="block text-[11px]" style={{ color: "var(--text-muted)" }}>
                  Title
                  <input
                    value={draftTitle}
                    onChange={(event) => setDraftTitle(event.target.value)}
                    className="field mt-1 w-full rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px]"
                    style={{ borderColor: "var(--border)" }}
                    data-testid="predict-ach-title-input"
                  />
                </label>
                <label className="block text-[11px]" style={{ color: "var(--text-muted)" }}>
                  Statement
                  <textarea
                    value={draftStatement}
                    onChange={(event) => setDraftStatement(event.target.value)}
                    rows={5}
                    className="field mt-1 w-full rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px]"
                    style={{ borderColor: "var(--border)" }}
                    data-testid="predict-ach-statement-input"
                  />
                </label>
                <label className="block text-[11px]" style={{ color: "var(--text-muted)" }}>
                  Notes
                  <textarea
                    value={draftNotes}
                    onChange={(event) => setDraftNotes(event.target.value)}
                    rows={3}
                    className="field mt-1 w-full rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px]"
                    style={{ borderColor: "var(--border)" }}
                    data-testid="predict-ach-notes-input"
                  />
                </label>
                {draftError && (
                  <div className="text-[12px]" style={{ color: "var(--danger)" }} data-testid="predict-ach-error">
                    {draftError}
                  </div>
                )}
                <div className="flex flex-wrap gap-2">
                  <button
                    type="button"
                    className="rounded-[3px] border px-3 py-1.5 text-[11px] font-medium"
                    style={{
                      borderColor: "var(--accent)",
                      background: "var(--accent-soft)",
                    }}
                    onClick={() => void submitDraft()}
                    disabled={draftBusy}
                    data-testid="predict-ach-submit"
                  >
                    {draftBusy ? "Creating…" : "Create ACH Hypothesis"}
                  </button>
                  <button
                    type="button"
                    className="rounded-[3px] border px-3 py-1.5 text-[11px]"
                    style={{ borderColor: "var(--border)" }}
                    onClick={closeDraft}
                    disabled={draftBusy}
                  >
                    Cancel
                  </button>
                </div>
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
}

function TelemetryCell({ label, value }: { label: string; value: string }) {
  return (
    <div>
      <div className="text-[10px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
        {label}
      </div>
      <div className="mono mt-1 text-[16px] font-semibold tracking-tight">{value}</div>
    </div>
  );
}

function Control({ label, children }: { label: string; children: ReactNode }) {
  return (
    <label className="flex flex-col gap-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
      <span>{label}</span>
      {children}
    </label>
  );
}

function Metric({ label, value }: { label: string; value: string }) {
  return (
    <div className="rounded-[2px] border px-2 py-1" style={{ borderColor: "var(--border)" }}>
      <div className="text-[10px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
        {label}
      </div>
      <div className="mono text-[12px]" style={{ color: "var(--text)" }}>
        {value}
      </div>
    </div>
  );
}

function KindPill({ kind }: { kind: string }) {
  return (
    <span
      className="mono rounded-[2px] border px-1.5 py-0.5 text-[10px]"
      style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
    >
      {kind}
    </span>
  );
}

function ActionButton({
  label,
  onClick,
  testId,
  accent = false,
}: {
  label: string;
  onClick: () => void;
  testId: string;
  accent?: boolean;
}) {
  return (
    <button
      type="button"
      className="rounded-[3px] border px-2 py-1 text-[10px]"
      style={{
        borderColor: accent ? "var(--accent)" : "var(--border)",
        background: accent ? "var(--accent-soft)" : "transparent",
        color: accent ? "var(--accent)" : "var(--text)",
      }}
      onClick={(event) => {
        event.stopPropagation();
        onClick();
      }}
      data-testid={testId}
    >
      {label}
    </button>
  );
}
