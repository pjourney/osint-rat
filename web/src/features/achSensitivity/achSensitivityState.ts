/** Pure helpers for ACH Hypothesis Sensitivity & What-If Scenario Simulator. No network or storage. */

import { triggerBlobDownload } from "../../api/client";
import type {
  AchFragilityVerdict,
  AchLeaveOneOutRow,
  AchOverrideRating,
  AchRatingOverride,
  AchSensitivityHypothesisScore,
  AchSensitivityQuery,
  AchSensitivityView,
  AchSimulateRequest,
  AchSimulateView,
  AchStressScenarioId,
  Marking,
} from "../../api/types";

const SESSION_BY_CASE = new Map<string, AchSensitivityUiState>();

export const STRESS_SCENARIO_LABELS: Record<AchStressScenarioId, string> = {
  baseline: "Baseline",
  no_ai_evidence: "No AI",
  high_reliability_only: "High-NATO",
  nato_weighted: "NATO-Weighted",
  deception_stress: "Deception",
};

export const VERDICT_LABELS: Record<AchFragilityVerdict, string> = {
  robust: "ROBUST",
  sensitive: "SENSITIVE",
  fragile: "FRAGILE",
  insufficient_data: "INSUFFICIENT DATA",
};

export const NATO_RELIABILITY_OPTIONS = ["", "A", "B", "C", "D", "E", "F"] as const;

export type AchSensitivityUiState = {
  natoWeighted: boolean;
  query: string;
  excludeAi: boolean;
  minNatoReliability: string;
  excludedEvidenceIds: string[];
  ratingOverrides: AchRatingOverride[];
  overrideEvidenceId: string;
  overrideHypothesisId: string;
  overrideRating: AchOverrideRating;
};

export function createInitialAchSensitivityState(): AchSensitivityUiState {
  return {
    natoWeighted: false,
    query: "",
    excludeAi: false,
    minNatoReliability: "",
    excludedEvidenceIds: [],
    ratingOverrides: [],
    overrideEvidenceId: "",
    overrideHypothesisId: "",
    overrideRating: "neutral",
  };
}

export function loadAchSensitivitySession(
  caseId: string,
  fallback: AchSensitivityUiState,
): AchSensitivityUiState {
  return SESSION_BY_CASE.get(caseId) ?? fallback;
}

export function saveAchSensitivitySession(caseId: string, state: AchSensitivityUiState): void {
  SESSION_BY_CASE.set(caseId, state);
}

export function resetAchSensitivitySessions(): void {
  SESSION_BY_CASE.clear();
}

export function toAchSensitivityQuery(
  state: AchSensitivityUiState,
  options: { markingCeiling?: Marking },
): AchSensitivityQuery {
  const query: AchSensitivityQuery = {
    nato_weighted: state.natoWeighted,
  };
  if (options.markingCeiling) {
    query.marking_ceiling = options.markingCeiling;
  }
  if (state.query.trim()) {
    query.q = state.query.trim();
  }
  return query;
}

export function toAchSimulateRequest(
  state: AchSensitivityUiState,
  options: { markingCeiling?: Marking },
): AchSimulateRequest {
  const request: AchSimulateRequest = {
    nato_weighted: state.natoWeighted,
    excluded_evidence_ids: [...state.excludedEvidenceIds],
    rating_overrides: [...state.ratingOverrides],
  };
  if (options.markingCeiling) {
    request.marking_ceiling = options.markingCeiling;
  }
  if (state.excludeAi) {
    request.exclude_provenances = ["ai"];
  }
  if (state.minNatoReliability) {
    request.min_nato_reliability = state.minNatoReliability;
  }
  return request;
}

export function verdictLabel(verdict: AchFragilityVerdict): string {
  return VERDICT_LABELS[verdict];
}

export function scenarioLabel(scenarioId: AchStressScenarioId): string {
  return STRESS_SCENARIO_LABELS[scenarioId];
}

export function gaugeStrokeDash(
  score: number,
  radius: number,
): { circumference: number; offset: number } {
  const clamped = Math.min(100, Math.max(0, Number.isFinite(score) ? score : 0));
  const circumference = 2 * Math.PI * radius;
  return {
    circumference,
    offset: circumference * (1 - clamped / 100),
  };
}

export function rankingBarWidth(
  score: AchSensitivityHypothesisScore,
  ranking: readonly AchSensitivityHypothesisScore[],
): number {
  const scores = ranking.map((row) => row.inconsistency_score);
  const max = scores.reduce((current, value) => Math.max(current, value), 0);
  const min = scores.reduce((current, value) => Math.min(current, value), max);
  const span = max - min;
  if (span <= 0) {
    return 100;
  }
  const inverted = max - score.inconsistency_score;
  return Math.max(8, Math.round((inverted / span) * 100));
}

export function sortLeaveOneOut(rows: readonly AchLeaveOneOutRow[]): AchLeaveOneOutRow[] {
  const rank: Record<AchLeaveOneOutRow["impact_tier"], number> = {
    critical_flip: 0,
    high_leverage: 1,
    moderate: 2,
    non_diagnostic: 3,
  };
  return [...rows].sort((left, right) => {
    const tier = rank[left.impact_tier] - rank[right.impact_tier];
    if (tier !== 0) {
      return tier;
    }
    if (right.diagnosticity_score !== left.diagnosticity_score) {
      return right.diagnosticity_score - left.diagnosticity_score;
    }
    return left.evidence_id.localeCompare(right.evidence_id);
  });
}

export function toggleExcludedEvidence(ids: readonly string[], evidenceId: string): string[] {
  if (ids.includes(evidenceId)) {
    return ids.filter((id) => id !== evidenceId);
  }
  return [...ids, evidenceId].sort((left, right) => left.localeCompare(right));
}

export function appendRatingOverride(
  current: readonly AchRatingOverride[],
  next: AchRatingOverride,
): AchRatingOverride[] {
  const filtered = current.filter(
    (item) => !(item.evidence_id === next.evidence_id && item.hypothesis_id === next.hypothesis_id),
  );
  return [...filtered, next];
}

export function formatAchSensitivityJson(view: AchSensitivityView, simulation?: AchSimulateView | null): string {
  return `${JSON.stringify({ sensitivity: view, simulation: simulation ?? null }, null, 2)}\n`;
}

export function formatAchSensitivityCsv(view: AchSensitivityView): string {
  const certificate = [
    ["investigation_id", view.investigation_id],
    ["robustness_score", String(view.robustness_score)],
    ["fragility_verdict", view.fragility_verdict],
    ["baseline_leader", view.baseline_leader_title ?? ""],
    ["lead_margin", String(view.lead_margin)],
  ]
    .map((row) => row.map(csvEscape).join(","))
    .join("\n");
  const stressHeader = [
    "scenario_id",
    "leader_title",
    "leader_changed",
    "lead_margin",
    "included_evidence_count",
  ];
  const stressRows = view.stress_tests.map((row) =>
    [
      row.scenario_id,
      row.leader_title ?? "",
      String(row.leader_changed),
      String(row.lead_margin),
      String(row.included_evidence_count),
    ]
      .map(csvEscape)
      .join(","),
  );
  const looHeader = [
    "evidence_id",
    "label",
    "diagnosticity_score",
    "flips_leader",
    "impact_tier",
    "lead_margin_delta",
  ];
  const looRows = view.leave_one_out.map((row) =>
    [
      row.evidence_id,
      row.label,
      String(row.diagnosticity_score),
      String(row.flips_leader),
      row.impact_tier,
      String(row.lead_margin_delta),
    ]
      .map(csvEscape)
      .join(","),
  );
  return `${certificate}\n\n${[stressHeader.join(","), ...stressRows].join("\n")}\n\n${[looHeader.join(","), ...looRows].join("\n")}\n`;
}

export function formatAchSensitivityMarkdown(view: AchSensitivityView, simulation?: AchSimulateView | null): string {
  const lines = [
    `# ACH Sensitivity Analysis Report`,
    ``,
    `- Case: \`${view.investigation_id}\``,
    `- Robustness score: **${view.robustness_score}**`,
    `- Fragility verdict: **${verdictLabel(view.fragility_verdict)}**`,
    `- Baseline leader: **${view.baseline_leader_title ?? "none"}**`,
    `- Lead margin: ${view.lead_margin}`,
    `- Visible hypotheses: ${view.visible_hypothesis_count}`,
    `- Visible evidence: ${view.visible_evidence_count}`,
    ``,
    `## Stress tests`,
    ``,
  ];
  for (const row of view.stress_tests) {
    const flip = row.leader_changed ? " LEADER FLIP" : "";
    lines.push(
      `- **${scenarioLabel(row.scenario_id)}**: ${row.leader_title ?? "none"} (margin ${row.lead_margin}, evidence ${row.included_evidence_count})${flip}`,
    );
  }
  lines.push(``, `## Leave-one-out critical evidence`, ``);
  for (const row of view.leave_one_out) {
    lines.push(
      `- ${row.label} · diagnosticity ${row.diagnosticity_score} · ${row.impact_tier}${row.flips_leader ? " · flips leader" : ""}`,
    );
  }
  if (simulation) {
    lines.push(
      ``,
      `## What-if simulation`,
      ``,
      `- Leader changed: ${simulation.leader_changed ? "yes" : "no"}`,
      `- Baseline leader: ${simulation.baseline_leader?.title ?? "none"}`,
      `- Simulated leader: ${simulation.simulated_leader?.title ?? "none"}`,
      `- Margin before/after: ${simulation.lead_margin_before} → ${simulation.lead_margin_after}`,
    );
  }
  return `${lines.join("\n")}\n`;
}

export function achSensitivityExportFilename(caseId: string, format: "json" | "csv" | "md"): string {
  const safe = caseId.replace(/[^a-zA-Z0-9._-]+/g, "_");
  return `ach-sensitivity-${safe}.${format}`;
}

export function downloadAchSensitivityExport(content: string, filename: string, contentType: string): void {
  triggerBlobDownload({
    blob: new Blob([content], { type: contentType }),
    filename,
    contentType,
  });
}

function csvEscape(value: string): string {
  if (/[",\n]/.test(value)) {
    return `"${value.replace(/"/g, '""')}"`;
  }
  return value;
}
