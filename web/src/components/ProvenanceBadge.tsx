import { provenanceBadge } from "../api/client";
import type { Provenance } from "../api/types";

const STYLES: Record<"COL" | "EXT" | "ANL" | "AI", { bg: string; fg: string; border: string }> = {
  COL: { bg: "rgba(35, 133, 81, 0.16)", fg: "#3d9b6a", border: "rgba(35, 133, 81, 0.45)" },
  EXT: { bg: "rgba(45, 114, 210, 0.16)", fg: "#5b91e0", border: "rgba(45, 114, 210, 0.45)" },
  ANL: { bg: "rgba(200, 118, 25, 0.16)", fg: "#d4923c", border: "rgba(200, 118, 25, 0.45)" },
  AI: { bg: "rgba(113, 87, 217, 0.16)", fg: "#8f79e3", border: "rgba(113, 87, 217, 0.45)" },
};

type Props = {
  provenance: Provenance | string;
  title?: string;
};

export function ProvenanceBadge({ provenance, title }: Props) {
  const badge = provenanceBadge(provenance);
  const style = STYLES[badge];
  return (
    <span
      className="mono inline-flex items-center rounded-[2px] px-1.5 py-[1px] text-[10px] font-semibold tracking-wide"
      style={{
        background: style.bg,
        color: style.fg,
        border: `1px solid ${style.border}`,
      }}
      title={title ?? provenance}
      data-testid="provenance-badge"
      data-badge={badge}
    >
      {badge}
    </span>
  );
}
