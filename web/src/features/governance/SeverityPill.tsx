import type { WatchSeverity } from "../../api/types";

const STYLES: Record<WatchSeverity, { bg: string; fg: string; border: string }> = {
  info: {
    bg: "rgba(90, 110, 140, 0.16)",
    fg: "#8a9bb5",
    border: "rgba(90, 110, 140, 0.45)",
  },
  low: {
    bg: "rgba(45, 140, 110, 0.16)",
    fg: "#3d9b7a",
    border: "rgba(45, 140, 110, 0.45)",
  },
  medium: {
    bg: "rgba(200, 150, 40, 0.16)",
    fg: "#c9a03a",
    border: "rgba(200, 150, 40, 0.45)",
  },
  high: {
    bg: "rgba(200, 100, 40, 0.16)",
    fg: "#d47a3c",
    border: "rgba(200, 100, 40, 0.45)",
  },
  critical: {
    bg: "rgba(190, 55, 55, 0.18)",
    fg: "#e05b5b",
    border: "rgba(190, 55, 55, 0.5)",
  },
};

type Props = {
  severity: WatchSeverity | string;
};

export function SeverityPill({ severity }: Props) {
  const key = (severity in STYLES ? severity : "info") as WatchSeverity;
  const style = STYLES[key];
  return (
    <span
      className="mono inline-flex items-center rounded-[2px] px-1.5 py-[1px] text-[10px] font-semibold uppercase tracking-wide"
      style={{
        background: style.bg,
        color: style.fg,
        border: `1px solid ${style.border}`,
      }}
      data-testid="severity-pill"
      data-severity={key}
    >
      {key}
    </span>
  );
}
