import { useMemo, useState } from "react";
import type {
  CaseEvent,
  Entity,
  Finding,
  ProvenanceBadgeCode,
  Source,
  TimelineRecordType,
} from "../../api/types";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import { formatTimestamp } from "../../lib/format";
import {
  buildHistogramBuckets,
  buildTimelineItems,
  filterTimelineItems,
  toggleFilterValue,
  type TimelineFilters,
} from "./buildTimeline";
import { TimelineHistogram } from "./TimelineHistogram";

const RECORD_TYPES: TimelineRecordType[] = ["event", "finding", "source"];
const PROVENANCES: ProvenanceBadgeCode[] = ["COL", "EXT", "ANL", "AI"];

type Props = {
  events: CaseEvent[];
  findings: Finding[];
  sources: Source[];
  entities: Entity[];
  onSelectEntity: (entityId: string) => void;
  onInspectGraphAsOf: (isoTimestamp: string) => void;
  onAddFinding?: () => void;
};

export function TimelineView({
  events,
  findings,
  sources,
  entities,
  onSelectEntity,
  onInspectGraphAsOf,
  onAddFinding,
}: Props) {
  const [filters, setFilters] = useState<TimelineFilters>({
    recordTypes: new Set(),
    provenances: new Set(),
    start: null,
    end: null,
  });

  const allItems = useMemo(
    () => buildTimelineItems({ events, findings, sources }),
    [events, findings, sources],
  );
  const filtered = useMemo(
    () => filterTimelineItems(allItems, filters),
    [allItems, filters],
  );
  const buckets = useMemo(() => buildHistogramBuckets(allItems), [allItems]);
  const firstEntityId = entities[0]?.id ?? null;

  return (
    <div className="scroll-thin flex h-full flex-col overflow-auto p-4 animate-fade-rise" data-testid="timeline-view">
      <div className="mb-3 flex flex-wrap items-start justify-between gap-3">
        <div>
          <div className="text-[10px] uppercase tracking-[0.16em]" style={{ color: "var(--text-faint)" }}>
            Chronological Timeline
          </div>
          <h1 className="mt-1 text-[20px] font-semibold tracking-tight">Unified case stream</h1>
          <p className="mt-1 max-w-2xl text-[12px]" style={{ color: "var(--text-muted)" }}>
            Events, findings, and sources merged by timestamp. Filter by density, type, or provenance.
          </p>
        </div>
        {onAddFinding && (
          <button
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
            onClick={onAddFinding}
            data-testid="timeline-add-finding"
          >
            + Add Finding
          </button>
        )}
      </div>

      <div
        className="mb-3 rounded-[3px] border p-3"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      >
        <TimelineHistogram
          buckets={buckets}
          selectedStartMs={filters.start ? Date.parse(filters.start) : null}
          selectedEndMs={filters.end ? Date.parse(filters.end) : null}
          onSelectBucket={(bucket) => {
            setFilters((current) => ({
              ...current,
              start: new Date(bucket.startMs).toISOString(),
              end: new Date(Math.max(bucket.endMs - 1, bucket.startMs)).toISOString(),
            }));
          }}
        />
        <div className="mt-3 flex flex-wrap items-end gap-2">
          <label className="text-[11px]" style={{ color: "var(--text-muted)" }}>
            Start
            <input
              type="datetime-local"
              className="ml-1 rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
              style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
              value={toLocalInput(filters.start)}
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  start: fromLocalInput(event.target.value),
                }))
              }
              data-testid="timeline-start"
            />
          </label>
          <label className="text-[11px]" style={{ color: "var(--text-muted)" }}>
            End
            <input
              type="datetime-local"
              className="ml-1 rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
              style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
              value={toLocalInput(filters.end)}
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  end: fromLocalInput(event.target.value),
                }))
              }
              data-testid="timeline-end"
            />
          </label>
          <button
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", color: "var(--text-faint)" }}
            onClick={() =>
              setFilters({
                recordTypes: new Set(),
                provenances: new Set(),
                start: null,
                end: null,
              })
            }
            data-testid="timeline-clear-filters"
          >
            Clear filters
          </button>
        </div>
      </div>

      <div className="mb-3 flex flex-wrap gap-2">
        {RECORD_TYPES.map((type) => {
          const active = filters.recordTypes.has(type);
          return (
            <button
              key={type}
              type="button"
              className="rounded-[3px] border px-2 py-1 text-[11px] uppercase tracking-wide"
              style={{
                borderColor: active ? "var(--accent)" : "var(--border)",
                background: active ? "var(--accent-soft)" : "transparent",
                color: active ? "var(--text)" : "var(--text-muted)",
              }}
              onClick={() =>
                setFilters((current) => ({
                  ...current,
                  recordTypes: toggleFilterValue(current.recordTypes, type),
                }))
              }
              data-testid={`filter-type-${type}`}
            >
              {type}
            </button>
          );
        })}
        <span className="mx-1 self-center text-[10px]" style={{ color: "var(--text-faint)" }}>
          |
        </span>
        {PROVENANCES.map((code) => {
          const active = filters.provenances.has(code);
          return (
            <button
              key={code}
              type="button"
              className="rounded-[3px] border px-2 py-1 text-[11px] mono"
              style={{
                borderColor: active ? "var(--accent)" : "var(--border)",
                background: active ? "var(--accent-soft)" : "transparent",
                color: active ? "var(--text)" : "var(--text-muted)",
              }}
              onClick={() =>
                setFilters((current) => ({
                  ...current,
                  provenances: toggleFilterValue(current.provenances, code),
                }))
              }
              data-testid={`filter-prov-${code}`}
            >
              {code}
            </button>
          );
        })}
      </div>

      <ul className="space-y-2" data-testid="timeline-stream">
        {filtered.length === 0 && (
          <li className="text-[12px]" style={{ color: "var(--text-faint)" }}>
            No timeline records in the current filter window.
          </li>
        )}
        {filtered.map((item) => (
          <li
            key={item.id}
            className="rounded-[3px] border px-3 py-2"
            style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
            data-testid={`timeline-item-${item.recordType}`}
          >
            <div className="flex flex-wrap items-center gap-2">
              <span className="mono text-[10px] uppercase" style={{ color: "var(--text-faint)" }}>
                {item.recordType}
              </span>
              <ProvenanceBadge provenance={item.provenance} />
              <span className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                {formatTimestamp(item.timestamp)}
              </span>
            </div>
            <div className="mt-1 text-[13px] font-medium">{item.title}</div>
            <div className="mt-0.5 text-[11px]" style={{ color: "var(--text-muted)" }}>
              {item.summary}
            </div>
            <div className="mt-2 flex flex-wrap gap-2">
              <button
                type="button"
                className="rounded-[3px] border px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
                onClick={() => {
                  if (firstEntityId) {
                    onSelectEntity(firstEntityId);
                  }
                }}
                data-testid="timeline-open-inspector"
              >
                Open Inspector
              </button>
              <button
                type="button"
                className="rounded-[3px] border px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--accent)", color: "var(--accent)" }}
                onClick={() => onInspectGraphAsOf(item.timestamp)}
                data-testid="timeline-inspect-asof"
              >
                Inspect Graph As-Of
              </button>
            </div>
          </li>
        ))}
      </ul>
    </div>
  );
}

function toLocalInput(iso: string | null): string {
  if (!iso) {
    return "";
  }
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) {
    return "";
  }
  const pad = (value: number): string => String(value).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

function fromLocalInput(value: string): string | null {
  const trimmed = value.trim();
  if (!trimmed) {
    return null;
  }
  const date = new Date(trimmed);
  if (Number.isNaN(date.getTime())) {
    return null;
  }
  return date.toISOString();
}
