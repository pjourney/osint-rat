/** @deprecated Prefer `CadenceHeatmap` from `features/pol`. Kept for intel barrel compatibility. */
import type { CadenceMatrix } from "../pol/polState";
import { buildCadenceMatrix } from "../pol/polState";
import { CadenceHeatmap } from "../pol/CadenceHeatmap";

type Props = {
  hourOfWeek: number[][];
  onHover?: (day: number, hour: number, count: number) => void;
};

/** Legacy 7×24 heatmap adapter used by older intel tests. */
export function ActivityHeatmap({ hourOfWeek, onHover }: Props) {
  const matrix: CadenceMatrix = buildCadenceMatrix({
    entity_id: null,
    tz_offset_minutes: 0,
    observation_count: 0,
    hour_of_day: [],
    day_of_week: [],
    hour_of_week: hourOfWeek,
    peak_hours: [],
    peak_days: [],
    active_span: null,
    cadence_entropy_bits: 0,
    quiet_gaps: [],
    bursts: [],
    analytical_lead_only: true,
  });
  return (
    <CadenceHeatmap
      matrix={matrix}
      selected={null}
      onSelect={(day, hour) => {
        const count = matrix.cells[day]?.[hour]?.count ?? 0;
        onHover?.(day, hour, count);
      }}
    />
  );
}
