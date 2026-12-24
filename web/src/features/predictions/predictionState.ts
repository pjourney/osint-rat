/** Pure helpers for the Link Prediction & Hypothesis Discovery Studio. */

import type { LinkPredictionReport, Marking, PredictedLink } from "../../api/types";

export type ScoreTier = "Strong" | "Moderate" | "Exploratory";

export type PredictLimitOption = 10 | 20 | 50 | 100;

export type MinCommonOption = 1 | 2 | 3 | 5;

export type PredictionUiState = {
  entityId: string;
  tier: ScoreTier | "all";
  kindPair: string;
  minCommon: MinCommonOption;
  limit: PredictLimitOption;
  maxMarking: Marking;
  search: string;
  selectedLeadKey: string | null;
};

export type RankedPrediction = {
  lead: PredictedLink;
  key: string;
  tier: ScoreTier;
  compositeScore: number;
  scorePercent: number;
  kindPair: string;
};

export type PredictionTelemetry = {
  totalCandidates: number;
  strongLeads: number;
  averageSharedNeighbors: number;
  activeCeiling: Marking;
};

export type AchHypothesisDraft = {
  title: string;
  statement: string;
  notes: string;
};

export const SCORE_TIER_OPTIONS: Array<{ value: ScoreTier | "all"; label: string }> = [
  { value: "all", label: "All tiers" },
  { value: "Strong", label: "Strong" },
  { value: "Moderate", label: "Moderate" },
  { value: "Exploratory", label: "Exploratory" },
];

export const PREDICT_LIMIT_OPTIONS: Array<{ value: PredictLimitOption; label: string }> = [
  { value: 10, label: "10" },
  { value: 20, label: "20" },
  { value: 50, label: "50" },
  { value: 100, label: "100" },
];

export const MIN_COMMON_OPTIONS: Array<{ value: MinCommonOption; label: string }> = [
  { value: 1, label: "1+" },
  { value: 2, label: "2+" },
  { value: 3, label: "3+" },
  { value: 5, label: "5+" },
];

export const MARKING_CEILING_OPTIONS: Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];

const TIER_RANK: Record<ScoreTier, number> = {
  Strong: 0,
  Moderate: 1,
  Exploratory: 2,
};

/** Strong when AA ≥ 1.5 or ≥3 shared neighbors; Moderate when AA ≥ 0.5 or ≥2; else Exploratory. */
export function classifyScoreTier(lead: PredictedLink): ScoreTier {
  const aa = Number.isFinite(lead.adamic_adar) ? lead.adamic_adar : 0;
  const common = Number.isFinite(lead.common_neighbors) ? lead.common_neighbors : 0;
  if (aa >= 1.5 || common >= 3) {
    return "Strong";
  }
  if (aa >= 0.5 || common >= 2) {
    return "Moderate";
  }
  return "Exploratory";
}

/**
 * Deterministic composite in [0, 1]: weighted blend of Adamic–Adar (normalized),
 * Jaccard, common-neighbor share, and log-scaled preferential attachment.
 */
export function computeCompositeScore(lead: PredictedLink): number {
  const aa = Math.max(0, Number.isFinite(lead.adamic_adar) ? lead.adamic_adar : 0);
  const jaccard = clamp01(Number.isFinite(lead.jaccard) ? lead.jaccard : 0);
  const common = Math.max(0, Number.isFinite(lead.common_neighbors) ? lead.common_neighbors : 0);
  const preferential = Math.max(
    0,
    Number.isFinite(lead.preferential_attachment) ? lead.preferential_attachment : 0,
  );
  const aaNorm = 1 - Math.exp(-aa);
  const commonNorm = 1 - Math.exp(-common / 3);
  const preferentialNorm = 1 - Math.exp(-Math.log1p(preferential) / 4);
  const composite = 0.4 * aaNorm + 0.25 * jaccard + 0.2 * commonNorm + 0.15 * preferentialNorm;
  return clamp01(composite);
}

export function predictionLeadKey(lead: PredictedLink): string {
  return `${lead.from_id}:${lead.to_id}`;
}

export function kindPairLabel(fromKind: string, toKind: string): string {
  if (fromKind <= toKind) {
    return `${fromKind} ↔ ${toKind}`;
  }
  return `${toKind} ↔ ${fromKind}`;
}

export function createInitialPredictionUiState(
  maxMarking: Marking = "tlp:clear",
): PredictionUiState {
  const ceiling = maxMarking === "unmarked" ? "tlp:clear" : maxMarking;
  return {
    entityId: "",
    tier: "all",
    kindPair: "",
    minCommon: 1,
    limit: 20,
    maxMarking: ceiling,
    search: "",
    selectedLeadKey: null,
  };
}

export function setPredictionEntityId(
  state: PredictionUiState,
  entityId: string,
): PredictionUiState {
  return { ...state, entityId, selectedLeadKey: null };
}

export function setPredictionTier(
  state: PredictionUiState,
  tier: ScoreTier | "all",
): PredictionUiState {
  return { ...state, tier, selectedLeadKey: null };
}

export function setPredictionKindPair(
  state: PredictionUiState,
  kindPair: string,
): PredictionUiState {
  return { ...state, kindPair, selectedLeadKey: null };
}

export function setPredictionMinCommon(
  state: PredictionUiState,
  minCommon: MinCommonOption,
): PredictionUiState {
  return { ...state, minCommon, selectedLeadKey: null };
}

export function setPredictionLimit(
  state: PredictionUiState,
  limit: PredictLimitOption,
): PredictionUiState {
  return { ...state, limit, selectedLeadKey: null };
}

export function setPredictionMaxMarking(
  state: PredictionUiState,
  maxMarking: Marking,
): PredictionUiState {
  return { ...state, maxMarking, selectedLeadKey: null };
}

export function setPredictionSearch(state: PredictionUiState, search: string): PredictionUiState {
  return { ...state, search, selectedLeadKey: null };
}

export function selectPredictionLead(
  state: PredictionUiState,
  leadKey: string | null,
): PredictionUiState {
  if (state.selectedLeadKey === leadKey) {
    return { ...state, selectedLeadKey: null };
  }
  return { ...state, selectedLeadKey: leadKey };
}

export function collectKindPairs(predictions: PredictedLink[]): string[] {
  const pairs = new Set<string>();
  for (const lead of predictions) {
    pairs.add(kindPairLabel(lead.from_kind, lead.to_kind));
  }
  return [...pairs].sort((left, right) => {
    if (left < right) {
      return -1;
    }
    if (left > right) {
      return 1;
    }
    return 0;
  });
}

/**
 * Rank/filter candidates: Strong→Moderate→Exploratory, then composite desc,
 * then Adamic–Adar desc, then canonical pair key ascending.
 */
export function rankAndFilterPredictions(
  report: LinkPredictionReport | null,
  state: PredictionUiState,
): RankedPrediction[] {
  if (!report) {
    return [];
  }
  const search = state.search.trim().toLowerCase();
  const ranked: RankedPrediction[] = [];
  for (const lead of report.predictions) {
    if (lead.common_neighbors < state.minCommon) {
      continue;
    }
    const tier = classifyScoreTier(lead);
    if (state.tier !== "all" && tier !== state.tier) {
      continue;
    }
    const kindPair = kindPairLabel(lead.from_kind, lead.to_kind);
    if (state.kindPair && kindPair !== state.kindPair) {
      continue;
    }
    if (search && !matchesSearch(lead, search)) {
      continue;
    }
    const compositeScore = computeCompositeScore(lead);
    ranked.push({
      lead,
      key: predictionLeadKey(lead),
      tier,
      compositeScore,
      scorePercent: Math.round(compositeScore * 100),
      kindPair,
    });
  }
  ranked.sort((left, right) => {
    const tierDelta = TIER_RANK[left.tier] - TIER_RANK[right.tier];
    if (tierDelta !== 0) {
      return tierDelta;
    }
    if (right.compositeScore !== left.compositeScore) {
      return right.compositeScore - left.compositeScore;
    }
    if (right.lead.adamic_adar !== left.lead.adamic_adar) {
      return right.lead.adamic_adar - left.lead.adamic_adar;
    }
    if (left.key < right.key) {
      return -1;
    }
    if (left.key > right.key) {
      return 1;
    }
    return 0;
  });
  return ranked;
}

export function computePredictionTelemetry(
  ranked: RankedPrediction[],
  maxMarking: Marking,
): PredictionTelemetry {
  const totalCandidates = ranked.length;
  let strongLeads = 0;
  let sharedSum = 0;
  for (const item of ranked) {
    if (item.tier === "Strong") {
      strongLeads += 1;
    }
    sharedSum += item.lead.common_neighbors;
  }
  const averageSharedNeighbors =
    totalCandidates === 0 ? 0 : Math.round((sharedSum / totalCandidates) * 100) / 100;
  return {
    totalCandidates,
    strongLeads,
    averageSharedNeighbors,
    activeCeiling: maxMarking,
  };
}

/**
 * Build an ACH hypothesis draft from a predicted link. Cites exact shared-neighbor
 * labels and deterministic ANL scores — never fabricates facts beyond the lead.
 */
export function buildAchHypothesisDraft(lead: PredictedLink): AchHypothesisDraft {
  const left = lead.from_label.trim() || lead.from_id.slice(0, 8);
  const right = lead.to_label.trim() || lead.to_id.slice(0, 8);
  const neighborLabels =
    lead.shared_neighbor_labels.length > 0
      ? lead.shared_neighbor_labels.join(", ")
      : "(none listed)";
  const title = `Missing link: ${left} ↔ ${right}`;
  const statement = [
    `Hypothesis: ${left} (${lead.from_kind}) is linked to ${right} (${lead.to_kind}).`,
    `Structural evidence (ANL, analytical lead only): ${lead.common_neighbors} shared neighbor(s) — ${neighborLabels}.`,
    `Scores: Adamic–Adar=${formatScore(lead.adamic_adar)}, Jaccard=${formatScore(lead.jaccard)}, Preferential Attachment=${formatScore(lead.preferential_attachment)}.`,
    "This draft does not create a relationship; an analyst must confirm or refute.",
  ].join(" ");
  const notes = [
    lead.rationale.trim(),
    "Provenance: ANL · never auto-link · never writes store.",
  ]
    .filter((line) => line.length > 0)
    .join("\n");
  return { title, statement, notes };
}

export function highlightEntityIdsForLead(lead: PredictedLink): string[] {
  const ids = [lead.from_id, lead.to_id, ...lead.shared_neighbor_ids];
  const seen = new Set<string>();
  const ordered: string[] = [];
  for (const id of ids) {
    if (seen.has(id)) {
      continue;
    }
    seen.add(id);
    ordered.push(id);
  }
  return ordered;
}

export function tierTone(tier: ScoreTier): string {
  switch (tier) {
    case "Strong":
      return "var(--ok)";
    case "Moderate":
      return "var(--warn)";
    case "Exploratory":
      return "var(--text-muted)";
  }
}

function matchesSearch(lead: PredictedLink, search: string): boolean {
  const haystack = [
    lead.from_label,
    lead.to_label,
    lead.from_kind,
    lead.to_kind,
    lead.rationale,
    ...lead.shared_neighbor_labels,
  ]
    .join(" ")
    .toLowerCase();
  return haystack.includes(search);
}

function clamp01(value: number): number {
  if (!Number.isFinite(value)) {
    return 0;
  }
  if (value < 0) {
    return 0;
  }
  if (value > 1) {
    return 1;
  }
  return value;
}

function formatScore(value: number): string {
  if (!Number.isFinite(value)) {
    return "0";
  }
  return value.toFixed(3);
}
