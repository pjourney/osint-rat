import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useEffect, useState } from "react";
import { describe, expect, it } from "vitest";
import { createChordState, reduceChord } from "../../lib/shortcuts";
import { WorkbenchSplitLayout } from "./WorkbenchSplitLayout";
import { WorkbenchToolbar } from "./WorkbenchToolbar";
import {
  applyLayoutPreset,
  closeSplit,
  createInitialSplitState,
  FALLBACK_LAYOUT_PRESETS,
  selectEntityInPane,
  setSyncSelection,
  swapPanes,
  toggleSplit,
  type SplitWorkbenchState,
} from "./splitState";

function Harness({ initial }: { initial?: SplitWorkbenchState }) {
  const [state, setState] = useState(initial ?? createInitialSplitState("graph"));
  return (
    <div>
      <WorkbenchToolbar
        state={state}
        presets={FALLBACK_LAYOUT_PRESETS}
        maxMarking="tlp:green"
        asOf=""
        knownAt=""
        onToggleSplit={() => setState((current) => toggleSplit(current))}
        onApplyPreset={(preset) => setState((current) => applyLayoutPreset(current, preset))}
        onSecondaryView={(view) =>
          setState((current) => ({ ...current, splitEnabled: true, secondaryView: view }))
        }
        onToggleSync={() => setState((current) => setSyncSelection(current, !current.syncSelection))}
        onSwap={() => setState((current) => swapPanes(current))}
        onClose={() => setState((current) => closeSplit(current))}
        onMaxMarking={() => undefined}
        onAsOf={() => undefined}
        onKnownAt={() => undefined}
      />
      <WorkbenchSplitLayout
        state={state}
        onStateChange={setState}
        onSwap={() => setState((current) => swapPanes(current))}
        onClose={() => setState((current) => closeSplit(current))}
        primary={
          <button
            type="button"
            data-testid="select-primary-entity"
            onClick={() => setState((current) => selectEntityInPane(current, "primary", "ent-1"))}
          >
            Select primary {state.primaryEntityId ?? "none"} / peer {state.secondaryEntityId ?? "none"}
          </button>
        }
        secondary={
          <div data-testid="secondary-studio">
            {state.secondaryView}:{state.secondaryEntityId ?? "none"}
          </div>
        }
      />
    </div>
  );
}

describe("WorkbenchSplitLayout", () => {
  it("opens a split, applies a preset, swaps, and closes", async () => {
    const user = userEvent.setup();
    render(<Harness />);
    expect(screen.queryByTestId("secondary-pane")).toBeNull();
    await user.click(screen.getByTestId("split-toggle"));
    expect(screen.getByTestId("secondary-pane")).toBeInTheDocument();
    expect(screen.getByTestId("split-divider")).toHaveAttribute("role", "separator");
    await user.selectOptions(screen.getByTestId("preset-selector"), "graph-timeline");
    expect(screen.getByTestId("secondary-studio")).toHaveTextContent("timeline");
    await user.click(screen.getByTestId("swap-panes"));
    expect(screen.getByTestId("pane-switcher-primary")).toHaveValue("timeline");
    expect(screen.getByTestId("pane-header-primary")).toHaveTextContent("Timeline");
    await user.click(screen.getByTestId("close-split"));
    expect(screen.queryByTestId("secondary-pane")).toBeNull();
  });

  it("synchronizes entity selection across panes when sync is on", async () => {
    const user = userEvent.setup();
    render(<Harness initial={toggleSplit(createInitialSplitState("graph"))} />);
    await user.click(screen.getByTestId("select-primary-entity"));
    expect(screen.getByTestId("secondary-studio")).toHaveTextContent("ent-1");
    expect(screen.getByTestId("select-primary-entity")).toHaveTextContent("peer ent-1");
  });

  it("isolates entity selection when sync is off", async () => {
    const user = userEvent.setup();
    render(<Harness initial={toggleSplit(createInitialSplitState("graph"))} />);
    await user.click(screen.getByTestId("sync-selection-toggle"));
    await user.click(screen.getByTestId("select-primary-entity"));
    expect(screen.getByTestId("select-primary-entity")).toHaveTextContent("peer none");
    expect(screen.getByTestId("secondary-studio")).toHaveTextContent("none");
  });

  it("toggles the split pane with the backslash shortcut", async () => {
    const user = userEvent.setup();
    function ShortcutHarness() {
      const [state, setState] = useState(createInitialSplitState("graph"));
      useEffect(() => {
        const onKey = (event: KeyboardEvent) => {
          const result = reduceChord(
            createChordState(),
            {
              key: event.key,
              metaKey: event.metaKey,
              ctrlKey: event.ctrlKey,
              altKey: event.altKey,
              shiftKey: event.shiftKey,
            },
            { editable: false, helpOpen: false, now: 1 },
          );
          if (result.action.type === "toggleSplit") {
            setState((current) => toggleSplit(current));
          }
        };
        window.addEventListener("keydown", onKey);
        return () => window.removeEventListener("keydown", onKey);
      }, []);
      return (
        <WorkbenchSplitLayout
          state={state}
          onStateChange={setState}
          onSwap={() => undefined}
          onClose={() => undefined}
          primary={<div>primary</div>}
          secondary={<div data-testid="secondary-studio">secondary</div>}
        />
      );
    }
    render(<ShortcutHarness />);
    expect(screen.queryByTestId("secondary-pane")).toBeNull();
    await user.keyboard("\\");
    expect(screen.getByTestId("secondary-pane")).toBeInTheDocument();
  });
});
