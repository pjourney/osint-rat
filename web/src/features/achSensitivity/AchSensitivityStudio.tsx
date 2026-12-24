import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { ApiClient } from "../../api/client";
import type { AchSensitivityView, AchSimulateView, AppView, Marking } from "../../api/types";
import {
  NATO_RELIABILITY_OPTIONS,
  achSensitivityExportFilename,
  appendRatingOverride,
  createInitialAchSensitivityState,
  downloadAchSensitivityExport,
  formatAchSensitivityCsv,
  formatAchSensitivityJson,
  formatAchSensitivityMarkdown,
  gaugeStrokeDash,
  loadAchSensitivitySession,
  rankingBarWidth,
  saveAchSensitivitySession,
  scenarioLabel,
  sortLeaveOneOut,
  toAchSensitivityQuery,
  toAchSimulateRequest,
  toggleExcludedEvidence,
  verdictLabel,
  type AchSensitivityUiState,
} from "./achSensitivityState";

type Props = {
  client: ApiClient;
  caseId: string;
  caseMarking?: Marking;
  onOpenStudio: (view: AppView) => void;
};

const GAUGE_RADIUS = 42;
const CONTROL = "rounded-[3px] border px-2 py-1 text-[12px]";

export function AchSensitivityStudio({
  client,
  caseId,
  caseMarking = "tlp:clear",
  onOpenStudio,
}: Props) {
  const [ui, setUi] = useState<AchSensitivityUiState>(() =>
    loadAchSensitivitySession(caseId, createInitialAchSensitivityState()),
  );
  const [view, setView] = useState<AchSensitivityView | null>(null);
  const [simulation, setSimulation] = useState<AchSimulateView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const loadGeneration = useRef(0);

  const patch = useCallback(
    (partial: Partial<AchSensitivityUiState>) => {
      setUi((current) => {
        const next = { ...current, ...partial };
        saveAchSensitivitySession(caseId, next);
        return next;
      });
    },
    [caseId],
  );

  const load = useCallback(async () => {
    const generation = loadGeneration.current + 1;
    loadGeneration.current = generation;
    setBusy(true);
    setError(null);
    try {
      const next = await client.getAchSensitivity(
        caseId,
        toAchSensitivityQuery(ui, { markingCeiling: caseMarking }),
      );
      if (loadGeneration.current !== generation) {
        return;
      }
      setView(next);
    } catch (caught) {
      if (loadGeneration.current !== generation) {
        return;
      }
      setView(null);
      setError(caught instanceof Error ? caught.message : "ach sensitivity studio failed");
    } finally {
      if (loadGeneration.current === generation) {
        setBusy(false);
      }
    }
  }, [caseId, caseMarking, client, ui.natoWeighted, ui.query]);

  useEffect(() => {
    void load();
  }, [caseId, caseMarking, load]);

  const runSimulation = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const next = await client.simulateAchScenario(
        caseId,
        toAchSimulateRequest(ui, { markingCeiling: caseMarking }),
      );
      setSimulation(next);
    } catch (caught) {
      setSimulation(null);
      setError(caught instanceof Error ? caught.message : "ach simulation failed");
    } finally {
      setBusy(false);
    }
  }, [caseId, caseMarking, client, ui]);

  const leaveOneOut = useMemo(() => (view ? sortLeaveOneOut(view.leave_one_out) : []), [view]);
  const gauge = gaugeStrokeDash(view?.robustness_score ?? 0, GAUGE_RADIUS);

  return (
    <div className="flex h-full min-h-0 flex-col" data-testid="ach-sensitivity-studio">
      <header
        className="flex flex-wrap items-center gap-3 border-b px-4 py-3"
        style={{ borderColor: "var(--border)" }}
      >
        <div>
          <div className="text-[11px] uppercase tracking-wide" style={{ color: "var(--text-muted)" }}>
            ACH Sim
          </div>
          <div className="text-[15px] font-semibold">Hypothesis Sensitivity & What-If</div>
        </div>
        <label className="flex items-center gap-2 text-[12px]">
          <input
            type="checkbox"
            checked={ui.natoWeighted}
            data-testid="ach-sens-nato-weighted"
            onChange={(event) => patch({ natoWeighted: event.target.checked })}
          />
          NATO weighted
        </label>
        <input
          className={CONTROL}
          style={{ borderColor: "var(--border)" }}
          value={ui.query}
          placeholder="Search visible evidence"
          data-testid="ach-sens-query"
          onChange={(event) => patch({ query: event.target.value })}
        />
        <button type="button" className={CONTROL} style={{ borderColor: "var(--border)" }} onClick={() => onOpenStudio("ach")}>
          ACH Matrix
        </button>
        <button
          type="button"
          className={CONTROL}
          style={{ borderColor: "var(--border)" }}
          onClick={() => onOpenStudio("evidenceVault")}
        >
          Evidence Vault
        </button>
        <button
          type="button"
          className={CONTROL}
          style={{ borderColor: "var(--border)" }}
          onClick={() => onOpenStudio("releaseReadiness")}
        >
          Release Gate
        </button>
        <button
          type="button"
          className={CONTROL}
          style={{ borderColor: "var(--border)" }}
          data-testid="ach-sens-export-json"
          disabled={!view}
          onClick={() => {
            if (!view) {
              return;
            }
            downloadAchSensitivityExport(
              formatAchSensitivityJson(view, simulation),
              achSensitivityExportFilename(caseId, "json"),
              "application/json",
            );
          }}
        >
          JSON
        </button>
        <button
          type="button"
          className={CONTROL}
          style={{ borderColor: "var(--border)" }}
          data-testid="ach-sens-export-csv"
          disabled={!view}
          onClick={() => {
            if (!view) {
              return;
            }
            downloadAchSensitivityExport(
              formatAchSensitivityCsv(view),
              achSensitivityExportFilename(caseId, "csv"),
              "text/csv",
            );
          }}
        >
          CSV
        </button>
        <button
          type="button"
          className={CONTROL}
          style={{ borderColor: "var(--border)" }}
          data-testid="ach-sens-export-md"
          disabled={!view}
          onClick={() => {
            if (!view) {
              return;
            }
            downloadAchSensitivityExport(
              formatAchSensitivityMarkdown(view, simulation),
              achSensitivityExportFilename(caseId, "md"),
              "text/markdown",
            );
          }}
        >
          Markdown
        </button>
      </header>

      {error && (
        <div className="px-4 py-2 text-[12px]" style={{ color: "var(--danger)" }} data-testid="ach-sens-error">
          {error}
        </div>
      )}
      {busy && (
        <div className="px-4 py-2 text-[12px]" style={{ color: "var(--text-muted)" }} data-testid="ach-sens-busy">
          Evaluating ACH sensitivity…
        </div>
      )}

      {view && (
        <div className="scroll-thin min-h-0 flex-1 overflow-auto p-4">
          <section
            className="mb-4 grid gap-4 rounded-[4px] border p-4 md:grid-cols-[140px_1fr]"
            style={{ borderColor: "var(--border)" }}
            data-testid="ach-sens-verdict-banner"
          >
            <svg width="120" height="120" viewBox="0 0 120 120" data-testid="ach-sens-gauge">
              <circle cx="60" cy="60" r={GAUGE_RADIUS} fill="none" stroke="var(--border)" strokeWidth="8" />
              <circle
                cx="60"
                cy="60"
                r={GAUGE_RADIUS}
                fill="none"
                stroke="var(--accent)"
                strokeWidth="8"
                strokeDasharray={gauge.circumference}
                strokeDashoffset={gauge.offset}
                transform="rotate(-90 60 60)"
              />
              <text x="60" y="64" textAnchor="middle" fontSize="18" fill="var(--text)" data-testid="ach-sens-score">
                {view.robustness_score}
              </text>
            </svg>
            <div>
              <div className="text-[20px] font-semibold" data-testid="ach-sens-verdict">
                {verdictLabel(view.fragility_verdict)}
              </div>
              <div className="mt-1 text-[12px]" style={{ color: "var(--text-muted)" }}>
                Leader {view.baseline_leader_title ?? "none"} · margin {view.lead_margin} · {view.visible_hypothesis_count}{" "}
                hypotheses · {view.visible_evidence_count} evidence
              </div>
            </div>
          </section>

          <section className="mb-4 overflow-auto rounded-[4px] border" style={{ borderColor: "var(--border)" }} data-testid="ach-sens-stress">
            <table className="w-full text-left text-[12px]">
              <thead>
                <tr>
                  <th className="px-3 py-2">Scenario</th>
                  <th className="px-3 py-2">Leader</th>
                  <th className="px-3 py-2">Margin</th>
                  <th className="px-3 py-2">Evidence</th>
                  <th className="px-3 py-2">Status</th>
                </tr>
              </thead>
              <tbody>
                {view.stress_tests.map((row) => (
                  <tr key={row.scenario_id} data-testid={`ach-sens-stress-${row.scenario_id}`}>
                    <td className="px-3 py-2">{scenarioLabel(row.scenario_id)}</td>
                    <td className="px-3 py-2">{row.leader_title ?? "none"}</td>
                    <td className="px-3 py-2">{row.lead_margin}</td>
                    <td className="px-3 py-2">{row.included_evidence_count}</td>
                    <td className="px-3 py-2">
                      {row.leader_changed ? (
                        <span data-testid={`ach-sens-flip-${row.scenario_id}`}>LEADER FLIP</span>
                      ) : (
                        "stable"
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </section>

          <section className="mb-4 overflow-auto rounded-[4px] border" style={{ borderColor: "var(--border)" }} data-testid="ach-sens-loo">
            <table className="w-full text-left text-[12px]">
              <thead>
                <tr>
                  <th className="px-3 py-2">Exclude</th>
                  <th className="px-3 py-2">Evidence</th>
                  <th className="px-3 py-2">Diagnosticity</th>
                  <th className="px-3 py-2">Impact</th>
                  <th className="px-3 py-2">New leader</th>
                </tr>
              </thead>
              <tbody>
                {leaveOneOut.map((row) => (
                  <tr key={row.evidence_id} data-testid={`ach-sens-loo-${row.evidence_id}`}>
                    <td className="px-3 py-2">
                      <input
                        type="checkbox"
                        checked={ui.excludedEvidenceIds.includes(row.evidence_id)}
                        data-testid={`ach-sens-exclude-${row.evidence_id}`}
                        onChange={() =>
                          patch({
                            excludedEvidenceIds: toggleExcludedEvidence(ui.excludedEvidenceIds, row.evidence_id),
                          })
                        }
                      />
                    </td>
                    <td className="px-3 py-2">{row.label}</td>
                    <td className="px-3 py-2">{row.diagnosticity_score}</td>
                    <td className="px-3 py-2">{row.impact_tier}</td>
                    <td className="px-3 py-2">{row.flips_leader ? row.new_leader_title ?? "flip" : "holds"}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </section>

          <section className="rounded-[4px] border p-3" style={{ borderColor: "var(--border)" }} data-testid="ach-sens-simulator">
            <div className="mb-2 text-[13px] font-semibold">What-If Scenario Simulator</div>
            <div className="mb-3 flex flex-wrap gap-3 text-[12px]">
              <label className="flex items-center gap-2">
                <input
                  type="checkbox"
                  checked={ui.excludeAi}
                  data-testid="ach-sens-exclude-ai"
                  onChange={(event) => patch({ excludeAi: event.target.checked })}
                />
                Exclude AI
              </label>
              <label>
                Min NATO reliability
                <select
                  className="ml-2 rounded-[3px] border bg-transparent px-1 py-0.5"
                  style={{ borderColor: "var(--border)" }}
                  value={ui.minNatoReliability}
                  data-testid="ach-sens-min-nato"
                  onChange={(event) => patch({ minNatoReliability: event.target.value })}
                >
                  {NATO_RELIABILITY_OPTIONS.map((option) => (
                    <option key={option || "any"} value={option}>
                      {option || "Any"}
                    </option>
                  ))}
                </select>
              </label>
            </div>
            <div className="mb-3 flex flex-wrap gap-2 text-[12px]">
              <select
                className={CONTROL}
                style={{ borderColor: "var(--border)" }}
                value={ui.overrideEvidenceId}
                data-testid="ach-sens-override-evidence"
                onChange={(event) => patch({ overrideEvidenceId: event.target.value })}
              >
                <option value="">Evidence</option>
                {leaveOneOut.map((row) => (
                  <option key={row.evidence_id} value={row.evidence_id}>
                    {row.label}
                  </option>
                ))}
              </select>
              <select
                className={CONTROL}
                style={{ borderColor: "var(--border)" }}
                value={ui.overrideHypothesisId}
                data-testid="ach-sens-override-hypothesis"
                onChange={(event) => patch({ overrideHypothesisId: event.target.value })}
              >
                <option value="">Hypothesis</option>
                {view.baseline_ranking.map((row) => (
                  <option key={row.hypothesis_id} value={row.hypothesis_id}>
                    {row.title}
                  </option>
                ))}
              </select>
              <select
                className={CONTROL}
                style={{ borderColor: "var(--border)" }}
                value={ui.overrideRating}
                data-testid="ach-sens-override-rating"
                onChange={(event) => {
                  const rating = event.target.value;
                  if (rating === "consistent" || rating === "inconsistent" || rating === "neutral") {
                    patch({ overrideRating: rating });
                  }
                }}
              >
                <option value="consistent">Consistent</option>
                <option value="inconsistent">Inconsistent</option>
                <option value="neutral">Neutral</option>
              </select>
              <button
                type="button"
                className={CONTROL}
                style={{ borderColor: "var(--border)" }}
                data-testid="ach-sens-add-override"
                onClick={() => {
                  if (!ui.overrideEvidenceId || !ui.overrideHypothesisId) {
                    return;
                  }
                  patch({
                    ratingOverrides: appendRatingOverride(ui.ratingOverrides, {
                      evidence_id: ui.overrideEvidenceId,
                      hypothesis_id: ui.overrideHypothesisId,
                      rating: ui.overrideRating,
                    }),
                  });
                }}
              >
                Add override
              </button>
              <button
                type="button"
                className={CONTROL}
                style={{ borderColor: "var(--border)" }}
                data-testid="ach-sens-run"
                onClick={() => {
                  void runSimulation();
                }}
              >
                Run simulation
              </button>
            </div>
            {ui.ratingOverrides.length > 0 && (
              <div className="mb-3 text-[12px]" data-testid="ach-sens-overrides">
                {ui.ratingOverrides.length} temporary rating override{ui.ratingOverrides.length === 1 ? "" : "s"}
              </div>
            )}
            {simulation && (
              <div data-testid="ach-sens-sim-result">
                {simulation.leader_changed && (
                  <div className="mb-2 text-[12px] font-semibold" data-testid="ach-sens-sim-flip">
                    LEADER FLIP
                  </div>
                )}
                <div className="grid gap-3 md:grid-cols-2">
                  <RankingBars title="Baseline" ranking={simulation.baseline_ranking} />
                  <RankingBars title="Simulated" ranking={simulation.simulated_ranking} />
                </div>
              </div>
            )}
          </section>
        </div>
      )}
    </div>
  );
}

function RankingBars({
  title,
  ranking,
}: {
  title: string;
  ranking: AchSensitivityView["baseline_ranking"];
}) {
  return (
    <div>
      <div className="mb-1 text-[12px] font-semibold">{title}</div>
      {ranking.map((row) => (
        <div key={row.hypothesis_id} className="mb-1 text-[12px]">
          <div>
            {row.rank}. {row.title} · inconsistency {row.inconsistency_score}
          </div>
          <div className="h-2 rounded-[2px]" style={{ background: "var(--border)" }}>
            <div
              className="h-2 rounded-[2px]"
              style={{ width: `${rankingBarWidth(row, ranking)}%`, background: "var(--accent)" }}
            />
          </div>
        </div>
      ))}
    </div>
  );
}
