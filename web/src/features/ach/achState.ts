/** Pure deterministic helpers for the ACH Matrix & NATO Admiralty Corroboration Studio. */

import type {
  AchEvidenceRow,
  AchHypothesisRow,
  AchMatrix,
  CorroborationClaim,
  CorroborationReport,
  CorroborationStatus,
  EvidenceStance,
  EvidenceWeight,
  Finding,
  Hypothesis,
  HypothesisEvidence,
  Marking,
  Source,
} from "../../api/types";

export const ACH_CEILING_OPTIONS: Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];

export const RELIABILITY_CODES = ["A", "B", "C", "D", "E", "F"] as const;
export const CREDIBILITY_CODES = ["1", "2", "3", "4", "5", "6"] as const;

export type ReliabilityCode = (typeof RELIABILITY_CODES)[number];
export type CredibilityCode = (typeof CREDIBILITY_CODES)[number];

export type AchStudioPanel = "matrix" | "admiralty";

export type ClaimBucket = "corroborated" | "contested" | "single_source";

export type AchStudioState = {
  maxMarking: Marking | "";
  diagnosticOnly: boolean;
  panel: AchStudioPanel;
  admiraltyReliability: ReliabilityCode | null;
  admiraltyCredibility: CredibilityCode | null;
  claimBucket: ClaimBucket | "all";
  showCreateForm: boolean;
};

export type RankedHypothesis = {
  hypothesisId: string;
  seq: number;
  title: string;
  status: Hypothesis["status"];
  supportsCount: number;
  refutesCount: number;
  neutralCount: number;
  inconsistencyScore: number;
  supportScore: number;
  rank: number;
};

export type DiagnosticEvidence = {
  evidenceKind: HypothesisEvidence["evidence_kind"];
  evidenceId: string;
  diagnostic: boolean;
  diagnosticityScore: number;
  cells: Array<{
    hypothesisId: string;
    stance: EvidenceStance;
    weight: EvidenceWeight;
  }>;
};

export type AdmiraltyCellKey = `${ReliabilityCode}${CredibilityCode}`;

export type AdmiraltyHeatCell = {
  reliability: ReliabilityCode;
  credibility: CredibilityCode;
  code: AdmiraltyCellKey;
  count: number;
  sourceIds: string[];
};

export type AdmiraltyGrid = {
  cells: AdmiraltyHeatCell[];
  gradedSources: number;
  ungradedSources: number;
};

export type ClaimListItem = {
  claim: CorroborationClaim;
  bucket: ClaimBucket;
  label: string;
};

export type AchTelemetry = {
  activeHypotheses: number;
  diagnosticEvidence: number;
  leadingHypothesisTitle: string | null;
  leadingInconsistency: number | null;
  corroboratedClaims: number;
  singleSourceClaims: number;
  contestedClaims: number;
  activeCeiling: Marking | "none";
};

export function createInitialAchState(
  caseMarking: Marking = "unmarked",
): AchStudioState {
  const maxMarking =
    caseMarking === "unmarked" || caseMarking === "tlp:red" ? "" : caseMarking;
  return {
    maxMarking,
    diagnosticOnly: false,
    panel: "matrix",
    admiraltyReliability: null,
    admiraltyCredibility: null,
    claimBucket: "all",
    showCreateForm: false,
  };
}

export function patchAchState(
  state: AchStudioState,
  patch: Partial<AchStudioState>,
): AchStudioState {
  return { ...state, ...patch };
}

export function weightScore(weight: EvidenceWeight): number {
  switch (weight) {
    case "low":
      return 1;
    case "high":
      return 3;
    default:
      return 2;
  }
}

/**
 * Heuer ACH ranking: fewest weighted inconsistencies lead, then highest support,
 * then ascending seq, then ascending id.
 */
export function rankHypothesesByInconsistency(
  hypotheses: readonly Hypothesis[],
  evidence: readonly HypothesisEvidence[],
): RankedHypothesis[] {
  const rows: RankedHypothesis[] = hypotheses.map((hypothesis) => {
    const links = evidence.filter(
      (link) => link.hypothesis_id === hypothesis.id,
    );
    let supportsCount = 0;
    let refutesCount = 0;
    let neutralCount = 0;
    let inconsistencyScore = 0;
    let supportScore = 0;
    for (const link of links) {
      if (link.stance === "supports") {
        supportsCount += 1;
        supportScore += weightScore(link.weight);
      } else if (link.stance === "refutes") {
        refutesCount += 1;
        inconsistencyScore += weightScore(link.weight);
      } else {
        neutralCount += 1;
      }
    }
    return {
      hypothesisId: hypothesis.id,
      seq: hypothesis.seq,
      title: hypothesis.title,
      status: hypothesis.status,
      supportsCount,
      refutesCount,
      neutralCount,
      inconsistencyScore,
      supportScore,
      rank: 0,
    };
  });
  rows.sort((left, right) => {
    if (left.inconsistencyScore !== right.inconsistencyScore) {
      return left.inconsistencyScore - right.inconsistencyScore;
    }
    if (left.supportScore !== right.supportScore) {
      return right.supportScore - left.supportScore;
    }
    if (left.seq !== right.seq) {
      return left.seq - right.seq;
    }
    return left.hypothesisId.localeCompare(right.hypothesisId);
  });
  return rows.map((row, index) => ({ ...row, rank: index + 1 }));
}

/**
 * Evidence diagnosticity: rows that both support and refute across hypotheses
 * differentiate competitors. Score = support_weight × refute_weight.
 */
export function computeEvidenceDiagnosticity(
  evidence: readonly HypothesisEvidence[],
): DiagnosticEvidence[] {
  const byEvidence = new Map<string, HypothesisEvidence[]>();
  for (const link of evidence) {
    const key = `${link.evidence_kind}:${link.evidence_id}`;
    const bucket = byEvidence.get(key);
    if (bucket) {
      bucket.push(link);
    } else {
      byEvidence.set(key, [link]);
    }
  }
  const rows: DiagnosticEvidence[] = [];
  for (const links of byEvidence.values()) {
    const first = links[0];
    if (!first) {
      continue;
    }
    let supportWeight = 0;
    let refuteWeight = 0;
    let sawSupport = false;
    let sawRefute = false;
    const cells = links.map((link) => {
      if (link.stance === "supports") {
        sawSupport = true;
        supportWeight += weightScore(link.weight);
      } else if (link.stance === "refutes") {
        sawRefute = true;
        refuteWeight += weightScore(link.weight);
      }
      return {
        hypothesisId: link.hypothesis_id,
        stance: link.stance,
        weight: link.weight,
      };
    });
    const diagnostic = sawSupport && sawRefute;
    rows.push({
      evidenceKind: first.evidence_kind,
      evidenceId: first.evidence_id,
      diagnostic,
      diagnosticityScore: diagnostic ? supportWeight * refuteWeight : 0,
      cells,
    });
  }
  rows.sort((left, right) => {
    if (left.diagnosticityScore !== right.diagnosticityScore) {
      return right.diagnosticityScore - left.diagnosticityScore;
    }
    if (left.evidenceKind !== right.evidenceKind) {
      return left.evidenceKind.localeCompare(right.evidenceKind);
    }
    return left.evidenceId.localeCompare(right.evidenceId);
  });
  return rows;
}

export function filterDiagnosticEvidenceRows(
  rows: readonly AchEvidenceRow[],
  diagnosticOnly: boolean,
): AchEvidenceRow[] {
  if (!diagnosticOnly) {
    return [...rows];
  }
  return rows.filter((row) => row.diagnostic);
}

export function parseAdmiraltyCode(
  raw: string | null | undefined,
): { reliability: ReliabilityCode; credibility: CredibilityCode } | null {
  if (!raw) {
    return null;
  }
  const trimmed = raw.trim().toUpperCase();
  if (trimmed.length !== 2) {
    return null;
  }
  const reliability = trimmed[0] as ReliabilityCode;
  const credibility = trimmed[1] as CredibilityCode;
  if (!RELIABILITY_CODES.includes(reliability)) {
    return null;
  }
  if (!CREDIBILITY_CODES.includes(credibility)) {
    return null;
  }
  return { reliability, credibility };
}

export function buildAdmiraltyGrid(
  sources: readonly Source[],
  findings: readonly Finding[] = [],
): AdmiraltyGrid {
  const counts = new Map<AdmiraltyCellKey, { count: number; sourceIds: string[] }>();
  for (const reliability of RELIABILITY_CODES) {
    for (const credibility of CREDIBILITY_CODES) {
      const code = `${reliability}${credibility}` as AdmiraltyCellKey;
      counts.set(code, { count: 0, sourceIds: [] });
    }
  }
  let gradedSources = 0;
  let ungradedSources = 0;
  const consider = (
    id: string,
    admiralty: string | null | undefined,
  ): void => {
    const parsed = parseAdmiraltyCode(admiralty);
    if (!parsed) {
      ungradedSources += 1;
      return;
    }
    gradedSources += 1;
    const code = `${parsed.reliability}${parsed.credibility}` as AdmiraltyCellKey;
    const cell = counts.get(code);
    if (!cell) {
      return;
    }
    cell.count += 1;
    cell.sourceIds.push(id);
  };
  for (const source of sources) {
    consider(source.id, source.admiralty);
  }
  for (const finding of findings) {
    consider(finding.id, finding.admiralty);
  }
  const cells: AdmiraltyHeatCell[] = [];
  for (const reliability of RELIABILITY_CODES) {
    for (const credibility of CREDIBILITY_CODES) {
      const code = `${reliability}${credibility}` as AdmiraltyCellKey;
      const cell = counts.get(code) ?? { count: 0, sourceIds: [] };
      cells.push({
        reliability,
        credibility,
        code,
        count: cell.count,
        sourceIds: [...cell.sourceIds].sort((left, right) =>
          left.localeCompare(right),
        ),
      });
    }
  }
  return { cells, gradedSources, ungradedSources };
}

export function filterSourcesByAdmiraltyCell(
  sources: readonly Source[],
  findings: readonly Finding[],
  reliability: ReliabilityCode | null,
  credibility: CredibilityCode | null,
): { sources: Source[]; findings: Finding[] } {
  if (!reliability || !credibility) {
    return { sources: [...sources], findings: [...findings] };
  }
  const code = `${reliability}${credibility}`;
  return {
    sources: sources.filter((source) => {
      const parsed = parseAdmiraltyCode(source.admiralty);
      return parsed !== null && `${parsed.reliability}${parsed.credibility}` === code;
    }),
    findings: findings.filter((finding) => {
      const parsed = parseAdmiraltyCode(finding.admiralty);
      return parsed !== null && `${parsed.reliability}${parsed.credibility}` === code;
    }),
  };
}

export function claimBucketFor(status: CorroborationStatus): ClaimBucket {
  if (status === "corroborated") {
    return "corroborated";
  }
  if (status === "single_origin_echo") {
    return "single_source";
  }
  return "contested";
}

export function bucketCorroborationClaims(
  report: CorroborationReport | null,
): ClaimListItem[] {
  if (!report) {
    return [];
  }
  const items: ClaimListItem[] = report.claims.map((claim) => {
    const bucket =
      claim.circular_warnings.length > 0 && claim.status !== "corroborated"
        ? "contested"
        : claimBucketFor(claim.status);
    return {
      claim,
      bucket,
      label: claim.claim_key,
    };
  });
  items.sort((left, right) => {
    const bucketOrder = (bucket: ClaimBucket): number => {
      if (bucket === "corroborated") {
        return 0;
      }
      if (bucket === "contested") {
        return 1;
      }
      return 2;
    };
    const byBucket = bucketOrder(left.bucket) - bucketOrder(right.bucket);
    if (byBucket !== 0) {
      return byBucket;
    }
    return left.label.localeCompare(right.label);
  });
  return items;
}

export function filterClaimItems(
  items: readonly ClaimListItem[],
  bucket: ClaimBucket | "all",
): ClaimListItem[] {
  if (bucket === "all") {
    return [...items];
  }
  return items.filter((item) => item.bucket === bucket);
}

export function leadingHypothesis(
  matrix: AchMatrix | null,
): AchHypothesisRow | null {
  if (!matrix || matrix.hypotheses.length === 0) {
    return null;
  }
  return matrix.hypotheses[0] ?? null;
}

export function computeAchTelemetry(input: {
  matrix: AchMatrix | null;
  corroboration: CorroborationReport | null;
  maxMarking: Marking | "";
}): AchTelemetry {
  const lead = leadingHypothesis(input.matrix);
  const claims = input.corroboration?.claims ?? [];
  let contestedClaims = 0;
  let singleSourceClaims = 0;
  for (const claim of claims) {
    if (claim.circular_warnings.length > 0 && claim.status !== "corroborated") {
      contestedClaims += 1;
      continue;
    }
    if (claim.status === "corroborated") {
      continue;
    }
    if (claim.status === "single_origin_echo" || claim.status === "uncorroborated") {
      singleSourceClaims += 1;
    }
  }
  return {
    activeHypotheses: input.matrix?.hypotheses.length ?? 0,
    diagnosticEvidence:
      input.matrix?.evidence.filter((row) => row.diagnostic).length ?? 0,
    leadingHypothesisTitle: lead?.title ?? null,
    leadingInconsistency: lead?.inconsistency_score ?? null,
    corroboratedClaims: input.corroboration?.corroborated ?? 0,
    singleSourceClaims,
    contestedClaims,
    activeCeiling: input.maxMarking === "" ? "none" : input.maxMarking,
  };
}

export function stanceDisplayLabel(stance: EvidenceStance | null | undefined): string {
  switch (stance) {
    case "supports":
      return "Consistent";
    case "refutes":
      return "Inconsistent";
    case "neutral":
      return "Neutral";
    default:
      return "N/A";
  }
}

export function heatIntensity(count: number, maxCount: number): number {
  if (count <= 0 || maxCount <= 0) {
    return 0;
  }
  return Math.min(1, count / maxCount);
}

export function maxAdmiraltyCellCount(grid: AdmiraltyGrid): number {
  let max = 0;
  for (const cell of grid.cells) {
    if (cell.count > max) {
      max = cell.count;
    }
  }
  return max;
}

export function activeHypothesesOnly(
  hypotheses: readonly Hypothesis[],
): Hypothesis[] {
  return hypotheses.filter((hypothesis) => hypothesis.status !== "archived");
}
