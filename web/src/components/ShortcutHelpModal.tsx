import { SHORTCUT_GROUPS } from "../lib/shortcuts";
import { ModalShell } from "../features/authoring/ModalShell";

type Props = {
  open: boolean;
  onClose: () => void;
};

export function ShortcutHelpModal({ open, onClose }: Props) {
  return (
    <ModalShell open={open} title="Keyboard Shortcuts" onClose={onClose} testId="shortcut-help">
      <div className="flex max-h-[60vh] flex-col gap-4 overflow-auto pr-1">
        <p className="text-[12px]" style={{ color: "var(--text-muted)" }}>
          Press <span className="mono">g</span> then a second key within 1.2s to jump workbenches.
          Chords never fire while typing in inputs. Press <span className="mono">?</span> or{" "}
          <span className="mono">Esc</span> to close this reference.
        </p>
        {SHORTCUT_GROUPS.map((group) => (
          <section key={group.title}>
            <h3
              className="mb-2 text-[10px] uppercase tracking-wider"
              style={{ color: "var(--text-faint)" }}
            >
              {group.title}
            </h3>
            <ul className="flex flex-col gap-1.5">
              {group.rows.map((row) => (
                <li
                  key={`${group.title}:${row.keys}`}
                  className="flex items-baseline justify-between gap-3 text-[12px]"
                >
                  <span className="mono rounded-[3px] border px-1.5 py-0.5 text-[11px]" style={{ borderColor: "var(--border)", background: "var(--bg-2)", color: "var(--accent)" }}>
                    {row.keys}
                  </span>
                  <span className="flex-1 text-right" style={{ color: "var(--text-muted)" }}>
                    {row.description}
                  </span>
                </li>
              ))}
            </ul>
          </section>
        ))}
      </div>
    </ModalShell>
  );
}
