import { useEffect, type ReactNode } from "react";

type Props = {
  open: boolean;
  title: string;
  onClose: () => void;
  children: ReactNode;
  testId: string;
};

export function ModalShell({ open, title, onClose, children, testId }: Props) {
  useEffect(() => {
    if (!open) {
      return;
    }
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        onClose();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose, open]);

  if (!open) {
    return null;
  }

  return (
    <div
      className="fixed inset-0 z-50 flex items-start justify-center bg-black/55 p-4 pt-[12vh]"
      onClick={onClose}
      data-testid={testId}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-label={title}
        className="w-full max-w-lg rounded-[4px] border shadow-lg animate-fade-rise"
        style={{ borderColor: "var(--border-strong)", background: "var(--bg-1)" }}
        onClick={(event) => event.stopPropagation()}
      >
        <div
          className="flex items-center justify-between border-b px-3 py-2"
          style={{ borderColor: "var(--border)" }}
        >
          <h2 className="text-[13px] font-semibold">{title}</h2>
          <button
            type="button"
            className="rounded-[3px] border px-2 py-0.5 text-[11px]"
            style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
            onClick={onClose}
            data-testid={`${testId}-close`}
          >
            Esc
          </button>
        </div>
        <div className="p-3">{children}</div>
      </div>
    </div>
  );
}
