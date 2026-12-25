/** Pure helpers for Adversarial Red-Team Coverage & Blind-Spot Analysis Studio. No network or storage. */

import { triggerBlobDownload } from "../../api/client";
import type {
  BlindSpotCategory,
  BlindSpotFinding,
  BlindSpotProvenanceMix,
  BlindSpotSeverity,
  BlindSpotStudioQuery,
  BlindSpotStudioView,
  BlindSpotTargetStudio,
  CollectorCoverageCell,
  Marking,
} from "../../api/types";

export const MIN_STALE_DAYS = 1;
export const MAX_STALE_DAYS = 3650;
export const DEFAULT_STALE_DAYS = 90;
export const DEFAULT_BLINDSPOT_LIMIT = 100;

export const BLINDSPOT_CATEGORIES: readonly BlindSpotCategory[] = [
  "single_source",
  "ai_reliance",
  "collector_gap",
  "temporal_gap",
  "graph_isolation",
  "hypothesis_gap",
];

export const BLINDSPOT_SEVERITIES: readonly BlindSpotSeverity[] = [
  "critical",
  "high",
  "medium",
  "low",
];

export const CATEGORY_LABELS: Record<BlindSpotCategory, string> = {
  single_source: "Single source",
  ai_reliance: "AI reliance",
  collector_gap: "Collector gap",
  temporal_gap: "Temporal gap",
  graph_isolation: "Graph isolation",
  hypothesis_gap: "Hypothesis gap",
};

export const TARGET_STUDIO_LABELS: Record<BlindSpotTargetStudio, string> = {
  playbooks: "Playbooks",
  collectors: "Collectors",
  ach: "ACH Studio",
  evidenceVault: "Evidence Vault",
  assertionConflicts: "Assertions",
  dossier360: "Dossier 360",
  releaseReadiness: "Release Gate",
};

export type BlindSpotStudioTab = "backlog" | "matrix";

export type BlindSpotUiState = {
  tab: BlindSpotStudioTab;
  staleDays: number;
  severityFilter: BlindSpotSeverity | "all";
  categoryFilter: BlindSpotCategory | "all";
  markingCeiling: Marking | "";
  selectedFindingId: string | null;
};

export function createInitialBlindSpotState(
  markingCeiling: Marking | "" = "",
): BlindSpotUiState {
  return {
    tab: "backlog",
    staleDays: DEFAULT_STALE_DAYS,
    severityFilter: "all",
    categoryFilter: "all",
    markingCeiling,
    selectedFindingId: null,
  };
}

export function patchBlindSpotState(
  current: BlindSpotUiState,
  partial: Partial<BlindSpotUiState>,
): BlindSpotUiState {
  return { ...current, ...partial };
}

export function clampStaleDays(value: number): number {
  if (!Number.isFinite(value)) {
    return DEFAULT_STALE_DAYS;
  }
  return Math.min(MAX_STALE_DAYS, Math.max(MIN_STALE_DAYS, Math.round(value)));
}

export function toBlindSpotStudioQuery(
  state: BlindSpotUiState,
  extras: { asOf?: string; knownAt?: string; markingCeiling?: Marking } = {},
): BlindSpotStudioQuery {
  const query: BlindSpotStudioQuery = {
    stale_days: clampStaleDays(state.staleDays),
    limit: DEFAULT_BLINDSPOT_LIMIT,
  };
  if (state.categoryFilter !== "all") {
    query.categories = state.categoryFilter;
  }
  if (state.severityFilter !== "all") {
    query.severities = state.severityFilter;
  }
  if (extras.asOf) {
    query.as_of = extras.asOf;
  }
  if (extras.knownAt) {
    query.known_at = extras.knownAt;
  }
  const ceiling = state.markingCeiling || extras.markingCeiling;
  if (ceiling) {
    query.marking_ceiling = ceiling;
  }
  return query;
}

const SEVERITY_RANK: Record<BlindSpotSeverity, number> = {
  critical: 0,
  high: 1,
  medium: 2,
  low: 3,
};

export function sortBlindSpots(findings: readonly BlindSpotFinding[]): BlindSpotFinding[] {
  return [...findings].sort((left, right) => {
    const severity = SEVERITY_RANK[left.severity] - SEVERITY_RANK[right.severity];
    if (severity !== 0) {
      return severity;
    }
    if (right.score !== left.score) {
      return right.score - left.score;
    }
    return left.finding_id.localeCompare(right.finding_id);
  });
}

export function filterBlindSpots(
  findings: readonly BlindSpotFinding[],
  state: Pick<BlindSpotUiState, "severityFilter" | "categoryFilter">,
): BlindSpotFinding[] {
  return sortBlindSpots(findings).filter((finding) => {
    if (state.severityFilter !== "all" && finding.severity !== state.severityFilter) {
      return false;
    }
    if (state.categoryFilter !== "all" && finding.category !== state.categoryFilter) {
      return false;
    }
    return true;
  });
}

export function sortCollectorMatrix(
  cells: readonly CollectorCoverageCell[],
): CollectorCoverageCell[] {
  return [...cells].sort((left, right) => {
    const kind = left.entity_kind.localeCompare(right.entity_kind);
    if (kind !== 0) {
      return kind;
    }
    return left.collector.localeCompare(right.collector);
  });
}

export function provenanceBadges(mix: BlindSpotProvenanceMix): string[] {
  const badges: string[] = [];
  if (mix.collected > 0) {
    badges.push("COL");
  }
  if (mix.external > 0) {
    badges.push("EXT");
  }
  if (mix.analyst > 0 || mix.analytical > 0) {
    badges.push("ANL");
  }
  if (mix.agent > 0) {
    badges.push("AI");
  }
  return badges;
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

export function formatBlindSpotJson(view: BlindSpotStudioView): string {
  return `${JSON.stringify(view, null, 2)}\n`;
}

export function formatBlindSpotCsv(view: BlindSpotStudioView): string {
  const header = [
    "finding_id",
    "category",
    "severity",
    "score",
    "title",
    "target_studio",
    "entity_ids",
    "evidence_ids",
  ];
  const rows = sortBlindSpots(view.blind_spots).map((finding) =>
    [
      finding.finding_id,
      finding.category,
      finding.severity,
      String(finding.score),
      finding.title,
      finding.target_studio,
      finding.entity_ids.join("|"),
      finding.evidence_ids.join("|"),
    ]
      .map(csvEscape)
      .join(","),
  );
  return `${header.join(",")}\n${rows.join("\n")}\n`;
}

export function formatBlindSpotMarkdown(view: BlindSpotStudioView): string {
  const lines = [
    `# Red-Team Blind-Spot Debrief — ${view.case_name}`,
    "",
    `- Resilience score: ${view.resilience_score}`,
    `- Posture: ${view.posture}`,
    `- Critical: ${view.findings_by_severity.critical}`,
    `- High: ${view.findings_by_severity.high}`,
    `- Medium: ${view.findings_by_severity.medium}`,
    `- Low: ${view.findings_by_severity.low}`,
    "",
    "| Severity | Category | Score | Title | Pivot |",
    "| --- | --- | --- | --- | --- |",
  ];
  for (const finding of sortBlindSpots(view.blind_spots)) {
    lines.push(
      `| ${finding.severity} | ${finding.category} | ${finding.score} | ${finding.title} | ${finding.target_studio} |`,
    );
  }
  lines.push("", "## Collector coverage", "");
  lines.push("| Entity kind | Collector | Eligible | Covered | Coverage % |");
  lines.push("| --- | --- | --- | --- | --- |");
  for (const cell of sortCollectorMatrix(view.collector_matrix)) {
    lines.push(
      `| ${cell.entity_kind} | ${cell.collector} | ${cell.eligible_entities} | ${cell.covered_entities} | ${cell.coverage_pct} |`,
    );
  }
  lines.push("");
  return `${lines.join("\n")}\n`;
}

export function blindSpotExportFilename(caseId: string, format: "json" | "csv" | "md"): string {
  const safe = caseId.replace(/[^a-zA-Z0-9._-]+/g, "_");
  return `blindspot-analysis-${safe}.${format}`;
}

export function downloadBlindSpotExport(
  content: string,
  filename: string,
  contentType: string,
): void {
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
