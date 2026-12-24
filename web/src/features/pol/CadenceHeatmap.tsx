import type { CadenceCell, CadenceMatrix, IntensityBucket } from "./polState";
import {
  DAY_LABELS,
  cadenceCellAriaLabel,
  intensityFill,
} from "./polState";

type Props = {
  matrix: CadenceMatrix;
  selected: { day: number; hour: number } | null;
  onSelect: (day: number, hour: number) => void;
};

const LEGEND: IntensityBucket[] = [0, 1, 2, 3, 4];

export function CadenceHeatmap({ matrix, selected, onSelect }: Props) {
  const cell = 16;
  const gap = 2;
  const labelWidth = 36;
  const width = labelWidth + 24 * (cell + gap);
  const height = 20 + 7 * (cell + gap);

  return (
    <div data-testid="pol-cadence-heatmap">
      <svg
        width="100%"
        viewBox={`0 0 ${width} ${height}`}
        role="img"
        aria-label="7 by 24 day-of-week by hour-of-day cadence heatmap"
        data-testid="pol-heatmap"
      >
        {Array.from({ length: 24 }, (_, hour) => (
          <text
            key={`h-${hour}`}
            x={labelWidth + hour * (cell + gap) + cell / 2}
            y={11}
            textAnchor="middle"
            fill="var(--text-faint)"
            fontSize="8"
            fontFamily="var(--font-mono)"
          >
            {hour % 3 === 0 ? String(hour).padStart(2, "0") : ""}
          </text>
        ))}
        {matrix.cells.map((dayCounts, day) => (
          <g key={`d-${day}`}>
            <text
              x={0}
              y={20 + day * (cell + gap) + cell * 0.75}
              fill="var(--text-muted)"
              fontSize="9"
              fontFamily="var(--font-mono)"
            >
              {DAY_LABELS[day]}
            </text>
            {dayCounts.map((entry: CadenceCell, hour: number) => {
              const isSelected =
                selected?.day === day && selected?.hour === hour;
              return (
                <rect
                  key={`${day}-${hour}`}
                  x={labelWidth + hour * (cell + gap)}
                  y={20 + day * (cell + gap)}
                  width={cell}
                  height={cell}
                  rx={2}
                  fill={intensityFill(entry.intensity)}
                  stroke={isSelected ? "var(--accent)" : "transparent"}
                  strokeWidth={isSelected ? 1.5 : 0}
                  role="button"
                  tabIndex={0}
                  aria-label={cadenceCellAriaLabel(entry)}
                  data-testid={`pol-cell-${day}-${hour}`}
                  data-count={entry.count}
                  data-intensity={entry.intensity}
                  style={{ cursor: "pointer" }}
                  onClick={() => onSelect(day, hour)}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" || event.key === " ") {
                      event.preventDefault();
                      onSelect(day, hour);
                    }
                  }}
                >
                  <title>{cadenceCellAriaLabel(entry)}</title>
                </rect>
              );
            })}
          </g>
        ))}
      </svg>
      <div
        className="mt-2 flex flex-wrap items-center gap-2 text-[10px]"
        style={{ color: "var(--text-muted)" }}
        data-testid="pol-heatmap-legend"
      >
        <span>Intensity</span>
        {LEGEND.map((bucket) => (
          <span key={bucket} className="inline-flex items-center gap-1">
            <span
              className="inline-block h-2.5 w-2.5 rounded-[2px]"
              style={{ background: intensityFill(bucket) }}
              data-testid={`pol-legend-${bucket}`}
            />
            {bucket}
          </span>
        ))}
      </div>
    </div>
  );
}
