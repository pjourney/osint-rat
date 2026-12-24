import { Columns2, Link2, Unlink } from "lucide-react";
import type { AppView, Marking } from "../../api/types";
import {
  APP_VIEWS,
  FALLBACK_LAYOUT_PRESETS,
  VIEW_LABELS,
  type SplitWorkbenchState,
  type WorkbenchLayoutPreset,
} from "./splitState";

const CEILING_OPTIONS: Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];

type Props = {
  state: SplitWorkbenchState;
  presets: WorkbenchLayoutPreset[];
  maxMarking: Marking;
  asOf: string;
  knownAt: string;
  onToggleSplit: () => void;
  onApplyPreset: (preset: WorkbenchLayoutPreset) => void;
  onSecondaryView: (view: AppView) => void;
  onToggleSync: () => void;
  onSwap: () => void;
  onClose: () => void;
  onMaxMarking: (marking: Marking) => void;
  onAsOf: (value: string) => void;
  onKnownAt: (value: string) => void;
  selectedEntityId?: string | null;
  onOpenDossier360?: (entityId: string) => void;
};

export function WorkbenchToolbar({
  state,
  presets,
  maxMarking,
  asOf,
  knownAt,
  onToggleSplit,
  onApplyPreset,
  onSecondaryView,
  onToggleSync,
  onSwap,
  onClose,
  onMaxMarking,
  onAsOf,
  onKnownAt,
  selectedEntityId = null,
  onOpenDossier360,
}: Props) {
  const options = presets.length > 0 ? presets : FALLBACK_LAYOUT_PRESETS;
  return (
    <div
      className="flex flex-nowrap items-center gap-1.5 overflow-x-auto border-b px-2 py-1.5"
      style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      data-testid="workbench-toolbar"
    >
      <button
        type="button"
        className="inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded-[3px] border px-2 py-1 text-[11px]"
        style={{
          borderColor: state.splitEnabled ? "var(--accent)" : "var(--border)",
          color: state.splitEnabled ? "var(--accent)" : "var(--text-muted)",
        }}
        onClick={onToggleSplit}
        data-testid="split-toggle"
        title="Toggle split pane (\)"
      >
        <Columns2 size={12} />
        Split View
      </button>
      <label className="flex shrink-0 items-center gap-1 whitespace-nowrap text-[11px]" style={{ color: "var(--text-muted)" }}>
        Preset
        <select
          className="max-w-[180px] rounded-[3px] border bg-transparent px-1.5 py-0.5 text-[11px] outline-none"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
          defaultValue=""
          onChange={(event) => {
            const preset = options.find((item) => item.id === event.target.value);
            if (preset) {
              onApplyPreset(preset);
            }
            event.target.value = "";
          }}
          data-testid="preset-selector"
        >
          <option value="">Layout presets</option>
          {options.map((preset) => (
            <option key={preset.id} value={preset.id} title={preset.reason}>
              {preset.label}
              {preset.recommended ? " · Recommended" : ""}
            </option>
          ))}
        </select>
      </label>
      <label className="flex shrink-0 items-center gap-1 whitespace-nowrap text-[11px]" style={{ color: "var(--text-muted)" }}>
        Secondary
        <select
          className="max-w-[160px] rounded-[3px] border bg-transparent px-1.5 py-0.5 text-[11px] outline-none"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
          value={state.splitEnabled ? state.secondaryView : ""}
          onChange={(event) => onSecondaryView(event.target.value as AppView)}
          data-testid="secondary-studio-picker"
        >
          <option value="">Open studio…</option>
          {APP_VIEWS.map((view) => (
            <option key={view} value={view}>
              {VIEW_LABELS[view]}
            </option>
          ))}
        </select>
      </label>
      <button
        type="button"
        className="inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded-[3px] border px-2 py-1 text-[11px]"
        style={{
          borderColor: state.syncSelection ? "var(--accent)" : "var(--border)",
          color: state.syncSelection ? "var(--accent)" : "var(--text-muted)",
        }}
        onClick={onToggleSync}
        data-testid="sync-selection-toggle"
        title="Synchronize entity selection"
      >
        {state.syncSelection ? <Link2 size={12} /> : <Unlink size={12} />}
        Sync Selection
      </button>
      {selectedEntityId && onOpenDossier360 && (
        <button
          type="button"
          className="inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--accent)", color: "var(--accent)" }}
          onClick={() => onOpenDossier360(selectedEntityId)}
          data-testid="workbench-open-dossier360"
        >
          Open 360° Dossier
        </button>
      )}
      {state.splitEnabled && (
        <>
          <button
            type="button"
            className="shrink-0 whitespace-nowrap rounded-[3px] border px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
            onClick={onSwap}
            data-testid="swap-panes"
          >
            Swap Panes
          </button>
          <button
            type="button"
            className="shrink-0 whitespace-nowrap rounded-[3px] border px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
            onClick={onClose}
            data-testid="close-split"
          >
            Close Split
          </button>
        </>
      )}
      <label className="ml-auto flex shrink-0 items-center gap-1 whitespace-nowrap text-[11px]" style={{ color: "var(--text-muted)" }}>
        TLP
        <select
          className="rounded-[3px] border bg-transparent px-1.5 py-0.5 text-[11px] outline-none"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
          value={maxMarking}
          onChange={(event) => onMaxMarking(event.target.value as Marking)}
          data-testid="workbench-tlp"
        >
          {CEILING_OPTIONS.map((marking) => (
            <option key={marking} value={marking}>
              {marking}
            </option>
          ))}
        </select>
      </label>
      <label className="flex shrink-0 items-center gap-1 whitespace-nowrap text-[11px]" style={{ color: "var(--text-muted)" }}>
        as of
        <input
          className="w-[104px] rounded-[3px] border bg-transparent px-1.5 py-0.5 text-[11px] outline-none"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
          value={asOf}
          onChange={(event) => onAsOf(event.target.value)}
          placeholder="RFC3339"
          data-testid="workbench-as-of"
        />
      </label>
      <label className="flex shrink-0 items-center gap-1 whitespace-nowrap text-[11px]" style={{ color: "var(--text-muted)" }}>
        known at
        <input
          className="w-[104px] rounded-[3px] border bg-transparent px-1.5 py-0.5 text-[11px] outline-none"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
          value={knownAt}
          onChange={(event) => onKnownAt(event.target.value)}
          placeholder="RFC3339"
          data-testid="workbench-known-at"
        />
      </label>
    </div>
  );
}
