/** Pure helpers for Ontology Health Studio. No network or storage. */

import { triggerBlobDownload } from "../../api/client";
import type {
  HealthCategory,
  HealthFinding,
  HealthSeverity,
  HealthStudioQuery,
  Marking,
  OntologyHealthView,
} from "../../api/types";

export const MIN_STALE_DAYS = 1;
export const MAX_STALE_DAYS = 3650;
export const DEFAULT_STALE_DAYS = 90;

export const HEALTH_CATEGORIES: readonly HealthCategory[] = [
  "provenance",
  "corroboration",
  "conflicts",
  "topology",
  "freshness",
  "hypotheses",
  "nato_grading",
];

export const HEALTH_SEVERITIES: readonly HealthSeverity[] = [
  "critical",
  "high",
  "medium",
  "low",
];

export const CATEGORY_LABELS: Record<HealthCategory, string> = {
  provenance: "Provenance",
  corroboration: "Corroboration",
  conflicts: "Conflicts",
  topology: "Topology",
  freshness: "Freshness",
  hypotheses: "Hypotheses",
  nato_grading: "NATO grading",
};

export type HealthUiState = {
  asOf: string;
  knownAt: string;
  staleDays: number;
  severity: HealthSeverity | "";
  category: HealthCategory | "";
  search: string;
};

export function createInitialHealthState(asOf = "", knownAt = ""): HealthUiState {
  return {
    asOf,
    knownAt,
    staleDays: DEFAULT_STALE_DAYS,
    severity: "",
    category: "",
    search: "",
  };
}

export function clampStaleDays(value: number): number {
  if (!Number.isFinite(value)) {
    return DEFAULT_STALE_DAYS;
  }
  return Math.min(MAX_STALE_DAYS, Math.max(MIN_STALE_DAYS, Math.round(value)));
}

export function toHealthStudioQuery(
  state: HealthUiState,
  options: { markingCeiling?: Marking },
): HealthStudioQuery {
  const query: HealthStudioQuery = {
    stale_days: clampStaleDays(state.staleDays),
  };
  if (options.markingCeiling) {
    query.marking_ceiling = options.markingCeiling;
  }
  if (state.asOf.trim()) {
    query.as_of = state.asOf.trim();
  }
  if (state.knownAt.trim()) {
    query.known_at = state.knownAt.trim();
  }
  if (state.severity) {
    query.severity = state.severity;
  }
  if (state.category) {
    query.category = state.category;
  }
  return query;
}

export function filterHealthFindings(
  findings: readonly HealthFinding[],
  state: Pick<HealthUiState, "severity" | "category" | "search">,
): HealthFinding[] {
  const needle = state.search.trim().toLowerCase();
  return findings.filter((finding) => {
    if (state.severity && finding.severity !== state.severity) {
      return false;
    }
    if (state.category && finding.category !== state.category) {
      return false;
    }
    if (!needle) {
      return true;
    }
    const haystack = [
      finding.title,
      finding.summary,
      finding.subject_label,
      finding.category,
      finding.severity,
      finding.remediation_hint,
    ]
      .join(" ")
      .toLowerCase();
    return haystack.includes(needle);
  });
}

export function formatPercent(ratio: number): string {
  if (!Number.isFinite(ratio)) {
    return "0%";
  }
  return `${Math.round(ratio * 100)}%`;
}

export function gaugeStrokeDash(score: number, radius: number): { circumference: number; offset: number } {
  const clamped = Math.min(100, Math.max(0, Number.isFinite(score) ? score : 0));
  const circumference = 2 * Math.PI * radius;
  return {
    circumference,
    offset: circumference * (1 - clamped / 100),
  };
}

export function formatHealthJson(view: OntologyHealthView): string {
  return `${JSON.stringify(view, null, 2)}\n`;
}

export function formatHealthCsv(view: OntologyHealthView): string {
  const header = [
    "id",
    "severity",
    "category",
    "title",
    "subject_kind",
    "subject_id",
    "subject_label",
    "provenance",
    "recommended_studio",
    "remediation_hint",
  ];
  const rows = view.scorecard.findings.map((finding) =>
    [
      finding.id,
      finding.severity,
      finding.category,
      finding.title,
      finding.subject_kind,
      finding.subject_id,
      finding.subject_label,
      finding.provenance_badge,
      finding.recommended_studio,
      finding.remediation_hint,
    ]
      .map(csvEscape)
      .join(","),
  );
  return `${[header.join(","), ...rows].join("\n")}\n`;
}

export function formatHealthMarkdown(view: OntologyHealthView): string {
  const counts = view.scorecard.counts;
  const lines = [
    `# Ontology health scorecard`,
    ``,
    `- Overall: **${view.scorecard.overall_score}** (${view.scorecard.grade})`,
    `- Findings: ${counts.total_findings} (critical ${counts.critical}, high ${counts.high}, medium ${counts.medium}, low ${counts.low})`,
    `- Visible entities: ${counts.visible_entities}`,
    `- Corroborated entities: ${formatPercent(counts.corroborated_entity_ratio)}`,
    `- NATO-graded evidence: ${formatPercent(counts.nato_graded_evidence_ratio)}`,
    `- AI-only entities: ${formatPercent(counts.ai_only_entity_ratio)}`,
    ``,
    `## Dimensions`,
    ``,
  ];
  for (const dimension of view.dimensions) {
    lines.push(
      `- ${CATEGORY_LABELS[dimension.category]}: ${dimension.score} (${dimension.status}, ${dimension.finding_count} findings)`,
    );
  }
  lines.push(``, `## Findings`, ``);
  for (const finding of view.scorecard.findings) {
    lines.push(
      `- **${finding.severity}** / ${finding.category}: ${finding.title} — ${finding.summary}`,
    );
  }
  return `${lines.join("\n")}\n`;
}

export function healthExportFilename(caseId: string, format: "json" | "csv" | "md"): string {
  const safe = caseId.replace(/[^a-zA-Z0-9._-]+/g, "_");
  return `health-${safe}.${format}`;
}

export function downloadHealthExport(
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

export function recommendedStudioView(
  studio: HealthFinding["recommended_studio"],
): "dossier360" | "lineage" | "resolution" | "ach" | "ontology" | "graph" {
  if (studio === "evidence") {
    return "ontology";
  }
  return studio;
}

function csvEscape(value: string): string {
  if (/[",\n]/.test(value)) {
    return `"${value.replace(/"/g, '""')}"`;
  }
  return value;
}
