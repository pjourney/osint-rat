import type { ReactNode } from "react";
import type { AppView } from "../../api/types";
import { PaneHeader } from "./PaneHeader";
import { SplitDivider } from "./SplitDivider";
import {
  resetSplitRatio,
  setActivePane,
  setPrimaryView,
  setSecondaryView,
  setSplitRatio,
  type SplitPaneId,
  type SplitWorkbenchState,
} from "./splitState";

type Props = {
  state: SplitWorkbenchState;
  onStateChange: (next: SplitWorkbenchState) => void;
  onSwap: () => void;
  onClose: () => void;
  primary: ReactNode;
  secondary: ReactNode;
};

export function WorkbenchSplitLayout({
  state,
  onStateChange,
  onSwap,
  onClose,
  primary,
  secondary,
}: Props) {
  const focusPane = (pane: SplitPaneId) => {
    onStateChange(setActivePane(state, pane));
  };

  return (
    <div className="flex min-h-0 flex-1" data-testid="workbench-split">
      <section
        className="flex min-h-0 min-w-0 flex-col"
        style={{ width: state.splitEnabled ? `${state.splitRatio}%` : "100%" }}
        data-testid="primary-pane"
        onMouseDown={() => focusPane("primary")}
      >
        <PaneHeader
          pane="primary"
          view={state.primaryView}
          active={state.activePane === "primary"}
          splitEnabled={state.splitEnabled}
          onFocus={() => focusPane("primary")}
          onChangeView={(view: AppView) => onStateChange(setPrimaryView(state, view))}
          onSwap={onSwap}
          onClose={onClose}
        />
        <div className="min-h-0 flex-1 overflow-auto">{primary}</div>
      </section>
      {state.splitEnabled && (
        <>
          <SplitDivider
            ratio={state.splitRatio}
            onRatioChange={(ratio) => onStateChange(setSplitRatio(state, ratio))}
            onReset={() => onStateChange(resetSplitRatio(state))}
          />
          <section
            className="flex min-h-0 min-w-0 flex-1 flex-col"
            data-testid="secondary-pane"
            onMouseDown={() => focusPane("secondary")}
          >
            <PaneHeader
              pane="secondary"
              view={state.secondaryView}
              active={state.activePane === "secondary"}
              splitEnabled={state.splitEnabled}
              onFocus={() => focusPane("secondary")}
              onChangeView={(view: AppView) => onStateChange(setSecondaryView(state, view))}
              onSwap={onSwap}
              onClose={onClose}
            />
            <div className="min-h-0 flex-1 overflow-auto">{secondary}</div>
          </section>
        </>
      )}
    </div>
  );
}
