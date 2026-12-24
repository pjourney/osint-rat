/** Pure helpers for Case Executive Readiness & Release Gate Studio. No network or storage. */

import { triggerBlobDownload } from "../../api/client";
import type {
  AppView,
  Marking,
  ReleaseGateResult,
  ReleaseGateStatus,
  ReleaseReadinessQuery,
  ReleaseReadinessView,
  ReleaseVerdict,
} from "../../api/types";

export const RELEASE_CEILINGS: readonly Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];

const MARKING_RANK: Record<Marking, number> = {
  unmarked: 0,
  "tlp:clear": 1,
  "tlp:green": 2,
  "tlp:amber": 3,
  "tlp:amber+strict": 4,
  "tlp:red": 5,
};

const SESSION_BY_CASE = new Map<string, ReleaseReadinessUiState>();

export const GATE_FILTERS: ReadonlyArray<ReleaseGateStatus | "all"> = [
  "all",
  "block",
  "warn",
  "pass",
];

export const VERDICT_LABELS: Record<ReleaseVerdict, string> = {
  ready: "READY",
  ready_with_warnings: "READY WITH WARNINGS",
  blocked: "BLOCKED",
};

export type ReleaseReadinessUiState = {
  asOf: string;
  knownAt: string;
  releaseCeiling: Marking;
  strict: boolean;
  gateFilter: ReleaseGateStatus | "all";
  expandedGateId: string | null;
};

export function callerReleaseCeiling(marking: Marking | undefined): Marking {
  if (!marking || marking === "unmarked") {
    return "tlp:clear";
  }
  return marking;
}

export function markingExceeds(candidate: Marking, ceiling: Marking): boolean {
  return MARKING_RANK[candidate] > MARKING_RANK[ceiling];
}

export function allowedReleaseCeilings(callerCeiling: Marking): Marking[] {
  const ceiling = callerReleaseCeiling(callerCeiling);
  return RELEASE_CEILINGS.filter((item) => !markingExceeds(item, ceiling));
}

export function clampReleaseCeiling(requested: Marking, callerCeiling: Marking): Marking {
  const allowed = allowedReleaseCeilings(callerCeiling);
  if (allowed.includes(requested)) {
    return requested;
  }
  return allowed[allowed.length - 1] ?? "tlp:clear";
}

export function createInitialReleaseReadinessState(
  asOf = "",
  knownAt = "",
  releaseCeiling: Marking = "tlp:amber",
  callerCeiling: Marking = releaseCeiling,
): ReleaseReadinessUiState {
  return {
    asOf,
    knownAt,
    releaseCeiling: clampReleaseCeiling(releaseCeiling, callerCeiling),
    strict: false,
    gateFilter: "all",
    expandedGateId: null,
  };
}

export function loadReleaseReadinessSession(
  caseId: string,
  fallback: ReleaseReadinessUiState,
  callerCeiling: Marking,
): ReleaseReadinessUiState {
  const stored = SESSION_BY_CASE.get(caseId);
  if (!stored) {
    return {
      ...fallback,
      releaseCeiling: clampReleaseCeiling(fallback.releaseCeiling, callerCeiling),
    };
  }
  return {
    ...stored,
    asOf: fallback.asOf,
    knownAt: fallback.knownAt,
    releaseCeiling: clampReleaseCeiling(stored.releaseCeiling, callerCeiling),
  };
}

export function saveReleaseReadinessSession(caseId: string, state: ReleaseReadinessUiState): void {
  SESSION_BY_CASE.set(caseId, state);
}

export function resetReleaseReadinessSessions(): void {
  SESSION_BY_CASE.clear();
}

export function toReleaseReadinessQuery(
  state: ReleaseReadinessUiState,
  options: { markingCeiling?: Marking },
): ReleaseReadinessQuery {
  const query: ReleaseReadinessQuery = {
    release_ceiling: state.releaseCeiling,
    strict: state.strict,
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
  return query;
}

export function filterReleaseGates(
  gates: readonly ReleaseGateResult[],
  filter: ReleaseGateStatus | "all",
): ReleaseGateResult[] {
  if (filter === "all") {
    return [...gates];
  }
  return gates.filter((gate) => gate.status === filter);
}

export function verdictLabel(verdict: ReleaseVerdict): string {
  return VERDICT_LABELS[verdict];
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

export function recommendedStudioView(studio: string): AppView {
  switch (studio) {
    case "auditChain":
    case "assertionConflicts":
    case "proposals":
    case "evidenceVault":
    case "health":
    case "ach":
    case "governance":
    case "lineage":
    case "resolution":
      return studio;
    case "custody":
      return "governance";
    default:
      return "governance";
  }
}

export function formatReleaseReadinessJson(view: ReleaseReadinessView): string {
  return `${JSON.stringify(view, null, 2)}\n`;
}

export function formatReleaseReadinessCsv(view: ReleaseReadinessView): string {
  const certificate = [
    ["investigation_id", view.investigation_id],
    ["release_ceiling", view.release_ceiling],
    ["verdict", view.verdict],
    ["readiness_score", String(view.readiness_score)],
    ["audit_chain_head_hash", view.audit_chain_head_hash],
    ["audit_entry_count", String(view.audit_entry_count)],
    ["strict", String(view.strict)],
  ]
    .map((row) => row.map(csvEscape).join(","))
    .join("\n");
  const header = [
    "gate_id",
    "title",
    "category",
    "status",
    "score_weight",
    "earned_points",
    "affected_count",
    "metric_label",
    "remediation_studio",
    "summary",
  ];
  const rows = view.gates.map((gate) =>
    [
      gate.gate_id,
      gate.title,
      gate.category,
      gate.status,
      String(gate.score_weight),
      String(gate.earned_points),
      String(gate.affected_count),
      gate.metric_label,
      gate.remediation_studio,
      gate.summary,
    ]
      .map(csvEscape)
      .join(","),
  );
  return `${certificate}\n\n${[header.join(","), ...rows].join("\n")}\n`;
}

export function formatReleaseReadinessMarkdown(view: ReleaseReadinessView): string {
  const preview = view.redaction_preview;
  const lines = [
    `# Pre-Release Readiness Certificate`,
    ``,
    `- Case: \`${view.investigation_id}\``,
    `- Target ceiling: **${view.release_ceiling}**`,
    `- Verdict: **${verdictLabel(view.verdict)}**`,
    `- Readiness score: **${view.readiness_score}**`,
    `- Audit head hash: \`${view.audit_chain_head_hash || "none"}\``,
    `- Audit entries: ${view.audit_entry_count}`,
    `- Strict mode: ${view.strict ? "on" : "off"}`,
    `- Gates: ${view.gate_counts.passed} passed, ${view.gate_counts.warned} warned, ${view.gate_counts.blocked} blocked`,
    ``,
    `## Redaction impact`,
    ``,
    `- Entities: ${preview.entities.included} included / ${preview.entities.redacted} redacted`,
    `- Relationships: ${preview.relationships.included} included / ${preview.relationships.redacted} redacted`,
    `- Evidence: ${preview.evidence.included} included / ${preview.evidence.redacted} redacted`,
    `- Assertions: ${preview.assertions.included} included / ${preview.assertions.redacted} redacted`,
    `- Redaction rate: ${preview.redaction_rate_pct}%`,
    ``,
    `## Gates`,
    ``,
  ];
  for (const gate of view.gates) {
    lines.push(
      `- **${gate.status}** / ${gate.gate_id}: ${gate.title} — ${gate.summary} (${gate.earned_points}/${gate.score_weight})`,
    );
  }
  return `${lines.join("\n")}\n`;
}

export function releaseReadinessExportFilename(
  caseId: string,
  format: "json" | "csv" | "md",
): string {
  const safe = caseId.replace(/[^a-zA-Z0-9._-]+/g, "_");
  return `release-readiness-${safe}.${format}`;
}

export function downloadReleaseReadinessExport(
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
