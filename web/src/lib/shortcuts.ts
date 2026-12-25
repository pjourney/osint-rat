import type { AppView } from "../api/types";

/** Deterministic wait window for `g` + second-key navigation chords. */
export const CHORD_TIMEOUT_MS = 1200;

/** Navigation chords: press `g`, then the second key within {@link CHORD_TIMEOUT_MS}. */
export const NAV_CHORDS: Readonly<Record<string, AppView>> = {
  o: "workspace",
  c: "mission",
  u: "portfolio",
  t: "triad",
  g: "graph",
  m: "map",
  l: "timeline",
  e: "ontology",
  a: "ach",
  q: "oql",
  j: "queryBuilder",
  i: "intel",
  p: "proposals",
  r: "resolution",
  s: "snapshots",
  k: "playbooks",
  n: "collectors",
  d: "dossier",
  b: "briefing",
  h: "notebook",
  y: "lineage",
  v: "governance",
  x: "stix",
  f: "cases",
  w: "views",
  z: "dossier360",
  "1": "pathfinding",
  "2": "blueprints",
  "3": "auditChain",
  "4": "compare",
  "5": "temporalReplay",
  "6": "health",
  "7": "bulkTriage",
  "8": "relationships",
  "9": "evidenceVault",
  "0": "assertionConflicts",
  "-": "releaseReadiness",
  "=": "caseCompare",
  "[": "achSensitivity",
  "]": "egoNetwork",
  ";": "temporalAnomalies",
  "'": "identifierCorrelation",
  ".": "blindspotAnalysis",
};

export type ChordPrefix = "g";

export type ChordState = {
  prefix: ChordPrefix | null;
  startedAt: number | null;
};

export type ShortcutAction =
  | { type: "navigate"; view: AppView }
  | { type: "toggleSplit" }
  | { type: "openSplitPreset" }
  | { type: "toggleHelp" }
  | { type: "closeHelp" }
  | { type: "clearChord" }
  | { type: "noop" };

export type ShortcutKeyEvent = {
  key: string;
  metaKey: boolean;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
};

export type ReduceChordOptions = {
  /** True when focus is inside an editable field. */
  editable: boolean;
  /** True when the shortcut cheatsheet modal is open. */
  helpOpen: boolean;
  /** Wall-clock ms used for chord timeout (injectable for tests). */
  now: number;
  /** Chord wait window; defaults to {@link CHORD_TIMEOUT_MS}. */
  timeoutMs?: number;
};

export type ReduceChordResult = {
  state: ChordState;
  action: ShortcutAction;
  /** When true, the caller should preventDefault / stopPropagation. */
  consumed: boolean;
};

export const EMPTY_CHORD_STATE: ChordState = {
  prefix: null,
  startedAt: null,
};

export type ShortcutGroup = {
  title: string;
  rows: Array<{ keys: string; description: string }>;
};

/** Grouped cheatsheet rows for {@link ShortcutHelpModal}. */
export const SHORTCUT_GROUPS: readonly ShortcutGroup[] = [
  {
    title: "Navigation Chords",
    rows: [
      { keys: "g o", description: "Overview" },
      { keys: "g c", description: "Mission Control (Operations Portfolio)" },
      { keys: "g u", description: "Portfolio Operations Studio" },
      { keys: "g t", description: "Triad (Graph · Map · Timeline)" },
      { keys: "g g", description: "Graph Workbench" },
      { keys: "g m", description: "Geo Map Studio" },
      { keys: "g l", description: "Timeline" },
      { keys: "g e", description: "Ontology / Entities" },
      { keys: "g a", description: "ACH Studio" },
      { keys: "g q", description: "OQL Studio" },
      { keys: "g j", description: "Visual Query Builder & Facet Explorer" },
      { keys: "g i", description: "Graph Intel / Pattern-of-Life" },
      { keys: "g p", description: "AI Proposal Review Studio" },
      { keys: "g r", description: "Entity Resolution & Conflict Triage Studio" },
      { keys: "g s", description: "Snapshots Studio" },
      { keys: "g k", description: "Playbook Orchestration Studio" },
      { keys: "g n", description: "Collector & Sidecar Registry Studio" },
      { keys: "g d", description: "Dossier Composer" },
      { keys: "g b", description: "Briefing Studio" },
      { keys: "g h", description: "Investigator Notebook Studio" },
      { keys: "g y", description: "Data Lineage & Source Reliability Studio" },
      { keys: "g v", description: "Governance / Watchlists / Audit" },
      { keys: "g x", description: "STIX 2.1 Indicator Studio" },
      { keys: "g f", description: "Cases & Archives Studio" },
      { keys: "g w", description: "Saved Views & Workspaces Studio" },
      { keys: "g z", description: "Entity Dossier 360 Studio" },
      { keys: "g 1", description: "Pathfinding & Chokepoint Studio" },
      { keys: "g 2", description: "Investigation Blueprints Studio" },
      { keys: "g 3", description: "Audit Chain Explorer Studio" },
      { keys: "g 4", description: "Entity Comparison Studio" },
      { keys: "g 5", description: "Temporal Replay & Graph Evolution Studio" },
      { keys: "g 6", description: "Ontology Health, Quality & Coverage Diagnostics Studio" },
      { keys: "g 7", description: "Bulk Triage & Multi-Entity Batch Operations Studio" },
      { keys: "g 8", description: "Relationship & Link Intelligence Matrix Studio" },
      { keys: "g 9", description: "Evidence Vault & Forensic Artifact Explorer Studio" },
      { keys: "g 0", description: "Property Assertions & Conflict Resolution Studio" },
      { keys: "g -", description: "Case Executive Readiness & Release Gate Studio" },
      { keys: "g =", description: "Cross-Case Investigation Diff & Overlap Comparison Studio" },
      { keys: "g [", description: "ACH Hypothesis Sensitivity & What-If Scenario Simulator" },
      { keys: "g ]", description: "Ego-Network & N-Hop Subgraph Extraction Studio" },
      { keys: "g ;", description: "Temporal Anomaly & Activity Burst Detector Studio" },
      { keys: "g '", description: "Entity Alias, Identifier & Handle Correlation Studio" },
      { keys: "g .", description: "Adversarial Red-Team Coverage & Blind-Spot Analysis Studio" },
    ],
  },
  {
    title: "Split-Pane Workbench",
    rows: [
      { keys: "\\", description: "Toggle split pane" },
      { keys: "g \\", description: "Toggle split / open recommended layout preset" },
    ],
  },
  {
    title: "Command Palette",
    rows: [
      { keys: "⌘K / Ctrl+K", description: "Open command palette" },
      { keys: "Enter", description: "Open highlighted studio in the primary pane" },
      { keys: "Shift+Enter", description: "Open highlighted studio in Split View" },
    ],
  },
  {
    title: "Inspector & Modals",
    rows: [
      { keys: "?", description: "Toggle this keyboard shortcuts reference" },
      { keys: "Esc", description: "Close modal, or clear a pending g-chord" },
    ],
  },
];

/**
 * True when keyboard events should not drive workbench chords.
 * Never hijacks keys inside inputs, textareas, selects, or contenteditable.
 */
export function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) {
    return false;
  }
  const tag = target.tagName;
  if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") {
    return true;
  }
  if (target.isContentEditable) {
    return true;
  }
  return target.closest('[contenteditable="true"]') !== null;
}

export function createChordState(): ChordState {
  return { ...EMPTY_CHORD_STATE };
}

function clearChord(): ChordState {
  return { ...EMPTY_CHORD_STATE };
}

function expireIfNeeded(state: ChordState, now: number, timeoutMs: number): ChordState {
  if (state.prefix === null || state.startedAt === null) {
    return clearChord();
  }
  if (now - state.startedAt > timeoutMs) {
    return clearChord();
  }
  return state;
}

/**
 * Pure, deterministic chord reducer.
 * Ignores Cmd/Ctrl/Alt (Command Palette keeps its own Ctrl/Cmd+K handler).
 */
export function reduceChord(
  state: ChordState,
  event: ShortcutKeyEvent,
  options: ReduceChordOptions,
): ReduceChordResult {
  const timeoutMs = options.timeoutMs ?? CHORD_TIMEOUT_MS;
  const active = expireIfNeeded(state, options.now, timeoutMs);

  if (options.editable) {
    return { state: clearChord(), action: { type: "noop" }, consumed: false };
  }

  if (event.metaKey || event.ctrlKey || event.altKey) {
    return { state: clearChord(), action: { type: "noop" }, consumed: false };
  }

  const key = event.key;

  if (key === "Escape") {
    if (options.helpOpen) {
      return { state: clearChord(), action: { type: "closeHelp" }, consumed: true };
    }
    if (active.prefix !== null) {
      return { state: clearChord(), action: { type: "clearChord" }, consumed: true };
    }
    return { state: clearChord(), action: { type: "noop" }, consumed: false };
  }

  if (key === "?" || (key === "/" && event.shiftKey)) {
    return { state: clearChord(), action: { type: "toggleHelp" }, consumed: true };
  }

  if (options.helpOpen) {
    return { state: clearChord(), action: { type: "noop" }, consumed: false };
  }

  if (active.prefix === "g") {
    if (key === "\\" || key === "|") {
      return {
        state: clearChord(),
        action: { type: "openSplitPreset" },
        consumed: true,
      };
    }
    const normalized = key.length === 1 ? key.toLowerCase() : key;
    const view = NAV_CHORDS[normalized];
    if (view) {
      return {
        state: clearChord(),
        action: { type: "navigate", view },
        consumed: true,
      };
    }
    return { state: clearChord(), action: { type: "clearChord" }, consumed: true };
  }

  if (key === "\\" || key === "|") {
    return {
      state: clearChord(),
      action: { type: "toggleSplit" },
      consumed: true,
    };
  }

  if (key === "g" || key === "G") {
    return {
      state: { prefix: "g", startedAt: options.now },
      action: { type: "noop" },
      consumed: true,
    };
  }

  return { state: clearChord(), action: { type: "noop" }, consumed: false };
}

/** Label for the pending-chord status pill (`g …`). */
export function pendingChordLabel(state: ChordState, now: number, timeoutMs = CHORD_TIMEOUT_MS): string | null {
  const active = expireIfNeeded(state, now, timeoutMs);
  if (active.prefix === null) {
    return null;
  }
  return `${active.prefix} …`;
}
