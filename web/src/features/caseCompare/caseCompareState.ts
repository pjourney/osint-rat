/** Pure helpers for Cross-Case Investigation Diff & Overlap Comparison Studio. */

import { triggerBlobDownload } from "../../api/client";
import type {
  CaseCompareMatchMode,
  CaseCompareQuery,
  CaseCompareView,
  InvestigationSummary,
  Marking,
} from "../../api/types";

export const CASE_COMPARE_MATCH_MODES: readonly CaseCompareMatchMode[] = [
  "exact",
  "normalized",
  "identifier",
];

export const CASE_COMPARE_TABS = [
  "matched",
  "left_only",
  "right_only",
  "shared_evidence",
] as const;

export type CaseCompareTab = (typeof CASE_COMPARE_TABS)[number];

export const CASE_COMPARE_TAB_LABELS: Record<CaseCompareTab, string> = {
  matched: "Matched & Divergent",
  left_only: "Left-Only Exclusive",
  right_only: "Right-Only Exclusive",
  shared_evidence: "Shared Evidence",
};

export const DEFAULT_CASE_COMPARE_LIMIT = 100;

const MARKING_RANK: Record<Marking, number> = {
  unmarked: 0,
  "tlp:clear": 1,
  "tlp:green": 2,
  "tlp:amber": 3,
  "tlp:amber+strict": 4,
  "tlp:red": 5,
};

export type CaseCompareUiState = {
  otherCaseId: string;
  matchMode: CaseCompareMatchMode;
  entityKind: string;
  query: string;
  tab: CaseCompareTab;
  expandedPairKey: string | null;
};

export function createInitialCaseCompareState(otherCaseId = ""): CaseCompareUiState {
  return {
    otherCaseId,
    matchMode: "normalized",
    entityKind: "",
    query: "",
    tab: "matched",
    expandedPairKey: null,
  };
}

export function patchCaseCompareState(
  current: CaseCompareUiState,
  partial: Partial<CaseCompareUiState>,
): CaseCompareUiState {
  return { ...current, ...partial };
}

export function callerCompareCeiling(marking: Marking | undefined): Marking {
  if (!marking || marking === "unmarked") {
    return "tlp:clear";
  }
  return marking;
}

export function markingExceeds(candidate: Marking, ceiling: Marking): boolean {
  return MARKING_RANK[candidate] > MARKING_RANK[ceiling];
}

export function visibleCompareTargets(
  cases: InvestigationSummary[],
  activeCaseId: string,
  ceiling: Marking,
): InvestigationSummary[] {
  return cases
    .filter((row) => row.investigation.id !== activeCaseId)
    .filter((row) => !markingExceeds(row.investigation.marking, ceiling))
    .slice()
    .sort((left, right) => {
      const byName = left.investigation.name.localeCompare(right.investigation.name);
      if (byName !== 0) {
        return byName;
      }
      return left.investigation.id.localeCompare(right.investigation.id);
    });
}

export function defaultOtherCaseId(targets: InvestigationSummary[]): string {
  return targets[0]?.investigation.id ?? "";
}

export function toCaseCompareQuery(
  state: CaseCompareUiState,
  options: { markingCeiling?: Marking },
): CaseCompareQuery {
  const query: CaseCompareQuery = {
    match_mode: state.matchMode,
    limit: DEFAULT_CASE_COMPARE_LIMIT,
  };
  if (options.markingCeiling) {
    query.marking_ceiling = options.markingCeiling;
  }
  if (state.entityKind.trim()) {
    query.entity_kind = state.entityKind.trim();
  }
  if (state.query.trim()) {
    query.q = state.query.trim();
  }
  return query;
}

export function pairKey(leftId: string, rightId: string): string {
  return `${leftId}:${rightId}`;
}

export function jaccardBarWidth(pct: number): string {
  const clamped = Math.max(0, Math.min(100, pct));
  return `${clamped}%`;
}

export function formatCaseCompareJson(view: CaseCompareView): string {
  return `${JSON.stringify(view, null, 2)}\n`;
}

export function formatCaseCompareCsv(view: CaseCompareView): string {
  const header = [
    "section",
    "match_reason",
    "kind",
    "left_id",
    "right_id",
    "left_label",
    "right_label",
    "divergent",
    "attribute_conflicts",
  ];
  const rows: string[][] = [];
  for (const pair of view.matched) {
    rows.push([
      "matched",
      pair.match_reason,
      pair.left.kind,
      pair.left.id,
      pair.right.id,
      pair.left.label,
      pair.right.label,
      pair.divergent ? "true" : "false",
      String(pair.attribute_diffs.filter((diff) => diff.diff_kind === "conflict").length),
    ]);
  }
  for (const row of view.left_only) {
    rows.push([
      "left_only",
      "",
      row.entity.kind,
      row.entity.id,
      "",
      row.entity.label,
      "",
      "",
      "",
    ]);
  }
  for (const row of view.right_only) {
    rows.push([
      "right_only",
      "",
      row.entity.kind,
      "",
      row.entity.id,
      "",
      row.entity.label,
      "",
      "",
    ]);
  }
  for (const row of view.shared_evidence) {
    rows.push([
      "shared_evidence",
      row.match_kind,
      "",
      row.left_id,
      row.right_id,
      row.left_title,
      row.right_title,
      "",
      "",
    ]);
  }
  return `${[header, ...rows].map((cols) => cols.map(csvEscape).join(",")).join("\n")}\n`;
}

export function formatCaseCompareMarkdown(view: CaseCompareView): string {
  const lines = [
    `# Cross-Case Comparison Report`,
    ``,
    `- Left: **${view.left_investigation_name}** (\`${view.left_investigation_id}\`)`,
    `- Right: **${view.right_investigation_name}** (\`${view.right_investigation_id}\`)`,
    `- Match mode: \`${view.match_mode}\``,
    `- Entity Jaccard: **${view.kpis.entity_jaccard_pct}%**`,
    `- Evidence Jaccard: **${view.kpis.evidence_jaccard_pct}%**`,
    `- Shared entities: ${view.kpis.shared_entity_count}`,
    `- Divergent entities: ${view.kpis.divergent_entity_count}`,
    `- Attribute conflicts: ${view.kpis.total_attribute_conflicts}`,
    `- Shared evidence: ${view.kpis.shared_evidence_count}`,
    ``,
    `## Kind overlap`,
    ``,
  ];
  if (view.kpis.kind_breakdown.length === 0) {
    lines.push(`- none`);
  } else {
    for (const row of view.kpis.kind_breakdown) {
      lines.push(
        `- ${row.kind}: shared ${row.shared}, left-only ${row.left_only}, right-only ${row.right_only}`,
      );
    }
  }
  lines.push(``, `## Matched & divergent`, ``);
  if (view.matched.length === 0) {
    lines.push(`- none`);
  } else {
    for (const pair of view.matched) {
      lines.push(
        `- ${pair.left.label} ↔ ${pair.right.label} (${pair.match_reason}${pair.divergent ? ", divergent" : ""})`,
      );
    }
  }
  lines.push(``, `## Left-only exclusive`, ``);
  if (view.left_only.length === 0) {
    lines.push(`- none`);
  } else {
    for (const row of view.left_only) {
      lines.push(`- ${row.entity.label} (${row.entity.kind})`);
    }
  }
  lines.push(``, `## Right-only exclusive`, ``);
  if (view.right_only.length === 0) {
    lines.push(`- none`);
  } else {
    for (const row of view.right_only) {
      lines.push(`- ${row.entity.label} (${row.entity.kind})`);
    }
  }
  lines.push(``, `## Shared evidence`, ``);
  if (view.shared_evidence.length === 0) {
    lines.push(`- none`);
  } else {
    for (const row of view.shared_evidence) {
      lines.push(`- ${row.left_title} ↔ ${row.right_title} (${row.match_kind}: ${row.match_key})`);
    }
  }
  return `${lines.join("\n")}\n`;
}

export function caseCompareExportFilename(
  leftId: string,
  rightId: string,
  format: "json" | "csv" | "md",
): string {
  const safe = (value: string) => value.replace(/[^a-zA-Z0-9._-]+/g, "_");
  return `case-compare-${safe(leftId)}-${safe(rightId)}.${format}`;
}

export function downloadCaseCompareExport(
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
