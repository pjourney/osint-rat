/** Pure helpers for the Passive Playbook & Collection Orchestration Studio. */

import { entityKindLabel, triggerBlobDownload } from "../../api/client";
import type {
  Entity,
  Marking,
  PlaybookCatalogEntry,
  PlaybookPassiveSafety,
  PlaybookPlanReport,
  PlaybookPlanStep,
  PlaybookRunHistoryItem,
  PlaybookSkipReason,
  PlaybookStepSafety,
} from "../../api/types";

export type PlaybookUiState = {
  catalogSearch: string;
  targetKindFilter: string;
  selectedPlaybookId: string | null;
  selectedEntityIds: string[];
  allMatchingTargets: boolean;
  maxMarking: Marking | "";
  runHistorySearch: string;
  runHistoryStatus: string;
};

export type PlaybookPlanSummary = {
  totalStepMatches: number;
  totalStepSkips: number;
  eligibleStepCount: number;
  refusedStepCount: number;
  playbookLevelSkips: number;
};

export type PlaybookSafetyBadge = {
  label: "PASSIVE OK" | "REFUSED";
  tone: "ok" | "refused";
  detail: string | null;
};

export type PlaybookRunHistoryFilter = {
  search: string;
  status: string;
};

export type PlaybookPlanExportRow = {
  step_index: number;
  step_kind: string;
  collector_or_tool: string;
  mode: string;
  safety: string;
  matched_count: number;
  skipped_count: number;
  requires_network: boolean;
  detail: string;
};

export const PLAYBOOK_CEILING_OPTIONS: Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];

export function createInitialPlaybookUiState(
  caseMarking: Marking = "unmarked",
): PlaybookUiState {
  const maxMarking =
    caseMarking === "unmarked" || caseMarking === "tlp:red" ? "" : caseMarking;
  return {
    catalogSearch: "",
    targetKindFilter: "",
    selectedPlaybookId: null,
    selectedEntityIds: [],
    allMatchingTargets: true,
    maxMarking,
    runHistorySearch: "",
    runHistoryStatus: "",
  };
}

export function patchPlaybookUiState(
  state: PlaybookUiState,
  patch: Partial<PlaybookUiState>,
): PlaybookUiState {
  return { ...state, ...patch };
}

export function selectPlaybook(
  state: PlaybookUiState,
  playbookId: string | null,
): PlaybookUiState {
  return {
    ...state,
    selectedPlaybookId: playbookId,
    selectedEntityIds: [],
    allMatchingTargets: true,
  };
}

/** Filter catalog entries by optional target-kind pill and free-text search. */
export function filterPlaybookCatalog(
  playbooks: PlaybookCatalogEntry[],
  search: string,
  targetKindFilter: string,
): PlaybookCatalogEntry[] {
  const needle = search.trim().toLowerCase();
  const kindNeedle = targetKindFilter.trim().toLowerCase();
  return playbooks.filter((entry) => {
    if (kindNeedle && !entry.target_kinds.some((kind) => kind.toLowerCase() === kindNeedle)) {
      return false;
    }
    if (!needle) {
      return true;
    }
    const haystack = [
      entry.id,
      entry.name,
      entry.description,
      entry.origin,
      ...entry.target_kinds,
    ]
      .join(" ")
      .toLowerCase();
    return haystack.includes(needle);
  });
}

export function collectCatalogTargetKinds(
  playbooks: PlaybookCatalogEntry[],
): string[] {
  const kinds = new Set<string>();
  for (const entry of playbooks) {
    for (const kind of entry.target_kinds) {
      kinds.add(kind);
    }
  }
  return [...kinds].sort((left, right) => left.localeCompare(right));
}

export function entityKindMatchesPlaybook(
  entity: Entity,
  targetKinds: string[],
): boolean {
  if (targetKinds.length === 0) {
    return true;
  }
  const kind = entityKindLabel(entity.kind).toLowerCase();
  return targetKinds.some((target) => target.toLowerCase() === kind);
}

export function entitiesMatchingPlaybook(
  entities: Entity[],
  targetKinds: string[],
): Entity[] {
  return entities.filter((entity) => entityKindMatchesPlaybook(entity, targetKinds));
}

export function toggleEntityTargetSelection(
  selectedIds: string[],
  entityId: string,
): string[] {
  if (selectedIds.includes(entityId)) {
    return selectedIds.filter((id) => id !== entityId);
  }
  return [...selectedIds, entityId].sort((left, right) => left.localeCompare(right));
}

export function selectAllMatchingEntityTargets(
  entities: Entity[],
  targetKinds: string[],
): string[] {
  return entitiesMatchingPlaybook(entities, targetKinds)
    .map((entity) => entity.id)
    .sort((left, right) => left.localeCompare(right));
}

export function clearEntityTargetSelection(): string[] {
  return [];
}

/** Entity ids sent to the planner: omit when “all matching” with no explicit picks. */
export function resolvePlannerEntityIds(
  state: PlaybookUiState,
  entities: Entity[],
  targetKinds: string[],
): string[] | undefined {
  if (state.allMatchingTargets && state.selectedEntityIds.length === 0) {
    return undefined;
  }
  if (state.allMatchingTargets) {
    return selectAllMatchingEntityTargets(entities, targetKinds);
  }
  return [...state.selectedEntityIds].sort((left, right) => left.localeCompare(right));
}

export function summarizePlaybookPlan(plan: PlaybookPlanReport): PlaybookPlanSummary {
  let totalStepMatches = 0;
  let totalStepSkips = 0;
  let eligibleStepCount = 0;
  let refusedStepCount = 0;
  for (const step of plan.steps) {
    totalStepMatches += step.matched_entities.length;
    totalStepSkips += step.skipped.length;
    if (stepSafetyOk(step.safety)) {
      eligibleStepCount += 1;
    } else {
      refusedStepCount += 1;
    }
  }
  return {
    totalStepMatches,
    totalStepSkips,
    eligibleStepCount,
    refusedStepCount,
    playbookLevelSkips: plan.skipped_entities.length,
  };
}

export function stepEligibilityLabel(step: PlaybookPlanStep): string {
  if (!stepSafetyOk(step.safety)) {
    return step.blocked_reason?.trim() || "refused";
  }
  if (step.matched_entities.length === 0) {
    return "no matches";
  }
  return "eligible";
}

export function groupSkipReasons(
  skipped: readonly PlaybookSkipReason[],
): Array<{ reason: string; count: number }> {
  const counts = new Map<string, number>();
  for (const item of skipped) {
    counts.set(item.reason, (counts.get(item.reason) ?? 0) + 1);
  }
  return [...counts.entries()]
    .sort(([left], [right]) => left.localeCompare(right))
    .map(([reason, count]) => ({ reason, count }));
}

export function stepSafetyOk(safety: PlaybookStepSafety | string): boolean {
  return safety === "ok";
}

export function passiveSafetyBadge(
  safety: PlaybookPassiveSafety,
): PlaybookSafetyBadge {
  if (safety.ok && safety.refused_steps === 0) {
    return { label: "PASSIVE OK", tone: "ok", detail: null };
  }
  return {
    label: "REFUSED",
    tone: "refused",
    detail: safety.blocked_reason?.trim() || "passive safety check failed",
  };
}

export function catalogStepSafetyBadge(
  safety: PlaybookStepSafety | string,
  blockedReason?: string | null,
): PlaybookSafetyBadge {
  if (stepSafetyOk(safety)) {
    return { label: "PASSIVE OK", tone: "ok", detail: null };
  }
  return {
    label: "REFUSED",
    tone: "refused",
    detail: blockedReason?.trim() || "active step blocked",
  };
}

export function filterPlaybookRunHistory(
  runs: PlaybookRunHistoryItem[],
  filter: PlaybookRunHistoryFilter,
): PlaybookRunHistoryItem[] {
  const needle = filter.search.trim().toLowerCase();
  const status = filter.status.trim().toLowerCase();
  return runs.filter((run) => {
    if (status && run.status.toLowerCase() !== status) {
      return false;
    }
    if (!needle) {
      return true;
    }
    const haystack = [
      run.playbook_id,
      run.playbook_name,
      run.seed_kind,
      run.seed_value,
      run.status,
      run.summary,
      run.error ?? "",
    ]
      .join(" ")
      .toLowerCase();
    return haystack.includes(needle);
  });
}

export function collectRunHistoryStatuses(
  runs: PlaybookRunHistoryItem[],
): string[] {
  const statuses = new Set<string>();
  for (const run of runs) {
    statuses.add(run.status);
  }
  return [...statuses].sort((left, right) => left.localeCompare(right));
}

export function buildPlaybookPlanExportRows(
  plan: PlaybookPlanReport,
): PlaybookPlanExportRow[] {
  return plan.steps.map((step) => ({
    step_index: step.index,
    step_kind: step.kind,
    collector_or_tool: step.collector_or_tool ?? "",
    mode: step.mode,
    safety: step.safety,
    matched_count: step.matched_entities.length,
    skipped_count: step.skipped.length,
    requires_network: step.requires_network,
    detail: step.detail,
  }));
}

/** RFC 4180 CSV field escaping (quotes, commas, CR/LF). */
export function escapeCsvField(value: string | number | boolean): string {
  const text = String(value);
  if (/[",\r\n]/.test(text)) {
    return `"${text.replace(/"/g, '""')}"`;
  }
  return text;
}

export function formatPlaybookPlanCsv(rows: readonly PlaybookPlanExportRow[]): string {
  const headers = [
    "step_index",
    "step_kind",
    "collector_or_tool",
    "mode",
    "safety",
    "matched_count",
    "skipped_count",
    "requires_network",
    "detail",
  ];
  const lines = [headers.join(",")];
  for (const row of rows) {
    lines.push(
      [
        row.step_index,
        row.step_kind,
        row.collector_or_tool,
        row.mode,
        row.safety,
        row.matched_count,
        row.skipped_count,
        row.requires_network,
        row.detail,
      ]
        .map(escapeCsvField)
        .join(","),
    );
  }
  return `${lines.join("\r\n")}\r\n`;
}

export function formatPlaybookPlanJson(plan: PlaybookPlanReport): string {
  return `${JSON.stringify(plan, null, 2)}\n`;
}

export function playbookPlanExportFilename(
  caseId: string,
  playbookId: string,
  format: "csv" | "json",
): string {
  const safeCase =
    caseId
      .trim()
      .replace(/[^a-zA-Z0-9._-]+/g, "-")
      .replace(/^-+|-+$/g, "")
      .slice(0, 32) || "case";
  const safePlaybook =
    playbookId
      .trim()
      .replace(/[^a-zA-Z0-9._-]+/g, "-")
      .replace(/^-+|-+$/g, "")
      .slice(0, 32) || "playbook";
  return `playbook-plan-${safeCase}-${safePlaybook}.${format}`;
}

export function downloadPlaybookPlanExport(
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

export function canExecutePassivePlaybook(
  plan: PlaybookPlanReport | null,
  catalogEntry: PlaybookCatalogEntry | null,
): boolean {
  if (!plan || !catalogEntry) {
    return false;
  }
  if (!catalogEntry.executable) {
    return false;
  }
  if (!plan.zero_writeback) {
    return false;
  }
  return plan.passive_safety.ok;
}