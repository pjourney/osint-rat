import { ArrowLeftRight, X } from "lucide-react";
import type { AppView } from "../../api/types";
import { APP_VIEWS, VIEW_LABELS, type SplitPaneId } from "./splitState";

type Props = {
  pane: SplitPaneId;
  view: AppView;
  active: boolean;
  splitEnabled: boolean;
  onFocus: () => void;
  onChangeView: (view: AppView) => void;
  onSwap: () => void;
  onClose: () => void;
};

export function PaneHeader({
  pane,
  view,
  active,
  splitEnabled,
  onFocus,
  onChangeView,
  onSwap,
  onClose,
}: Props) {
  return (
    <div
      className="flex min-w-0 items-center gap-1.5 border-b px-2 py-1"
      style={{
        borderColor: "var(--border)",
        background: active ? "var(--accent-soft)" : "var(--bg-1)",
      }}
      data-testid={`pane-header-${pane}`}
    >
      <button
        type="button"
        className="shrink-0 whitespace-nowrap text-[10px] uppercase tracking-wider"
        style={{ color: active ? "var(--accent)" : "var(--text-faint)" }}
        onClick={onFocus}
        data-testid={`pane-active-${pane}`}
        title={pane === "primary" ? "Primary pane" : "Secondary pane"}
      >
        {pane === "primary" ? "Primary" : "Secondary"}
        {active ? " · focus" : ""}
      </button>
      <span className="min-w-0 truncate text-[12px] font-medium" title={VIEW_LABELS[view]}>
        {VIEW_LABELS[view]}
      </span>
      <select
        className="ml-auto min-w-0 max-w-[132px] rounded-[3px] border bg-transparent px-1.5 py-0.5 text-[11px] outline-none"
        style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
        value={view}
        onChange={(event) => onChangeView(event.target.value as AppView)}
        aria-label={`${pane} studio`}
        data-testid={`pane-switcher-${pane}`}
      >
        {APP_VIEWS.map((item) => (
          <option key={item} value={item}>
            {VIEW_LABELS[item]}
          </option>
        ))}
      </select>
      {splitEnabled && (
        <>
          <button
            type="button"
            className="rounded-[3px] border p-1"
            style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
            onClick={onSwap}
            title="Swap panes"
            data-testid={`pane-swap-${pane}`}
          >
            <ArrowLeftRight size={12} />
          </button>
          {pane === "secondary" && (
            <button
              type="button"
              className="rounded-[3px] border p-1"
              style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
              onClick={onClose}
              title="Close split"
              data-testid="pane-close-secondary"
            >
              <X size={12} />
            </button>
          )}
        </>
      )}
    </div>
  );
}
