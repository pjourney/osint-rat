import { useCallback, useEffect, useRef } from "react";
import { MAX_SPLIT_RATIO, MIN_SPLIT_RATIO, RESET_SPLIT_RATIO } from "./splitState";

type Props = {
  ratio: number;
  onRatioChange: (ratio: number) => void;
  onReset: () => void;
};

export function SplitDivider({ ratio, onRatioChange, onReset }: Props) {
  const dragging = useRef(false);

  const onPointerMove = useCallback(
    (event: PointerEvent) => {
      if (!dragging.current) {
        return;
      }
      const host = document.querySelector("[data-testid='workbench-split']");
      if (!(host instanceof HTMLElement)) {
        return;
      }
      const bounds = host.getBoundingClientRect();
      if (bounds.width <= 0) {
        return;
      }
      const next = ((event.clientX - bounds.left) / bounds.width) * 100;
      onRatioChange(next);
    },
    [onRatioChange],
  );

  const stopDragRef = useRef<() => void>(() => undefined);
  const stopDrag = useCallback(() => {
    dragging.current = false;
    window.removeEventListener("pointermove", onPointerMove);
    window.removeEventListener("pointerup", stopDragRef.current);
  }, [onPointerMove]);
  useEffect(() => {
    stopDragRef.current = stopDrag;
  }, [stopDrag]);

  return (
    <div
      role="separator"
      aria-orientation="vertical"
      aria-valuemin={MIN_SPLIT_RATIO}
      aria-valuemax={MAX_SPLIT_RATIO}
      aria-valuenow={ratio}
      aria-label="Resize split panes"
      tabIndex={0}
      data-testid="split-divider"
      className="relative z-10 w-1.5 shrink-0 cursor-col-resize"
      style={{ background: "var(--border-strong)" }}
      onDoubleClick={onReset}
      onKeyDown={(event) => {
        if (event.key === "ArrowLeft") {
          event.preventDefault();
          onRatioChange(ratio - 2);
        } else if (event.key === "ArrowRight") {
          event.preventDefault();
          onRatioChange(ratio + 2);
        } else if (event.key === "Home") {
          event.preventDefault();
          onRatioChange(RESET_SPLIT_RATIO);
        }
      }}
      onPointerDown={(event) => {
        event.preventDefault();
        dragging.current = true;
        window.addEventListener("pointermove", onPointerMove);
        window.addEventListener("pointerup", stopDrag);
      }}
    />
  );
}
