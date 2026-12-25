import { afterEach, describe, expect, it, vi } from "vitest";
import {
  CHORD_TIMEOUT_MS,
  EMPTY_CHORD_STATE,
  createChordState,
  isEditableTarget,
  pendingChordLabel,
  reduceChord,
} from "./shortcuts";

function key(
  value: string,
  mods: Partial<{ metaKey: boolean; ctrlKey: boolean; altKey: boolean; shiftKey: boolean }> = {},
) {
  return {
    key: value,
    metaKey: mods.metaKey ?? false,
    ctrlKey: mods.ctrlKey ?? false,
    altKey: mods.altKey ?? false,
    shiftKey: mods.shiftKey ?? false,
  };
}

describe("isEditableTarget", () => {
  afterEach(() => {
    document.body.innerHTML = "";
  });

  it("detects input textarea select and contenteditable", () => {
    const input = document.createElement("input");
    const textarea = document.createElement("textarea");
    const select = document.createElement("select");
    const editable = document.createElement("div");
    editable.setAttribute("contenteditable", "true");
    const plain = document.createElement("div");
    document.body.append(input, textarea, select, editable, plain);
    expect(isEditableTarget(input)).toBe(true);
    expect(isEditableTarget(textarea)).toBe(true);
    expect(isEditableTarget(select)).toBe(true);
    expect(isEditableTarget(editable)).toBe(true);
    expect(isEditableTarget(plain)).toBe(false);
    expect(isEditableTarget(null)).toBe(false);
  });
});

describe("reduceChord", () => {
  it("starts a g-chord and navigates on a known second key", () => {
    const started = reduceChord(createChordState(), key("g"), {
      editable: false,
      helpOpen: false,
      now: 1_000,
    });
    expect(started.state.prefix).toBe("g");
    expect(started.consumed).toBe(true);

    const navigated = reduceChord(started.state, key("o"), {
      editable: false,
      helpOpen: false,
      now: 1_100,
    });
    expect(navigated.action).toEqual({ type: "navigate", view: "workspace" });
    expect(navigated.state).toEqual(EMPTY_CHORD_STATE);
    expect(navigated.consumed).toBe(true);
  });

  it("maps every documented navigation chord", () => {
    const expected: Record<string, string> = {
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
    for (const [second, view] of Object.entries(expected)) {
      const pending = reduceChord(createChordState(), key("g"), {
        editable: false,
        helpOpen: false,
        now: 10,
      });
      const result = reduceChord(pending.state, key(second), {
        editable: false,
        helpOpen: false,
        now: 20,
      });
      expect(result.action).toEqual({ type: "navigate", view });
    }
  });

  it("expires a pending chord after the timeout window", () => {
    const pending = reduceChord(createChordState(), key("g"), {
      editable: false,
      helpOpen: false,
      now: 1_000,
    });
    const expired = reduceChord(pending.state, key("o"), {
      editable: false,
      helpOpen: false,
      now: 1_000 + CHORD_TIMEOUT_MS + 1,
    });
    expect(expired.action).toEqual({ type: "noop" });
    expect(expired.state.prefix).toBeNull();
    expect(pendingChordLabel(pending.state, 1_000 + CHORD_TIMEOUT_MS + 1)).toBeNull();
  });

  it("suppresses chords while focus is in an editable field", () => {
    const result = reduceChord(createChordState(), key("g"), {
      editable: true,
      helpOpen: false,
      now: 50,
    });
    expect(result.action).toEqual({ type: "noop" });
    expect(result.consumed).toBe(false);
    expect(result.state.prefix).toBeNull();
  });

  it("ignores chords when Cmd Ctrl or Alt are held", () => {
    for (const mods of [{ metaKey: true }, { ctrlKey: true }, { altKey: true }] as const) {
      const result = reduceChord(createChordState(), key("g", mods), {
        editable: false,
        helpOpen: false,
        now: 50,
      });
      expect(result.consumed).toBe(false);
      expect(result.state.prefix).toBeNull();
    }
  });

  it("resets on an unknown second key", () => {
    const pending = reduceChord(createChordState(), key("g"), {
      editable: false,
      helpOpen: false,
      now: 10,
    });
    const reset = reduceChord(pending.state, key("+"), {
      editable: false,
      helpOpen: false,
      now: 20,
    });
    expect(reset.action).toEqual({ type: "clearChord" });
    expect(reset.state).toEqual(EMPTY_CHORD_STATE);
    expect(reset.consumed).toBe(true);
  });

  it("toggles help on ? and closes help on Esc", () => {
    const toggle = reduceChord(createChordState(), key("?"), {
      editable: false,
      helpOpen: false,
      now: 1,
    });
    expect(toggle.action).toEqual({ type: "toggleHelp" });

    const close = reduceChord(createChordState(), key("Escape"), {
      editable: false,
      helpOpen: true,
      now: 2,
    });
    expect(close.action).toEqual({ type: "closeHelp" });
  });

  it("clears a pending chord on Esc when help is closed", () => {
    const pending = reduceChord(createChordState(), key("g"), {
      editable: false,
      helpOpen: false,
      now: 1,
    });
    const cleared = reduceChord(pending.state, key("Escape"), {
      editable: false,
      helpOpen: false,
      now: 2,
    });
    expect(cleared.action).toEqual({ type: "clearChord" });
    expect(cleared.state.prefix).toBeNull();
  });

  it("toggles split on backslash and opens a preset after g", () => {
    const toggled = reduceChord(createChordState(), key("\\"), {
      editable: false,
      helpOpen: false,
      now: 1,
    });
    expect(toggled.action).toEqual({ type: "toggleSplit" });
    expect(toggled.consumed).toBe(true);

    const pending = reduceChord(createChordState(), key("g"), {
      editable: false,
      helpOpen: false,
      now: 10,
    });
    const preset = reduceChord(pending.state, key("\\"), {
      editable: false,
      helpOpen: false,
      now: 20,
    });
    expect(preset.action).toEqual({ type: "openSplitPreset" });
    expect(preset.consumed).toBe(true);
  });

  it("shows a pending chord pill label while waiting", () => {
    vi.useFakeTimers();
    const now = Date.now();
    const pending = reduceChord(createChordState(), key("g"), {
      editable: false,
      helpOpen: false,
      now,
    });
    expect(pendingChordLabel(pending.state, now)).toBe("g …");
    vi.useRealTimers();
  });
});
