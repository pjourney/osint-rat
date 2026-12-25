/** Pure split-pane workbench state. URL query params only — never localStorage. */

import type { AppView } from "../../api/types";

export const MIN_SPLIT_RATIO = 25;
export const MAX_SPLIT_RATIO = 75;
export const DEFAULT_SPLIT_RATIO = 52;
export const RESET_SPLIT_RATIO = 50;
export const DEFAULT_SECONDARY_VIEW: AppView = "ontology";

export type SplitPaneId = "primary" | "secondary";

export type SplitWorkbenchState = {
  splitEnabled: boolean;
  primaryView: AppView;
  secondaryView: AppView;
  splitRatio: number;
  activePane: SplitPaneId;
  syncSelection: boolean;
  primaryEntityId: string | null;
  secondaryEntityId: string | null;
};

export type WorkbenchLayoutPreset = {
  id: string;
  label: string;
  description: string;
  primary_view: string;
  secondary_view: string;
  default_split_ratio: number;
  recommended: boolean;
  reason: string;
};

export type WorkbenchCaseSignals = {
  entities: number;
  links: number;
  geo_entities: number;
  timeline_events: number;
  hypotheses: number;
  pending_proposals: number;
  watchlist_alerts: number;
  resolution_candidates: number;
};

export type WorkbenchLayoutsView = {
  case_id: string;
  case_name: string;
  effective_marking: string;
  max_marking?: string | null;
  as_of?: string | null;
  known_at?: string | null;
  presets: WorkbenchLayoutPreset[];
  case_signals: WorkbenchCaseSignals;
  passive_only: boolean;
  zero_writeback: boolean;
  tlp_enforced: boolean;
};

export const APP_VIEWS: readonly AppView[] = [
  "workspace",
  "mission",
  "portfolio",
  "ontology",
  "timeline",
  "graph",
  "map",
  "triad",
  "ach",
  "oql",
  "queryBuilder",
  "intel",
  "dossier",
  "briefing",
  "notebook",
  "lineage",
  "dossier360",
  "pathfinding",
  "compare",
  "temporalReplay",
  "health",
  "bulkTriage",
  "relationships",
  "evidenceVault",
  "assertionConflicts",
  "releaseReadiness",
  "caseCompare",
  "achSensitivity",
  "egoNetwork",
  "temporalAnomalies",
  "identifierCorrelation",
  "blindspotAnalysis",
  "blueprints",
  "auditChain",
  "snapshots",
  "playbooks",
  "governance",
  "proposals",
  "resolution",
  "audit",
  "stix",
  "cases",
  "views",
  "collectors",
];

export const VIEW_LABELS: Record<AppView, string> = {
  workspace: "Workspace",
  mission: "Mission Control",
  portfolio: "Portfolio",
  ontology: "Object Explorer",
  timeline: "Timeline",
  graph: "Graph",
  map: "Geo Map",
  triad: "Triad",
  ach: "ACH Studio",
  oql: "OQL Studio",
  queryBuilder: "Query Builder",
  intel: "Intel",
  dossier: "Dossier",
  briefing: "Briefing",
  notebook: "Notebook",
  lineage: "Lineage",
  dossier360: "Dossier 360",
  pathfinding: "Pathfinder",
  compare: "Compare",
  temporalReplay: "Replay",
  health: "Health",
  bulkTriage: "Bulk Triage",
  relationships: "Relationships",
  evidenceVault: "Evidence Vault",
  assertionConflicts: "Assertions",
  releaseReadiness: "Release Gate",
  caseCompare: "Case Diff",
  achSensitivity: "ACH Sim",
  egoNetwork: "Ego Net",
  temporalAnomalies: "Anomalies",
  identifierCorrelation: "Identifiers",
  blindspotAnalysis: "Blind Spots",
  blueprints: "Blueprints",
  auditChain: "Audit Chain",
  snapshots: "Snapshot Δ",
  playbooks: "Playbooks",
  governance: "Governance",
  proposals: "AI Review",
  resolution: "Resolution",
  audit: "Audit",
  stix: "STIX Studio",
  cases: "Cases & Archives",
  views: "Saved Views",
  collectors: "Collectors",
};

export const FALLBACK_LAYOUT_PRESETS: WorkbenchLayoutPreset[] = [
  {
    id: "graph-explorer",
    label: "Graph + Object Explorer",
    description: "Link analysis beside the selected object's properties, history, and evidence.",
    primary_view: "graph",
    secondary_view: "ontology",
    default_split_ratio: 55,
    recommended: false,
    reason: "Default analytical split",
  },
  {
    id: "graph-timeline",
    label: "Graph + Unified Timeline",
    description: "Graph canvas synchronized with the multi-track case timeline.",
    primary_view: "graph",
    secondary_view: "timeline",
    default_split_ratio: 55,
    recommended: false,
    reason: "Default analytical split",
  },
  {
    id: "geo-pol",
    label: "Geo Map + Pattern of Life",
    description: "Mapped entities beside cadence, quiet-gap, and co-occurrence analysis.",
    primary_view: "map",
    secondary_view: "intel",
    default_split_ratio: 55,
    recommended: false,
    reason: "Default analytical split",
  },
  {
    id: "oql-graph",
    label: "OQL Studio + Graph Canvas",
    description: "Typed ontology queries with live graph highlighting.",
    primary_view: "oql",
    secondary_view: "graph",
    default_split_ratio: 55,
    recommended: false,
    reason: "Default analytical split",
  },
  {
    id: "ach-evidence",
    label: "ACH Matrix + Evidence Ingestion",
    description: "Competing hypotheses beside structured evidence ingest.",
    primary_view: "ach",
    secondary_view: "governance",
    default_split_ratio: 55,
    recommended: false,
    reason: "Default analytical split",
  },
  {
    id: "triage-proposals",
    label: "Watchlist Alerts + AI Review Queue",
    description: "Open watchlist alerts beside the pending AI proposal queue.",
    primary_view: "governance",
    secondary_view: "proposals",
    default_split_ratio: 55,
    recommended: false,
    reason: "Default analytical split",
  },
  {
    id: "resolution-merges",
    label: "Entity Resolution + Merge Ledger",
    description: "Duplicate candidates beside the reversible merge ledger.",
    primary_view: "resolution",
    secondary_view: "governance",
    default_split_ratio: 55,
    recommended: false,
    reason: "Default analytical split",
  },
];

export function isAppView(value: string | null | undefined): value is AppView {
  return APP_VIEWS.includes(value as AppView);
}

export function clampSplitRatio(value: number): number {
  if (!Number.isFinite(value)) {
    return DEFAULT_SPLIT_RATIO;
  }
  return Math.min(MAX_SPLIT_RATIO, Math.max(MIN_SPLIT_RATIO, Math.round(value)));
}

export function createInitialSplitState(
  primaryView: AppView = "workspace",
): SplitWorkbenchState {
  return {
    splitEnabled: false,
    primaryView,
    secondaryView: DEFAULT_SECONDARY_VIEW,
    splitRatio: DEFAULT_SPLIT_RATIO,
    activePane: "primary",
    syncSelection: true,
    primaryEntityId: null,
    secondaryEntityId: null,
  };
}

export function defaultSecondaryView(primaryView: AppView): AppView {
  return primaryView === "ontology" ? "graph" : DEFAULT_SECONDARY_VIEW;
}

export function toggleSplit(state: SplitWorkbenchState): SplitWorkbenchState {
  if (state.splitEnabled) {
    return closeSplit(state);
  }
  return {
    ...state,
    splitEnabled: true,
    secondaryView: defaultSecondaryView(state.primaryView),
    activePane: "secondary",
  };
}

export function closeSplit(state: SplitWorkbenchState): SplitWorkbenchState {
  return {
    ...state,
    splitEnabled: false,
    activePane: "primary",
    secondaryEntityId: state.syncSelection ? state.primaryEntityId : state.secondaryEntityId,
  };
}

export function swapPanes(state: SplitWorkbenchState): SplitWorkbenchState {
  if (!state.splitEnabled) {
    return state;
  }
  return {
    ...state,
    primaryView: state.secondaryView,
    secondaryView: state.primaryView,
    splitRatio: clampSplitRatio(100 - state.splitRatio),
    primaryEntityId: state.secondaryEntityId,
    secondaryEntityId: state.primaryEntityId,
    activePane: state.activePane === "primary" ? "secondary" : "primary",
  };
}

export function promoteSecondary(state: SplitWorkbenchState): SplitWorkbenchState {
  if (!state.splitEnabled) {
    return state;
  }
  return {
    ...state,
    primaryView: state.secondaryView,
    primaryEntityId: state.secondaryEntityId,
    splitEnabled: false,
    activePane: "primary",
  };
}

export function applyLayoutPreset(
  state: SplitWorkbenchState,
  preset: WorkbenchLayoutPreset,
): SplitWorkbenchState {
  const primaryView = isAppView(preset.primary_view) ? preset.primary_view : state.primaryView;
  const secondaryView = isAppView(preset.secondary_view)
    ? preset.secondary_view
    : defaultSecondaryView(primaryView);
  return {
    ...state,
    splitEnabled: true,
    primaryView,
    secondaryView,
    splitRatio: clampSplitRatio(preset.default_split_ratio),
    activePane: "primary",
  };
}

export function setPrimaryView(state: SplitWorkbenchState, view: AppView): SplitWorkbenchState {
  return { ...state, primaryView: view, activePane: "primary" };
}

export function setSecondaryView(state: SplitWorkbenchState, view: AppView): SplitWorkbenchState {
  return {
    ...state,
    splitEnabled: true,
    secondaryView: view,
    activePane: "secondary",
  };
}

export function setSplitRatio(state: SplitWorkbenchState, ratio: number): SplitWorkbenchState {
  return { ...state, splitRatio: clampSplitRatio(ratio) };
}

export function resetSplitRatio(state: SplitWorkbenchState): SplitWorkbenchState {
  return { ...state, splitRatio: RESET_SPLIT_RATIO };
}

export function setActivePane(
  state: SplitWorkbenchState,
  pane: SplitPaneId,
): SplitWorkbenchState {
  if (!state.splitEnabled && pane === "secondary") {
    return { ...state, activePane: "primary" };
  }
  return { ...state, activePane: pane };
}

export function setSyncSelection(
  state: SplitWorkbenchState,
  syncSelection: boolean,
): SplitWorkbenchState {
  if (syncSelection) {
    const shared = state.primaryEntityId ?? state.secondaryEntityId;
    return {
      ...state,
      syncSelection: true,
      primaryEntityId: shared,
      secondaryEntityId: shared,
    };
  }
  return { ...state, syncSelection: false };
}

export function navigateFocusedPane(
  state: SplitWorkbenchState,
  view: AppView,
): SplitWorkbenchState {
  if (state.splitEnabled && state.activePane === "secondary") {
    return setSecondaryView(state, view);
  }
  return setPrimaryView(state, view);
}

export function selectEntityInPane(
  state: SplitWorkbenchState,
  pane: SplitPaneId,
  entityId: string | null,
): SplitWorkbenchState {
  if (state.syncSelection || !state.splitEnabled) {
    return {
      ...state,
      primaryEntityId: entityId,
      secondaryEntityId: entityId,
      activePane: pane,
    };
  }
  if (pane === "secondary") {
    return { ...state, secondaryEntityId: entityId, activePane: "secondary" };
  }
  return { ...state, primaryEntityId: entityId, activePane: "primary" };
}

export function selectedEntityForPane(
  state: SplitWorkbenchState,
  pane: SplitPaneId,
): string | null {
  if (state.syncSelection || !state.splitEnabled || pane === "primary") {
    return state.primaryEntityId;
  }
  return state.secondaryEntityId;
}

export function activeSelectedEntityId(state: SplitWorkbenchState): string | null {
  return selectedEntityForPane(state, state.activePane);
}

export function recommendedPreset(
  presets: readonly WorkbenchLayoutPreset[],
): WorkbenchLayoutPreset | null {
  return presets.find((preset) => preset.recommended) ?? presets[0] ?? null;
}

export function parseWorkbenchSearch(search: string): Partial<SplitWorkbenchState> {
  const params = new URLSearchParams(search.startsWith("?") ? search.slice(1) : search);
  const next: Partial<SplitWorkbenchState> = {};
  const view = params.get("view");
  if (isAppView(view)) {
    next.primaryView = view;
  }
  const split = params.get("split");
  if (split && split !== "0" && split !== "false") {
    next.splitEnabled = true;
    next.secondaryView = isAppView(split) ? split : DEFAULT_SECONDARY_VIEW;
  }
  const ratio = params.get("ratio");
  if (ratio !== null && ratio.trim() !== "") {
    next.splitRatio = clampSplitRatio(Number(ratio));
  }
  const entity = params.get("entity");
  if (entity && entity.trim() !== "") {
    next.primaryEntityId = entity;
    next.secondaryEntityId = entity;
  }
  return next;
}

export function applyParsedWorkbenchSearch(
  state: SplitWorkbenchState,
  parsed: Partial<SplitWorkbenchState>,
): SplitWorkbenchState {
  return {
    ...state,
    ...parsed,
    splitRatio: clampSplitRatio(parsed.splitRatio ?? state.splitRatio),
  };
}

export function serializeWorkbenchSearch(
  state: SplitWorkbenchState,
  extras: { caseId?: string | null } = {},
): string {
  const params = new URLSearchParams();
  if (extras.caseId) {
    params.set("case", extras.caseId);
  }
  params.set("view", state.primaryView);
  if (state.splitEnabled) {
    params.set("split", state.secondaryView);
    params.set("ratio", String(state.splitRatio));
  }
  const entity = activeSelectedEntityId(state);
  if (entity) {
    params.set("entity", entity);
  }
  const encoded = params.toString();
  return encoded ? `?${encoded}` : "";
}

export function writeWorkbenchSearch(
  state: SplitWorkbenchState,
  extras: { caseId?: string | null } = {},
): void {
  if (typeof window === "undefined") {
    return;
  }
  const next = serializeWorkbenchSearch(state, extras);
  const url = `${window.location.pathname}${next}${window.location.hash}`;
  window.history.replaceState(window.history.state, "", url);
}
