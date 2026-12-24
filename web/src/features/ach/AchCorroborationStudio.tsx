import { useCallback, useEffect, useMemo, useState, type CSSProperties } from "react";
import type { ApiClient } from "../../api/client";
import type {
  AchMatrix,
  CaseEvent,
  CorroborationReport,
  Entity,
  EvidenceKind,
  EvidenceStance,
  Finding,
  Hypothesis,
  HypothesisEvidence,
  HypothesisStatus,
  Marking,
  Source,
} from "../../api/types";
import { AdmiraltyBadge } from "../../components/AdmiraltyBadge";
import { MarkingPill } from "../../components/MarkingPill";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import {
  ACH_CEILING_OPTIONS,
  CREDIBILITY_CODES,
  RELIABILITY_CODES,
  bucketCorroborationClaims,
  buildAdmiraltyGrid,
  computeAchTelemetry,
  createInitialAchState,
  filterClaimItems,
  filterDiagnosticEvidenceRows,
  filterSourcesByAdmiraltyCell,
  heatIntensity,
  maxAdmiraltyCellCount,
  patchAchState,
  stanceDisplayLabel,
  type AchStudioState,
  type ClaimListItem,
} from "./achState";
import {
  claimWarningsForEvidence,
  evidenceShortRef,
  resolveEvidenceMeta,
  type EvidenceCatalog,
} from "./evidenceLabel";
import {
  cellLabel,
  cellToStance,
  nextCellScore,
  stanceToCell,
  type CellScore,
} from "./stance";

type Props = {
  client: ApiClient;
  caseId: string;
  caseMarking?: Marking;
  entities: Entity[];
  sources: Source[];
  findings: Finding[];
  events: CaseEvent[];
  onSelectEntity: (entityId: string) => void;
  onOpenInGraph?: (entityId: string) => void;
};

const STATUS_OPTIONS: HypothesisStatus[] = ["open", "supported", "refuted", "archived"];

export function AchCorroborationStudio({
  client,
  caseId,
  caseMarking = "unmarked",
  entities,
  sources,
  findings,
  events,
  onSelectEntity,
  onOpenInGraph,
}: Props) {
  const [ui, setUi] = useState<AchStudioState>(() => createInitialAchState(caseMarking));
  const [hypotheses, setHypotheses] = useState<Hypothesis[]>([]);
  const [matrix, setMatrix] = useState<AchMatrix | null>(null);
  const [links, setLinks] = useState<HypothesisEvidence[]>([]);
  const [corroboration, setCorroboration] = useState<CorroborationReport | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [title, setTitle] = useState("");
  const [statement, setStatement] = useState("");
  const [scoringKey, setScoringKey] = useState<string | null>(null);

  const patch = useCallback((partial: Partial<AchStudioState>) => {
    setUi((current) => patchAchState(current, partial));
  }, []);

  const catalog = useMemo<EvidenceCatalog>(
    () => ({ sources, findings, entities, events }),
    [entities, events, findings, sources],
  );

  const reload = useCallback(async () => {
    setBusy(true);
    setError(null);
    const maxMarking = ui.maxMarking || undefined;
    try {
      const [hypoPage, matrixPage, evidencePage, corr] = await Promise.all([
        client.listHypotheses(caseId, { maxMarking }),
        client.getAchMatrix(caseId, { maxMarking }),
        client.listHypothesisEvidence(caseId, { maxMarking }),
        client.getCorroboration(caseId, { maxMarking }).catch(() => null),
      ]);
      setHypotheses(hypoPage.hypotheses);
      setMatrix(matrixPage);
      setLinks(evidencePage.evidence);
      setCorroboration(corr);
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to load ACH studio");
    } finally {
      setBusy(false);
    }
  }, [caseId, client, ui.maxMarking]);

  useEffect(() => {
    void reload();
  }, [reload]);

  const ranked = matrix?.hypotheses ?? [];
  const evidenceRows = useMemo(
    () => filterDiagnosticEvidenceRows(matrix?.evidence ?? [], ui.diagnosticOnly),
    [matrix?.evidence, ui.diagnosticOnly],
  );

  const hypoById = useMemo(() => {
    const map = new Map<string, Hypothesis>();
    for (const item of hypotheses) {
      map.set(item.id, item);
    }
    return map;
  }, [hypotheses]);

  const cellLookup = useMemo(() => {
    const map = new Map<string, EvidenceStance>();
    for (const row of matrix?.evidence ?? []) {
      for (const cell of row.cells) {
        map.set(`${row.evidence_kind}:${row.evidence_id}:${cell.hypothesis_id}`, cell.stance);
      }
    }
    return map;
  }, [matrix?.evidence]);

  const admiraltyGrid = useMemo(
    () => buildAdmiraltyGrid(sources, findings),
    [findings, sources],
  );
  const maxHeat = useMemo(
    () => maxAdmiraltyCellCount(admiraltyGrid),
    [admiraltyGrid],
  );
  const filteredGrade = useMemo(
    () =>
      filterSourcesByAdmiraltyCell(
        sources,
        findings,
        ui.admiraltyReliability,
        ui.admiraltyCredibility,
      ),
    [findings, sources, ui.admiraltyCredibility, ui.admiraltyReliability],
  );
  const claimItems = useMemo(
    () => bucketCorroborationClaims(corroboration),
    [corroboration],
  );
  const visibleClaims = useMemo(
    () => filterClaimItems(claimItems, ui.claimBucket),
    [claimItems, ui.claimBucket],
  );
  const telemetry = useMemo(
    () =>
      computeAchTelemetry({
        matrix,
        corroboration,
        maxMarking: ui.maxMarking,
      }),
    [corroboration, matrix, ui.maxMarking],
  );

  const onCreate = async () => {
    if (!title.trim()) {
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await client.createHypothesis(caseId, {
        title: title.trim(),
        statement: statement.trim(),
      });
      setTitle("");
      setStatement("");
      patch({ showCreateForm: false });
      await reload();
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to create hypothesis");
      setBusy(false);
    }
  };

  const onStatusChange = async (hypothesisId: string, status: HypothesisStatus) => {
    setBusy(true);
    setError(null);
    try {
      await client.updateHypothesisStatus(caseId, hypothesisId, status);
      await reload();
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to update status");
      setBusy(false);
    }
  };

  const onScoreCell = async (
    hypothesisId: string,
    evidenceKind: EvidenceKind,
    evidenceId: string,
    current: CellScore,
  ) => {
    const next = nextCellScore(current);
    const key = `${hypothesisId}:${evidenceKind}:${evidenceId}`;
    setScoringKey(key);
    setError(null);
    try {
      const stance = cellToStance(next);
      if (stance === null) {
        await client.unlinkHypothesisEvidence(caseId, hypothesisId, evidenceKind, evidenceId);
      } else {
        await client.scoreHypothesisEvidence(caseId, hypothesisId, {
          evidence_kind: evidenceKind,
          evidence_id: evidenceId,
          stance,
          weight: "medium",
        });
      }
      await reload();
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to score cell");
    } finally {
      setScoringKey(null);
    }
  };

  const inspectEntity = (entityId: string) => {
    onSelectEntity(entityId);
  };

  const openInGraph = (entityId: string) => {
    onSelectEntity(entityId);
    onOpenInGraph?.(entityId);
  };

  return (
    <div
      className="flex h-full min-h-0 flex-col animate-fade-rise"
      data-testid="ach-corroboration-studio"
    >
      <header
        className="flex flex-wrap items-end justify-between gap-3 border-b px-4 py-3"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      >
        <div className="min-w-0 flex-1">
          <div
            className="text-[10px] font-semibold uppercase tracking-[0.16em]"
            style={{ color: "var(--text-faint)" }}
          >
            Analysis of Competing Hypotheses · NATO Admiralty
          </div>
          <h1 className="text-[15px] font-semibold tracking-tight">
            ACH Matrix & Corroboration Studio
          </h1>
          <p className="mt-0.5 text-[11px]" style={{ color: "var(--text-muted)" }}>
            Heuer-ranked inconsistency matrix, diagnostic evidence, and A1–F6 source
            reliability — every stance is an explicit analyst action with ANL provenance.
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <label className="flex items-center gap-1.5 text-[10px]" style={{ color: "var(--text-muted)" }}>
            TLP ceiling
            <select
              className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
              style={{ borderColor: "var(--border)" }}
              value={ui.maxMarking}
              onChange={(event) =>
                patch({ maxMarking: event.target.value as Marking | "" })
              }
              data-testid="ach-ceiling-select"
            >
              <option value="">none</option>
              {ACH_CEILING_OPTIONS.map((marking) => (
                <option key={marking} value={marking}>
                  {marking}
                </option>
              ))}
            </select>
          </label>
          <div
            className="inline-flex rounded-[3px] border p-0.5"
            style={{ borderColor: "var(--border)" }}
            data-testid="ach-panel-tabs"
          >
            <PanelTab
              active={ui.panel === "matrix"}
              label="ACH Matrix"
              testId="ach-panel-matrix"
              onClick={() => patch({ panel: "matrix" })}
            />
            <PanelTab
              active={ui.panel === "admiralty"}
              label="Admiralty & Corroboration"
              testId="ach-panel-admiralty"
              onClick={() => patch({ panel: "admiralty" })}
            />
          </div>
          <button
            type="button"
            className="rounded-[3px] border px-3 py-1.5 text-[11px] font-medium"
            style={{ borderColor: "var(--border-strong)", background: "var(--accent-soft)" }}
            onClick={() => patch({ showCreateForm: !ui.showCreateForm })}
            data-testid="ach-toggle-form"
          >
            {ui.showCreateForm ? "Cancel" : "New hypothesis"}
          </button>
          <button
            type="button"
            className="rounded-[3px] border px-3 py-1.5 text-[11px]"
            style={{ borderColor: "var(--border)" }}
            onClick={() => void reload()}
            disabled={busy}
            data-testid="ach-refresh"
          >
            Refresh
          </button>
        </div>
      </header>

      <TelemetryStrip telemetry={telemetry} />

      {ui.showCreateForm && (
        <div
          className="border-b px-4 py-3"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
          data-testid="ach-create-form"
        >
          <div className="grid max-w-2xl gap-2">
            <input
              value={title}
              onChange={(event) => setTitle(event.target.value)}
              placeholder="Hypothesis title"
              className="rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px] outline-none"
              style={{ borderColor: "var(--border)" }}
              data-testid="ach-title-input"
            />
            <textarea
              value={statement}
              onChange={(event) => setStatement(event.target.value)}
              placeholder="Optional statement"
              rows={2}
              className="rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px] outline-none"
              style={{ borderColor: "var(--border)" }}
              data-testid="ach-statement-input"
            />
            <div>
              <button
                type="button"
                className="rounded-[3px] px-3 py-1.5 text-[11px] font-medium"
                style={{ background: "var(--accent)", color: "#f4f8ff" }}
                onClick={() => void onCreate()}
                disabled={busy || !title.trim()}
                data-testid="ach-create-submit"
              >
                Create
              </button>
            </div>
          </div>
        </div>
      )}

      {error && (
        <div
          className="border-b px-4 py-2 text-[12px]"
          style={{ borderColor: "var(--border)", color: "var(--danger)" }}
          data-testid="ach-error"
        >
          {error}
        </div>
      )}

      {ui.panel === "matrix" ? (
        <div className="min-h-0 flex-1 overflow-auto scroll-thin p-3" data-testid="ach-matrix-panel">
          <div className="mb-3 flex flex-wrap items-center gap-2">
            <button
              type="button"
              className="rounded-[3px] border px-2.5 py-1 text-[10px] font-semibold uppercase tracking-wide"
              style={{
                borderColor: ui.diagnosticOnly ? "rgba(45,114,210,0.5)" : "var(--border)",
                background: ui.diagnosticOnly ? "rgba(45,114,210,0.16)" : "transparent",
                color: ui.diagnosticOnly ? "#5b91e0" : "var(--text-muted)",
              }}
              onClick={() => patch({ diagnosticOnly: !ui.diagnosticOnly })}
              data-testid="ach-diagnostic-only"
              aria-pressed={ui.diagnosticOnly}
            >
              Diagnostic Only
            </button>
            <span className="text-[10px]" style={{ color: "var(--text-faint)" }}>
              Click cells to cycle Consistent / Inconsistent / Neutral / N/A
            </span>
          </div>
          {ranked.length === 0 && !busy && (
            <div className="px-2 py-8 text-center text-[12px]" style={{ color: "var(--text-muted)" }}>
              No hypotheses yet. Create competing theories to start ACH scoring.
            </div>
          )}
          {ranked.length > 0 && (
            <table className="w-full border-collapse text-left" data-testid="ach-matrix-table">
              <thead>
                <tr>
                  <th
                    className="sticky left-0 z-10 border-b px-2 py-2 text-[10px] uppercase tracking-wider"
                    style={{
                      borderColor: "var(--border)",
                      background: "var(--bg-1)",
                      color: "var(--text-faint)",
                      minWidth: 220,
                    }}
                  >
                    Evidence
                  </th>
                  {ranked.map((row) => {
                    const full = hypoById.get(row.hypothesis_id);
                    return (
                      <th
                        key={row.hypothesis_id}
                        className="border-b px-2 py-2 align-top"
                        style={{ borderColor: "var(--border)", minWidth: 140 }}
                        data-testid={`ach-hypothesis-col-${row.seq}`}
                      >
                        <div className="flex items-start justify-between gap-2">
                          <div>
                            <div className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                              #{row.rank} · H-{row.seq}
                            </div>
                            <div className="text-[12px] font-semibold leading-snug">{row.title}</div>
                            {full?.statement ? (
                              <div className="mt-1 text-[10px] leading-snug" style={{ color: "var(--text-muted)" }}>
                                {full.statement}
                              </div>
                            ) : null}
                          </div>
                          {full && <ProvenanceBadge provenance={full.provenance} />}
                        </div>
                        <div className="mt-2 flex flex-wrap items-center gap-1.5">
                          <StatusBadge status={row.status} />
                          {full && <MarkingPill marking={full.marking} />}
                          <select
                            className="rounded-[2px] border bg-transparent px-1 py-0.5 text-[10px]"
                            style={{ borderColor: "var(--border)" }}
                            value={row.status}
                            onChange={(event) =>
                              void onStatusChange(
                                row.hypothesis_id,
                                event.target.value as HypothesisStatus,
                              )
                            }
                            data-testid={`ach-status-${row.seq}`}
                          >
                            {STATUS_OPTIONS.map((status) => (
                              <option key={status} value={status}>
                                {status}
                              </option>
                            ))}
                          </select>
                        </div>
                        <div className="mt-2 mono text-[10px]" style={{ color: "var(--text-muted)" }}>
                          I={row.inconsistency_score} · S={row.support_score} · +{row.supports_count}/−
                          {row.refutes_count}/~{row.neutral_count}
                        </div>
                      </th>
                    );
                  })}
                </tr>
              </thead>
              <tbody>
                {evidenceRows.map((row) => {
                  const meta = resolveEvidenceMeta(row.evidence_kind, row.evidence_id, catalog);
                  const warnings = claimWarningsForEvidence(
                    row.evidence_id,
                    corroboration?.claims ?? [],
                  );
                  const shortRef = evidenceShortRef(row.evidence_kind, meta.seq);
                  return (
                    <tr
                      key={`${row.evidence_kind}:${row.evidence_id}`}
                      className={row.diagnostic ? "ach-diagnostic" : undefined}
                      style={
                        row.diagnostic
                          ? { background: "rgba(45, 114, 210, 0.08)" }
                          : undefined
                      }
                      data-testid={`ach-evidence-row-${row.evidence_id}`}
                      data-diagnostic={row.diagnostic ? "true" : "false"}
                    >
                      <td
                        className="sticky left-0 z-[1] border-b px-2 py-2 align-top"
                        style={{
                          borderColor: "var(--border)",
                          background: row.diagnostic ? "rgba(22, 35, 52, 0.98)" : "var(--bg-1)",
                        }}
                      >
                        <div className="flex items-start gap-2">
                          <div className="min-w-0 flex-1">
                            <div className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                              {shortRef} · {row.evidence_kind}
                            </div>
                            <button
                              type="button"
                              className="text-left text-[12px] font-medium hover:underline"
                              onClick={() => {
                                if (row.evidence_kind === "entity") {
                                  inspectEntity(row.evidence_id);
                                }
                              }}
                            >
                              {meta.label}
                            </button>
                            <div className="mt-1 flex flex-wrap items-center gap-1.5">
                              <ProvenanceBadge provenance={meta.provenance} />
                              <AdmiraltyBadge grade={meta.admiralty} />
                              {meta.marking && <MarkingPill marking={meta.marking} />}
                              {row.diagnostic && (
                                <span
                                  className="mono rounded-[2px] px-1.5 py-[1px] text-[9px] font-semibold tracking-wide"
                                  style={{
                                    color: "#5b91e0",
                                    background: "rgba(45, 114, 210, 0.16)",
                                    border: "1px solid rgba(45, 114, 210, 0.4)",
                                  }}
                                  data-testid="ach-diagnostic-badge"
                                  title={`Diagnosticity score ${row.diagnosticity_score}`}
                                >
                                  DIAG {row.diagnosticity_score}
                                </span>
                              )}
                              {warnings.singleSource && (
                                <span
                                  className="mono rounded-[2px] px-1.5 py-[1px] text-[9px] font-semibold"
                                  style={{
                                    color: "#d4923c",
                                    background: "rgba(200, 118, 25, 0.16)",
                                    border: "1px solid rgba(200, 118, 25, 0.4)",
                                  }}
                                  data-testid="ach-single-source"
                                >
                                  SINGLE-SOURCE
                                </span>
                              )}
                              {warnings.circular && (
                                <span
                                  className="mono rounded-[2px] px-1.5 py-[1px] text-[9px] font-semibold"
                                  style={{
                                    color: "#cd4246",
                                    background: "rgba(205, 66, 70, 0.14)",
                                    border: "1px solid rgba(205, 66, 70, 0.4)",
                                  }}
                                  data-testid="ach-circular"
                                >
                                  CIRCULAR
                                </span>
                              )}
                            </div>
                          </div>
                        </div>
                      </td>
                      {ranked.map((hypo) => {
                        const stance =
                          cellLookup.get(
                            `${row.evidence_kind}:${row.evidence_id}:${hypo.hypothesis_id}`,
                          ) ?? null;
                        const cell = stanceToCell(stance);
                        const key = `${hypo.hypothesis_id}:${row.evidence_kind}:${row.evidence_id}`;
                        return (
                          <td
                            key={hypo.hypothesis_id}
                            className="border-b px-2 py-2 text-center"
                            style={{ borderColor: "var(--border)" }}
                          >
                            <button
                              type="button"
                              className="mono inline-flex h-8 min-w-[2.5rem] items-center justify-center rounded-[3px] border px-1 text-[11px] font-semibold transition-colors"
                              style={cellStyle(cell)}
                              title={cellLabel(cell)}
                              disabled={scoringKey === key}
                              onClick={() =>
                                void onScoreCell(
                                  hypo.hypothesis_id,
                                  row.evidence_kind,
                                  row.evidence_id,
                                  cell,
                                )
                              }
                              data-testid={`ach-cell-${hypo.seq}-${row.evidence_id}`}
                              data-score={cell}
                              aria-label={stanceDisplayLabel(stance)}
                            >
                              {cellDisplay(cell)}
                            </button>
                          </td>
                        );
                      })}
                    </tr>
                  );
                })}
                {evidenceRows.length === 0 && (
                  <tr>
                    <td
                      colSpan={ranked.length + 1}
                      className="px-3 py-6 text-center text-[12px]"
                      style={{ color: "var(--text-muted)" }}
                    >
                      {ui.diagnosticOnly
                        ? "No diagnostic evidence rows match this filter."
                        : "No evidence linked yet. Score cells after linking sources, findings, or entities via CLI or cell create (Consistent/Inconsistent/Neutral)."}
                      {!ui.diagnosticOnly && links.length > 0
                        ? ` (${links.length} raw links loaded)`
                        : null}
                    </td>
                  </tr>
                )}
              </tbody>
            </table>
          )}
        </div>
      ) : (
        <div
          className="min-h-0 flex-1 overflow-auto scroll-thin p-3"
          data-testid="ach-admiralty-panel"
        >
          <div className="grid gap-3 lg:grid-cols-[minmax(0,1.1fr)_minmax(0,1fr)]">
            <section
              className="rounded-[3px] border p-3"
              style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
            >
              <h2 className="text-[12px] font-semibold tracking-tight">
                NATO Admiralty A1–F6
              </h2>
              <p className="mt-0.5 text-[11px]" style={{ color: "var(--text-muted)" }}>
                Source Reliability (A–F) × Information Credibility (1–6). Click a cell to
                filter graded sources and findings.
              </p>
              <div className="mt-3 overflow-x-auto">
                <table className="border-collapse text-center" data-testid="ach-admiralty-grid">
                  <thead>
                    <tr>
                      <th
                        className="px-1.5 py-1 text-[9px] uppercase tracking-wider"
                        style={{ color: "var(--text-faint)" }}
                      >
                        Rel \\ Cred
                      </th>
                      {CREDIBILITY_CODES.map((credibility) => (
                        <th
                          key={credibility}
                          className="mono px-1.5 py-1 text-[10px]"
                          style={{ color: "var(--text-muted)" }}
                        >
                          {credibility}
                        </th>
                      ))}
                    </tr>
                  </thead>
                  <tbody>
                    {RELIABILITY_CODES.map((reliability) => (
                      <tr key={reliability}>
                        <th
                          className="mono px-1.5 py-1 text-[10px]"
                          style={{ color: "var(--text-muted)" }}
                        >
                          {reliability}
                        </th>
                        {CREDIBILITY_CODES.map((credibility) => {
                          const cell = admiraltyGrid.cells.find(
                            (item) =>
                              item.reliability === reliability &&
                              item.credibility === credibility,
                          );
                          const count = cell?.count ?? 0;
                          const active =
                            ui.admiraltyReliability === reliability &&
                            ui.admiraltyCredibility === credibility;
                          const intensity = heatIntensity(count, maxHeat);
                          return (
                            <td key={`${reliability}${credibility}`} className="p-0.5">
                              <button
                                type="button"
                                className="mono h-8 w-10 rounded-[2px] border text-[11px] font-semibold"
                                style={{
                                  borderColor: active
                                    ? "rgba(45,114,210,0.7)"
                                    : "var(--border)",
                                  background:
                                    count === 0
                                      ? "transparent"
                                      : `rgba(45, 114, 210, ${0.08 + intensity * 0.42})`,
                                  color: count === 0 ? "var(--text-faint)" : "#8eb6ef",
                                }}
                                onClick={() => {
                                  if (active) {
                                    patch({
                                      admiraltyReliability: null,
                                      admiraltyCredibility: null,
                                    });
                                    return;
                                  }
                                  patch({
                                    admiraltyReliability: reliability,
                                    admiraltyCredibility: credibility,
                                  });
                                }}
                                data-testid={`ach-admiralty-cell-${reliability}${credibility}`}
                                data-count={count}
                              >
                                {count}
                              </button>
                            </td>
                          );
                        })}
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
              <div className="mt-2 text-[10px]" style={{ color: "var(--text-faint)" }}>
                Graded {admiraltyGrid.gradedSources} · Ungraded {admiraltyGrid.ungradedSources}
                {ui.admiraltyReliability && ui.admiraltyCredibility
                  ? ` · Filter ${ui.admiraltyReliability}${ui.admiraltyCredibility}`
                  : ""}
              </div>
              {(ui.admiraltyReliability || ui.admiraltyCredibility) && (
                <div className="mt-3 space-y-1" data-testid="ach-admiralty-filtered-list">
                  {filteredGrade.sources.map((source) => (
                    <div
                      key={source.id}
                      className="flex items-center justify-between gap-2 rounded-[2px] border px-2 py-1.5 text-[11px]"
                      style={{ borderColor: "var(--border)" }}
                    >
                      <span className="truncate">
                        S-{source.seq} · {source.title || source.kind}
                      </span>
                      <AdmiraltyBadge grade={source.admiralty} />
                    </div>
                  ))}
                  {filteredGrade.findings.map((finding) => (
                    <div
                      key={finding.id}
                      className="flex items-center justify-between gap-2 rounded-[2px] border px-2 py-1.5 text-[11px]"
                      style={{ borderColor: "var(--border)" }}
                    >
                      <span className="truncate">
                        F-{finding.seq} · {finding.title}
                      </span>
                      <div className="flex items-center gap-1.5">
                        <AdmiraltyBadge grade={finding.admiralty} />
                        <MarkingPill marking={finding.marking} />
                      </div>
                    </div>
                  ))}
                  {filteredGrade.sources.length === 0 &&
                    filteredGrade.findings.length === 0 && (
                      <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                        No graded items in this cell.
                      </div>
                    )}
                </div>
              )}
            </section>

            <section
              className="rounded-[3px] border p-3"
              style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
              data-testid="ach-corroboration-panel"
            >
              <div className="flex flex-wrap items-end justify-between gap-2">
                <div>
                  <h2 className="text-[12px] font-semibold tracking-tight">
                    Corroboration & Conflict
                  </h2>
                  <p className="mt-0.5 text-[11px]" style={{ color: "var(--text-muted)" }}>
                    Multi-origin corroboration versus contested and single-source leads.
                  </p>
                </div>
                <select
                  className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
                  style={{ borderColor: "var(--border)" }}
                  value={ui.claimBucket}
                  onChange={(event) =>
                    patch({
                      claimBucket: event.target.value as AchStudioState["claimBucket"],
                    })
                  }
                  data-testid="ach-claim-bucket"
                >
                  <option value="all">All claims</option>
                  <option value="corroborated">Corroborated</option>
                  <option value="contested">Contested</option>
                  <option value="single_source">Single-source</option>
                </select>
              </div>
              <div className="mt-3 space-y-2">
                {visibleClaims.length === 0 && (
                  <div className="py-6 text-center text-[12px]" style={{ color: "var(--text-muted)" }}>
                    No corroboration claims for this filter.
                  </div>
                )}
                {visibleClaims.map((item) => (
                  <ClaimCard
                    key={`${item.claim.kind}:${item.claim.claim_key}`}
                    item={item}
                    onInspect={inspectEntity}
                    onOpenInGraph={openInGraph}
                  />
                ))}
              </div>
            </section>
          </div>
        </div>
      )}
    </div>
  );
}

function TelemetryStrip({
  telemetry,
}: {
  telemetry: ReturnType<typeof computeAchTelemetry>;
}) {
  const tiles = [
    { label: "Hypotheses", value: String(telemetry.activeHypotheses), testId: "ach-kpi-hypotheses" },
    {
      label: "Diagnostic evidence",
      value: String(telemetry.diagnosticEvidence),
      testId: "ach-kpi-diagnostic",
    },
    {
      label: "Leading",
      value: telemetry.leadingHypothesisTitle
        ? `${telemetry.leadingHypothesisTitle} (I=${telemetry.leadingInconsistency ?? 0})`
        : "—",
      testId: "ach-kpi-leading",
    },
    {
      label: "Corroborated",
      value: String(telemetry.corroboratedClaims),
      testId: "ach-kpi-corroborated",
    },
    {
      label: "Single / contested",
      value: `${telemetry.singleSourceClaims} / ${telemetry.contestedClaims}`,
      testId: "ach-kpi-conflict",
    },
    {
      label: "TLP ceiling",
      value: telemetry.activeCeiling,
      testId: "ach-kpi-ceiling",
    },
  ];
  return (
    <div
      className="grid grid-cols-2 gap-2 border-b px-4 py-3 sm:grid-cols-3 xl:grid-cols-6"
      style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
      data-testid="ach-telemetry-strip"
    >
      {tiles.map((tile) => (
        <div
          key={tile.label}
          className="rounded-[3px] border px-2.5 py-2"
          style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
          data-testid={tile.testId}
        >
          <div
            className="text-[9px] font-semibold uppercase tracking-[0.12em]"
            style={{ color: "var(--text-faint)" }}
          >
            {tile.label}
          </div>
          <div className="mt-1 truncate text-[12px] font-semibold leading-snug">{tile.value}</div>
        </div>
      ))}
    </div>
  );
}

function PanelTab({
  active,
  label,
  testId,
  onClick,
}: {
  active: boolean;
  label: string;
  testId: string;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      className="rounded-[2px] px-2.5 py-1 text-[10px] font-semibold uppercase tracking-wide"
      style={{
        background: active ? "var(--accent-soft)" : "transparent",
        color: active ? "var(--text)" : "var(--text-muted)",
      }}
      onClick={onClick}
      data-testid={testId}
      aria-pressed={active}
    >
      {label}
    </button>
  );
}

function ClaimCard({
  item,
  onInspect,
  onOpenInGraph,
}: {
  item: ClaimListItem;
  onInspect: (entityId: string) => void;
  onOpenInGraph: (entityId: string) => void;
}) {
  const entityId = item.claim.entity_id;
  const tone =
    item.bucket === "corroborated"
      ? { fg: "#3d9b6a", bg: "rgba(35,133,81,0.14)" }
      : item.bucket === "contested"
        ? { fg: "#cd4246", bg: "rgba(205,66,70,0.14)" }
        : { fg: "#d4923c", bg: "rgba(200,118,25,0.14)" };
  return (
    <div
      className="rounded-[3px] border px-3 py-2"
      style={{ borderColor: "var(--border)" }}
      data-testid={`ach-claim-${item.claim.claim_key}`}
      data-bucket={item.bucket}
    >
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-1.5">
            <span
              className="mono rounded-[2px] px-1.5 py-[1px] text-[9px] font-semibold uppercase tracking-wide"
              style={{ color: tone.fg, background: tone.bg }}
            >
              {item.bucket.replace("_", "-")}
            </span>
            <span className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
              {item.claim.kind}
            </span>
            {item.claim.strongest_admiralty && (
              <AdmiraltyBadge grade={item.claim.strongest_admiralty} />
            )}
          </div>
          <div className="mt-1 text-[12px] font-medium">{item.label}</div>
          <div className="mt-0.5 mono text-[10px]" style={{ color: "var(--text-muted)" }}>
            origins {item.claim.distinct_origins} · sources {item.claim.distinct_sources}
            {item.claim.circular_warnings.length > 0
              ? ` · circular ${item.claim.circular_warnings.length}`
              : ""}
          </div>
        </div>
        {entityId && (
          <div className="flex flex-wrap gap-1.5">
            <button
              type="button"
              className="rounded-[2px] border px-2 py-1 text-[10px]"
              style={{ borderColor: "var(--border)" }}
              onClick={() => onInspect(entityId)}
              data-testid={`ach-claim-inspect-${entityId}`}
            >
              Inspect
            </button>
            <button
              type="button"
              className="rounded-[2px] border px-2 py-1 text-[10px]"
              style={{ borderColor: "var(--border-strong)", background: "var(--accent-soft)" }}
              onClick={() => onOpenInGraph(entityId)}
              data-testid={`ach-claim-open-${entityId}`}
            >
              Open in Graph
            </button>
          </div>
        )}
      </div>
    </div>
  );
}

function StatusBadge({ status }: { status: HypothesisStatus }) {
  const tone =
    status === "supported"
      ? { fg: "#3d9b6a", bg: "rgba(35,133,81,0.16)" }
      : status === "refuted"
        ? { fg: "#cd4246", bg: "rgba(205,66,70,0.14)" }
        : status === "archived"
          ? { fg: "#5f6b7a", bg: "rgba(95,107,122,0.16)" }
          : { fg: "#5b91e0", bg: "rgba(45,114,210,0.16)" };
  return (
    <span
      className="mono rounded-[2px] px-1.5 py-[1px] text-[9px] font-semibold uppercase tracking-wide"
      style={{ color: tone.fg, background: tone.bg }}
      data-testid="ach-status-badge"
    >
      {status}
    </span>
  );
}

function cellDisplay(cell: CellScore): string {
  switch (cell) {
    case "C":
      return "Cons";
    case "I":
      return "Inc";
    case "N":
      return "Neu";
    default:
      return "N/A";
  }
}

function cellStyle(cell: CellScore): CSSProperties {
  switch (cell) {
    case "C":
      return {
        color: "#3d9b6a",
        borderColor: "rgba(35, 133, 81, 0.5)",
        background: "rgba(35, 133, 81, 0.14)",
      };
    case "I":
      return {
        color: "#cd4246",
        borderColor: "rgba(205, 66, 70, 0.5)",
        background: "rgba(205, 66, 70, 0.14)",
      };
    case "N":
      return {
        color: "#8b98a8",
        borderColor: "var(--border-strong)",
        background: "var(--bg-2)",
      };
    default:
      return {
        color: "var(--text-faint)",
        borderColor: "var(--border)",
        background: "transparent",
      };
  }
}

/** Legacy alias — the studio is the single ACH surface. */
export { AchCorroborationStudio as AchMatrixView };
