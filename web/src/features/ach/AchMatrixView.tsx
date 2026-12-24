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
  Source,
} from "../../api/types";
import { AdmiraltyBadge } from "../../components/AdmiraltyBadge";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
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
  entities: Entity[];
  sources: Source[];
  findings: Finding[];
  events: CaseEvent[];
  onSelectEntity: (entityId: string) => void;
};

const STATUS_OPTIONS: HypothesisStatus[] = ["open", "supported", "refuted", "archived"];

export function AchMatrixView({
  client,
  caseId,
  entities,
  sources,
  findings,
  events,
  onSelectEntity,
}: Props) {
  const [hypotheses, setHypotheses] = useState<Hypothesis[]>([]);
  const [matrix, setMatrix] = useState<AchMatrix | null>(null);
  const [links, setLinks] = useState<HypothesisEvidence[]>([]);
  const [corroboration, setCorroboration] = useState<CorroborationReport | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [showForm, setShowForm] = useState(false);
  const [title, setTitle] = useState("");
  const [statement, setStatement] = useState("");
  const [scoringKey, setScoringKey] = useState<string | null>(null);

  const catalog = useMemo<EvidenceCatalog>(
    () => ({ sources, findings, entities, events }),
    [entities, events, findings, sources],
  );

  const reload = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const [hypoPage, matrixPage, evidencePage, corr] = await Promise.all([
        client.listHypotheses(caseId),
        client.getAchMatrix(caseId),
        client.listHypothesisEvidence(caseId),
        client.getCorroboration(caseId).catch(() => null),
      ]);
      setHypotheses(hypoPage.hypotheses);
      setMatrix(matrixPage);
      setLinks(evidencePage.evidence);
      setCorroboration(corr);
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to load ACH matrix");
    } finally {
      setBusy(false);
    }
  }, [caseId, client]);

  useEffect(() => {
    void reload();
  }, [reload]);

  const ranked = matrix?.hypotheses ?? [];
  const evidenceRows = matrix?.evidence ?? [];

  const hypoById = useMemo(() => {
    const map = new Map<string, Hypothesis>();
    for (const item of hypotheses) {
      map.set(item.id, item);
    }
    return map;
  }, [hypotheses]);

  const cellLookup = useMemo(() => {
    const map = new Map<string, EvidenceStance>();
    for (const row of evidenceRows) {
      for (const cell of row.cells) {
        map.set(`${row.evidence_kind}:${row.evidence_id}:${cell.hypothesis_id}`, cell.stance);
      }
    }
    return map;
  }, [evidenceRows]);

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
      setShowForm(false);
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

  return (
    <div className="flex h-full min-h-0 flex-col animate-fade-rise" data-testid="ach-matrix-view">
      <header
        className="flex flex-wrap items-center gap-3 border-b px-4 py-3"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      >
        <div className="min-w-0 flex-1">
          <div className="text-[10px] uppercase tracking-[0.14em]" style={{ color: "var(--text-faint)" }}>
            Analysis of Competing Hypotheses
          </div>
          <h1 className="text-[15px] font-semibold tracking-tight">ACH Matrix</h1>
          <p className="mt-0.5 text-[11px]" style={{ color: "var(--text-muted)" }}>
            Ranked by fewest weighted inconsistencies (Heuer). Click cells to cycle C / I / N / —.
          </p>
        </div>
        <button
          type="button"
          className="rounded-[3px] border px-3 py-1.5 text-[11px] font-medium"
          style={{ borderColor: "var(--border-strong)", background: "var(--accent-soft)" }}
          onClick={() => setShowForm((value) => !value)}
          data-testid="ach-toggle-form"
        >
          {showForm ? "Cancel" : "New hypothesis"}
        </button>
        <button
          type="button"
          className="rounded-[3px] border px-3 py-1.5 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          onClick={() => void reload()}
          disabled={busy}
        >
          Refresh
        </button>
      </header>

      {showForm && (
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
        <div className="border-b px-4 py-2 text-[12px]" style={{ borderColor: "var(--border)", color: "var(--danger)" }}>
          {error}
        </div>
      )}

      <div className="min-h-0 flex-1 overflow-auto scroll-thin p-3">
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
                                onSelectEntity(row.evidence_id);
                              }
                            }}
                          >
                            {meta.label}
                          </button>
                          <div className="mt-1 flex flex-wrap items-center gap-1.5">
                            <ProvenanceBadge provenance={meta.provenance} />
                            <AdmiraltyBadge grade={meta.admiralty} />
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
                            className="mono inline-flex h-8 w-10 items-center justify-center rounded-[3px] border text-[13px] font-semibold transition-colors"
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
                          >
                            {cell}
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
                    No evidence linked yet. Score cells after linking sources, findings, or entities
                    via CLI or cell create (C/I/N).
                    {links.length > 0 ? ` (${links.length} raw links loaded)` : null}
                  </td>
                </tr>
              )}
            </tbody>
          </table>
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

export { stanceToCell, nextCellScore, cellToStance };
