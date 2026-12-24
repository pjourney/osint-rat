import { describe, expect, it } from "vitest";
import {
  DEFAULT_SPLIT_RATIO,
  applyLayoutPreset,
  applyParsedWorkbenchSearch,
  clampSplitRatio,
  closeSplit,
  createInitialSplitState,
  navigateFocusedPane,
  parseWorkbenchSearch,
  promoteSecondary,
  selectEntityInPane,
  serializeWorkbenchSearch,
  setSyncSelection,
  swapPanes,
  toggleSplit,
} from "./splitState";

describe("clampSplitRatio", () => {
  it("clamps to 25..75 and defaults invalid values", () => {
    expect(clampSplitRatio(10)).toBe(25);
    expect(clampSplitRatio(90)).toBe(75);
    expect(clampSplitRatio(52.4)).toBe(52);
    expect(clampSplitRatio(Number.NaN)).toBe(DEFAULT_SPLIT_RATIO);
  });
});

describe("split pane helpers", () => {
  it("toggles, swaps, promotes, and closes the secondary pane", () => {
    const opened = toggleSplit(createInitialSplitState("graph"));
    expect(opened.splitEnabled).toBe(true);
    expect(opened.secondaryView).toBe("ontology");
    const swapped = swapPanes(opened);
    expect(swapped.primaryView).toBe("ontology");
    expect(swapped.secondaryView).toBe("graph");
    const promoted = promoteSecondary(opened);
    expect(promoted.splitEnabled).toBe(false);
    expect(promoted.primaryView).toBe("ontology");
    expect(closeSplit(opened).splitEnabled).toBe(false);
  });

  it("applies a layout preset and navigates the focused pane", () => {
    const applied = applyLayoutPreset(createInitialSplitState("workspace"), {
      id: "graph-timeline",
      label: "Graph + Unified Timeline",
      description: "timeline",
      primary_view: "graph",
      secondary_view: "timeline",
      default_split_ratio: 55,
      recommended: true,
      reason: "4 visible timeline events",
    });
    expect(applied.splitEnabled).toBe(true);
    expect(applied.primaryView).toBe("graph");
    expect(applied.secondaryView).toBe("timeline");
    expect(applied.splitRatio).toBe(55);
    const focused = navigateFocusedPane({ ...applied, activePane: "secondary" }, "map");
    expect(focused.secondaryView).toBe("map");
    expect(focused.primaryView).toBe("graph");
  });

  it("synchronizes or isolates entity selection", () => {
    const opened = toggleSplit(createInitialSplitState("graph"));
    const synced = selectEntityInPane(opened, "primary", "ent-1");
    expect(synced.primaryEntityId).toBe("ent-1");
    expect(synced.secondaryEntityId).toBe("ent-1");
    const unsynced = selectEntityInPane(setSyncSelection(opened, false), "secondary", "ent-2");
    expect(unsynced.secondaryEntityId).toBe("ent-2");
    expect(unsynced.primaryEntityId).toBeNull();
  });
});

describe("URL serialization", () => {
  it("round-trips view, split, ratio, and entity without storage APIs", () => {
    const parsed = parseWorkbenchSearch("?case=abc&view=graph&split=ontology&ratio=60&entity=ent-9");
    const state = applyParsedWorkbenchSearch(createInitialSplitState(), parsed);
    expect(state.primaryView).toBe("graph");
    expect(state.splitEnabled).toBe(true);
    expect(state.secondaryView).toBe("ontology");
    expect(state.splitRatio).toBe(60);
    expect(state.primaryEntityId).toBe("ent-9");
    expect(serializeWorkbenchSearch(state, { caseId: "abc" })).toBe(
      "?case=abc&view=graph&split=ontology&ratio=60&entity=ent-9",
    );
  });

  it("ignores unknown views and clamps ratio", () => {
    const parsed = parseWorkbenchSearch("view=not-a-view&split=1&ratio=12");
    expect(parsed.primaryView).toBeUndefined();
    expect(parsed.splitEnabled).toBe(true);
    expect(parsed.splitRatio).toBe(25);
  });
});
