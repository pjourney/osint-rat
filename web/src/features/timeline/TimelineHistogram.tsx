import type { HistogramBucket } from "./buildTimeline";

type Props = {
  buckets: HistogramBucket[];
  selectedStartMs: number | null;
  selectedEndMs: number | null;
  onSelectBucket: (bucket: HistogramBucket) => void;
};

export function TimelineHistogram({
  buckets,
  selectedStartMs,
  selectedEndMs,
  onSelectBucket,
}: Props) {
  const max = Math.max(...buckets.map((bucket) => bucket.count), 1);
  const height = 72;
  const width = Math.max(buckets.length * 18, 240);
  const barWidth = width / Math.max(buckets.length, 1);

  return (
    <div className="w-full overflow-x-auto" data-testid="timeline-histogram">
      <svg
        role="img"
        aria-label="Event density histogram"
        width="100%"
        viewBox={`0 0 ${width} ${height + 18}`}
        className="min-w-full"
      >
        {buckets.map((bucket, index) => {
          const barHeight = (bucket.count / max) * height;
          const x = index * barWidth;
          const y = height - barHeight;
          const selected =
            selectedStartMs !== null &&
            selectedEndMs !== null &&
            bucket.startMs >= selectedStartMs &&
            bucket.endMs <= selectedEndMs + 1;
          return (
            <g key={`${bucket.startMs}-${bucket.endMs}`}>
              <rect
                x={x + 1}
                y={y}
                width={Math.max(barWidth - 2, 1)}
                height={Math.max(barHeight, bucket.count > 0 ? 2 : 0)}
                fill={selected ? "var(--accent)" : "rgba(45,114,210,0.45)"}
                className="cursor-pointer"
                onClick={() => onSelectBucket(bucket)}
                data-testid={`histogram-bucket-${index}`}
              >
                <title>
                  {bucket.label}: {bucket.count}
                </title>
              </rect>
            </g>
          );
        })}
        <line
          x1={0}
          y1={height + 0.5}
          x2={width}
          y2={height + 0.5}
          stroke="var(--border)"
        />
      </svg>
    </div>
  );
}
