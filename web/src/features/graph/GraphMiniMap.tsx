import type { LayoutPoint } from "./layout";
import { layoutBounds } from "./layout";

type Props = {
  positions: Map<string, LayoutPoint>;
  pan: { x: number; y: number };
  zoom: number;
  width: number;
  height: number;
  selectedNodeId: string | null;
  onSelectNode: (id: string) => void;
};

const MAP_W = 168;
const MAP_H = 112;
const PAD = 8;

export function GraphMiniMap({
  positions,
  pan,
  zoom,
  width,
  height,
  selectedNodeId,
  onSelectNode,
}: Props) {
  const bounds = layoutBounds(positions);
  if (!bounds || positions.size === 0) {
    return null;
  }
  const spanX = Math.max(bounds.maxX - bounds.minX, 1);
  const spanY = Math.max(bounds.maxY - bounds.minY, 1);
  const scale = Math.min((MAP_W - PAD * 2) / spanX, (MAP_H - PAD * 2) / spanY);
  const project = (point: LayoutPoint): LayoutPoint => ({
    x: PAD + (point.x - bounds.minX) * scale,
    y: PAD + (point.y - bounds.minY) * scale,
  });
  const viewX = (-pan.x / zoom - bounds.minX) * scale + PAD;
  const viewY = (-pan.y / zoom - bounds.minY) * scale + PAD;
  const viewW = (width / zoom) * scale;
  const viewH = (height / zoom) * scale;

  const clip = (value: number, min: number, max: number): number =>
    Math.min(max, Math.max(min, value));
  const clippedX = clip(viewX, 0, MAP_W);
  const clippedY = clip(viewY, 0, MAP_H);
  const clippedW = Math.max(0, clip(viewX + Math.max(viewW, 4), 0, MAP_W) - clippedX);
  const clippedH = Math.max(0, clip(viewY + Math.max(viewH, 4), 0, MAP_H) - clippedY);

  return (
    <svg
      width={MAP_W}
      height={MAP_H}
      overflow="hidden"
      className="absolute bottom-3 right-3 rounded-[3px] border"
      style={{ borderColor: "var(--border)", background: "color-mix(in srgb, var(--bg-1) 92%, black)" }}
      data-testid="graph-minimap"
      aria-label="Graph mini-map"
    >
      {[...positions.entries()]
        .sort((left, right) => left[0].localeCompare(right[0]))
        .map(([id, point]) => {
          const projected = project(point);
          return (
            <circle
              key={id}
              cx={projected.x}
              cy={projected.y}
              r={selectedNodeId === id ? 3.2 : 2.2}
              fill={selectedNodeId === id ? "var(--accent)" : "var(--text-muted)"}
              style={{ cursor: "pointer" }}
              onClick={(event) => {
                event.stopPropagation();
                onSelectNode(id);
              }}
            />
          );
        })}
      <rect
        x={clippedX}
        y={clippedY}
        width={clippedW}
        height={clippedH}
        fill="none"
        stroke="var(--accent)"
        strokeWidth={1}
        data-testid="graph-minimap-viewport"
      />
    </svg>
  );
}
