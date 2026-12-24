import type { Marking } from "../api/types";

const LABELS: Record<Marking, string> = {
  unmarked: "UNMARKED",
  "tlp:clear": "TLP:CLEAR",
  "tlp:green": "TLP:GREEN",
  "tlp:amber": "TLP:AMBER",
  "tlp:amber+strict": "TLP:AMBER+STRICT",
  "tlp:red": "TLP:RED",
};

const COLORS: Record<Marking, string> = {
  unmarked: "#5f6b7a",
  "tlp:clear": "#8b98a8",
  "tlp:green": "#238551",
  "tlp:amber": "#c87619",
  "tlp:amber+strict": "#a66321",
  "tlp:red": "#cd4246",
};

type Props = {
  marking: Marking | string;
};

export function MarkingPill({ marking }: Props) {
  const key = (marking in LABELS ? marking : "unmarked") as Marking;
  const color = COLORS[key];
  return (
    <span
      className="mono inline-flex items-center gap-1.5 rounded-[2px] border px-2 py-0.5 text-[10px] font-semibold tracking-wider"
      style={{
        color,
        borderColor: `${color}66`,
        background: `${color}18`,
      }}
      data-testid="marking-pill"
    >
      <span
        className="inline-block h-1.5 w-1.5 rounded-full"
        style={{ background: color }}
      />
      {LABELS[key]}
    </span>
  );
}
