const DAY_LABELS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

type Props = {
  hourOfWeek: number[][];
  onHover?: (day: number, hour: number, count: number) => void;
};

export function ActivityHeatmap({ hourOfWeek, onHover }: Props) {
  const rows = normalizeGrid(hourOfWeek);
  const max = Math.max(1, ...rows.flat());
  const cell = 14;
  const gap = 2;
  const labelWidth = 34;
  const width = labelWidth + 24 * (cell + gap);
  const height = 18 + 7 * (cell + gap);

  return (
    <svg
      width="100%"
      viewBox={`0 0 ${width} ${height}`}
      role="img"
      aria-label="7 by 24 UTC activity heatmap"
      data-testid="pol-heatmap"
    >
      {Array.from({ length: 24 }, (_, hour) => (
        <text
          key={`h-${hour}`}
          x={labelWidth + hour * (cell + gap) + cell / 2}
          y={10}
          textAnchor="middle"
          fill="var(--text-faint)"
          fontSize="8"
          fontFamily="var(--font-mono)"
        >
          {hour % 3 === 0 ? String(hour).padStart(2, "0") : ""}
        </text>
      ))}
      {rows.map((dayCounts, day) => (
        <g key={`d-${day}`}>
          <text
            x={0}
            y={18 + day * (cell + gap) + cell * 0.75}
            fill="var(--text-muted)"
            fontSize="9"
            fontFamily="var(--font-mono)"
          >
            {DAY_LABELS[day]}
          </text>
          {dayCounts.map((count, hour) => {
            const intensity = count / max;
            const fill =
              count === 0
                ? "rgba(36, 47, 61, 0.55)"
                : `rgba(45, 114, 210, ${0.18 + intensity * 0.72})`;
            return (
              <rect
                key={`${day}-${hour}`}
                x={labelWidth + hour * (cell + gap)}
                y={18 + day * (cell + gap)}
                width={cell}
                height={cell}
                rx={2}
                fill={fill}
                data-testid={`pol-cell-${day}-${hour}`}
                data-count={count}
                onMouseEnter={() => onHover?.(day, hour, count)}
              >
                <title>{`${DAY_LABELS[day]} ${String(hour).padStart(2, "0")}:00 UTC — ${count}`}</title>
              </rect>
            );
          })}
        </g>
      ))}
    </svg>
  );
}

function normalizeGrid(hourOfWeek: number[][]): number[][] {
  const rows: number[][] = [];
  for (let day = 0; day < 7; day += 1) {
    const source = hourOfWeek[day] ?? [];
    const row: number[] = [];
    for (let hour = 0; hour < 24; hour += 1) {
      row.push(Number(source[hour] ?? 0));
    }
    rows.push(row);
  }
  return rows;
}
