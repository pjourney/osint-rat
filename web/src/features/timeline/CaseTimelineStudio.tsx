import { useCallback, useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import type {
  CaseTimelineEvent,
  CaseTimelineReport,
  Entity,
  Marking,
  TimelineHistogramBucket,
  TimelineTrack,
} from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import { formatTimestamp } from "../../lib/format";
import {
  TIMELINE_CEILING_OPTIONS,
  TIMELINE_PROVENANCE_BADGES,
  TIMELINE_TRACKS,
  TRACK_LABELS,
  buildCaseTimelineRequest,
  buildTimelineExportRows,
  clearTimeWindow,
  createInitialTimelineState,
  downloadTimelineExport,
  filterTimelineEventsClient,
  findTimelineEvent,
  formatTimelineEventsCsv,
  formatTimelineEventsJson,
  groupTimelineChronologically,
  histogramBucketSelected,
  normalizedProvenanceBadge,
  patchTimelineState,
  provenanceFilterActive,
  stackSegmentsForBucket,
  syncTimelineMarkingCeiling,
  timelineExportFilename,
  toggleTimelineProvenance,
  toggleTimelineTrack,
  trackCountFor,
  trackFilterActive,
  windowFromBucket,
  type TimelineStudioState,
} from "./timelineState";

const TRACK_BAR_FILL: Record<TimelineTrack, string> = {
  observation: "rgba(45, 114, 210, 0.72)",
  assertion: "rgba(62, 160, 110, 0.72)",
  relationship: "rgba(200, 118, 25, 0.72)",
  snapshot: "rgba(113, 87, 217, 0.72)",
  watch_trigger: "rgba(205, 66, 70, 0.72)",
  audit: "rgba(139, 152, 168, 0.72)",
};

type Props = {
  client: ApiClient;
  caseId: string;
  caseMarking?: Marking;
  entities: Entity[];
  selectedEntityId?: string | null;
  onSelectEntity: (entityId: string) => void;
  onOpenInGraph?: (entityId: string) => void;
  onHighlightInGraph?: (entityIds: string[]) => void;
  onInspectGraphAsOf?: (isoTimestamp: string) => void;
};

export function CaseTimelineStudio({
  client,
  caseId,
  caseMarking = "unmarked",
  entities,
  selectedEntityId = null,
  onSelectEntity,
  onOpenInGraph,
  onHighlightInGraph,
  onInspectGraphAsOf,
}: Props) {
  const [ui, setUi] = useState<TimelineStudioState>(() =>
    createInitialTimelineState(caseMarking),
  );
  const [report, setReport] = useState<CaseTimelineReport | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const patch = useCallback((partial: Partial<TimelineStudioState>) => {
    setUi((current) => patchTimelineState(current, partial));
  }, []);

  useEffect(() => {
    setUi((current) => syncTimelineMarkingCeiling(current, caseMarking));
  }, [caseMarking]);

  useEffect(() => {
    const nextFocus = selectedEntityId ?? "";
    setUi((current) =>
      current.entityFocusId === nextFocus
        ? current
        : patchTimelineState(current, { entityFocusId: nextFocus }),
    );
  }, [selectedEntityId]);

  const entityById = useMemo(() => {
    const map = new Map<string, Entity>();
    for (const entity of entities) {
      map.set(entity.id, entity);
    }
    return map;
  }, [entities]);

  const entityLabel = useCallback(
    (entityId: string) => {
      const entity = entityById.get(entityId);
      if (!entity) {
        return entityId.slice(0, 8);
      }
      return entity.label?.trim() || entity.value;
    },
    [entityById],
  );

  const requestOptions = useMemo(
    () =>
      buildCaseTimelineRequest({
        enabledTracks: ui.enabledTracks,
        enabledProvenance: ui.enabledProvenance,
        axis: ui.axis,
        order: ui.order,
        maxMarking: ui.maxMarking,
        entityFocusId: ui.entityFocusId,
        searchQuery: "",
        windowFrom: ui.windowFrom,
        windowTo: ui.windowTo,
        selectedEventId: null,
      }),
    [
      ui.axis,
      ui.enabledProvenance,
      ui.enabledTracks,
      ui.entityFocusId,
      ui.maxMarking,
      ui.order,
      ui.windowFrom,
      ui.windowTo,
    ],
  );

  const reload = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const next = await client.getCaseTimeline(caseId, requestOptions);
      setReport(next);
    } catch (err) {
      setReport(null);
      setError(err instanceof Error ? err.message : "timeline load failed");
    } finally {
      setBusy(false);
    }
  }, [caseId, client, requestOptions]);

  useEffect(() => {
    void reload();
  }, [reload]);

  const filteredEvents = useMemo(() => {
    if (!report) {
      return [];
    }
    return filterTimelineEventsClient(report.events, ui);
  }, [report, ui]);

  const groups = useMemo(
    () => groupTimelineChronologically(filteredEvents, ui.order),
    [filteredEvents, ui.order],
  );

  const selectedEvent = useMemo(
    () => findTimelineEvent(report, ui.selectedEventId),
    [report, ui.selectedEventId],
  );

  const exportFiltered = useCallback(() => {
    const rows = buildTimelineExportRows(filteredEvents);
    return rows;
  }, [filteredEvents]);

  const onExportCsv = () => {
    const rows = exportFiltered();
    const content = formatTimelineEventsCsv(rows);
    downloadTimelineExport(
      content,
      timelineExportFilename(caseId, "csv"),
      "text/csv;charset=utf-8",
    );
  };

  const onExportJson = () => {
    const rows = exportFiltered();
    const content = formatTimelineEventsJson(rows);
    downloadTimelineExport(
      content,
      timelineExportFilename(caseId, "json"),
      "application/json;charset=utf-8",
    );
  };

  const openGraphForEvent = (event: CaseTimelineEvent) => {
    const ids = event.entity_ids;
    if (ids.length === 0) {
      return;
    }
    if (onHighlightInGraph) {
      onHighlightInGraph(ids);
      return;
    }
    const first = ids[0];
    if (first && onOpenInGraph) {
      onOpenInGraph(first);
    }
  };

  const trackCounts = report?.track_counts;

  return (
    <div
      className="scroll-thin flex h-full flex-col overflow-auto p-4 animate-fade-rise"
      data-testid="case-timeline-studio"
    >
      <div className="mb-3 flex flex-wrap items-start justify-between gap-3">
        <div>
          <div
            className="text-[10px] uppercase tracking-[0.16em]"
            style={{ color: "var(--text-faint)" }}
          >
            Unified Case Timeline
          </div>
          <h1 className="mt-1 text-[20px] font-semibold tracking-tight">Timeline studio</h1>
          <p className="mt-1 max-w-2xl text-[12px]" style={{ color: "var(--text-muted)" }}>
            Multi-track bi-temporal stream from the investigation API — observations, assertions,
            relationships, snapshots, watch triggers, and audit.
          </p>
        </div>
        <div className="flex flex-wrap gap-2">
          <button
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
            onClick={onExportCsv}
            data-testid="timeline-export-csv"
          >
            Export CSV
          </button>
          <button
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
            onClick={onExportJson}
            data-testid="timeline-export-json"
          >
            Export JSON
          </button>
        </div>
      </div>

      {error && (
        <div
          className="mb-3 rounded-[3px] border px-3 py-2 text-[12px]"
          style={{ borderColor: "var(--danger)", color: "var(--danger)" }}
          data-testid="timeline-error"
        >
          {error}
        </div>
      )}

      <div
        className="mb-3 rounded-[3px] border p-3"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      >
        <StackedTimelineHistogram
          buckets={report?.buckets ?? []}
          windowFrom={ui.windowFrom}
          windowTo={ui.windowTo}
          onSelectBucket={(bucket) => {
            const window = windowFromBucket(bucket);
            patch({ windowFrom: window.from, windowTo: window.to });
          }}
        />
        <div className="mt-2 flex flex-wrap items-center gap-2">
          {(ui.windowFrom || ui.windowTo) && (
            <button
              type="button"
              className="rounded-[3px] border px-2 py-1 text-[11px]"
              style={{ borderColor: "var(--accent)", color: "var(--accent)" }}
              onClick={() => setUi((current) => clearTimeWindow(current))}
              data-testid="timeline-reset-window"
            >
              Reset window
            </button>
          )}
          {report?.truncated && (
            <span className="text-[11px]" style={{ color: "var(--text-faint)" }}>
              Showing {report.events.length} of {report.total_matching} (limit {report.limit})
            </span>
          )}
          {busy && (
            <span className="text-[11px]" style={{ color: "var(--text-faint)" }}>
              Loading…
            </span>
          )}
        </div>
      </div>

      <div
        className="mb-3 flex flex-wrap gap-2 rounded-[3px] border p-3"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      >
        {TIMELINE_TRACKS.map((track) => {
          const active = trackFilterActive(ui, track);
          const count = trackCounts ? trackCountFor(trackCounts, track) : 0;
          return (
            <button
              key={track}
              type="button"
              className="rounded-[3px] border px-2 py-1 text-[11px]"
              style={{
                borderColor: active ? "var(--accent)" : "var(--border)",
                background: active ? "var(--accent-soft)" : "transparent",
                color: active ? "var(--text)" : "var(--text-muted)",
              }}
              onClick={() => setUi((current) => toggleTimelineTrack(current, track))}
              data-testid={`timeline-track-${track}`}
            >
              {TRACK_LABELS[track]}{" "}
              <span className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                {count}
              </span>
            </button>
          );
        })}
      </div>

      <div
        className="mb-3 flex flex-wrap items-end gap-3 rounded-[3px] border p-3"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      >
        <label className="text-[11px]" style={{ color: "var(--text-muted)" }}>
          Axis
          <select
            className="ml-1 rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
            value={ui.axis}
            onChange={(event) =>
              patch({ axis: event.target.value as TimelineStudioState["axis"] })
            }
            data-testid="timeline-axis"
          >
            <option value="recorded">Recorded</option>
            <option value="valid">Valid</option>
          </select>
        </label>
        <label className="text-[11px]" style={{ color: "var(--text-muted)" }}>
          Order
          <select
            className="ml-1 rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
            value={ui.order}
            onChange={(event) =>
              patch({ order: event.target.value as TimelineStudioState["order"] })
            }
            data-testid="timeline-order"
          >
            <option value="desc">Newest first</option>
            <option value="asc">Oldest first</option>
          </select>
        </label>
        <label className="text-[11px]" style={{ color: "var(--text-muted)" }}>
          TLP ceiling
          <select
            className="ml-1 rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
            value={ui.maxMarking}
            onChange={(event) =>
              patch({ maxMarking: event.target.value as Marking | "" })
            }
            data-testid="timeline-ceiling"
          >
            <option value="">No ceiling</option>
            {TIMELINE_CEILING_OPTIONS.map((marking) => (
              <option key={marking} value={marking}>
                {marking}
              </option>
            ))}
          </select>
        </label>
        <label className="min-w-[12rem] flex-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
          Text filter
          <input
            type="search"
            className="mt-1 w-full rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
            value={ui.searchQuery}
            onChange={(event) => patch({ searchQuery: event.target.value })}
            placeholder="Title, summary, entity id…"
            data-testid="timeline-search"
          />
        </label>
        <label className="min-w-[10rem] text-[11px]" style={{ color: "var(--text-muted)" }}>
          Entity focus
          <input
            type="text"
            className="mt-1 w-full rounded-[3px] border bg-transparent px-2 py-1 mono text-[11px]"
            style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
            value={ui.entityFocusId}
            onChange={(event) => patch({ entityFocusId: event.target.value })}
            placeholder="Entity UUID"
            data-testid="timeline-entity-focus"
          />
        </label>
      </div>

      <div className="mb-3 flex flex-wrap gap-2">
        {TIMELINE_PROVENANCE_BADGES.map((badge) => {
          const active = provenanceFilterActive(ui, badge);
          return (
            <button
              key={badge}
              type="button"
              className="rounded-[3px] border px-2 py-1 text-[11px] mono"
              style={{
                borderColor: active ? "var(--accent)" : "var(--border)",
                background: active ? "var(--accent-soft)" : "transparent",
                color: active ? "var(--text)" : "var(--text-muted)",
              }}
              onClick={() =>
                setUi((current) => toggleTimelineProvenance(current, badge))
              }
              data-testid={`timeline-prov-${badge}`}
            >
              {badge}
            </button>
          );
        })}
      </div>

      <div className="flex min-h-0 flex-1 gap-3">
        <div className="min-w-0 flex-1 space-y-4" data-testid="timeline-stream">
          {groups.length === 0 && !busy && (
            <div className="text-[12px]" style={{ color: "var(--text-faint)" }}>
              No timeline events match the current filters.
            </div>
          )}
          {groups.map((group) => (
            <section key={group.dayKey}>
              <header
                className="mb-2 text-[10px] uppercase tracking-[0.14em]"
                style={{ color: "var(--text-faint)" }}
              >
                {group.label}
              </header>
              <ul className="space-y-2">
                {group.events.map((event) => (
                  <TimelineEventRow
                    key={event.id}
                    event={event}
                    selected={ui.selectedEventId === event.id}
                    entityLabel={entityLabel}
                    onSelect={() => patch({ selectedEventId: event.id })}
                  />
                ))}
              </ul>
            </section>
          ))}
        </div>

        {selectedEvent && (
          <aside
            className="w-[min(100%,22rem)] shrink-0 rounded-[3px] border p-3"
            style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
            data-testid="timeline-forensics"
          >
            <p
              className="text-[10px] uppercase tracking-[0.16em]"
              style={{ color: "var(--text-faint)" }}
            >
              Event forensics
            </p>
            <h2 className="mt-1 text-[14px] font-semibold">{selectedEvent.title}</h2>
            <p className="mt-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
              {selectedEvent.summary}
            </p>
            <dl className="mt-3 space-y-2 text-[11px]">
              <ForensicsRow label="Track" value={TRACK_LABELS[selectedEvent.track]} />
              <ForensicsRow
                label="Timestamp"
                value={formatTimestamp(selectedEvent.timestamp)}
              />
              <ForensicsRow
                label="Recorded at"
                value={formatTimestamp(selectedEvent.recorded_at)}
              />
              <ForensicsRow
                label="Valid from"
                value={
                  selectedEvent.valid_from
                    ? formatTimestamp(selectedEvent.valid_from)
                    : "—"
                }
              />
              <ForensicsRow
                label="Valid to"
                value={
                  selectedEvent.valid_to ? formatTimestamp(selectedEvent.valid_to) : "—"
                }
              />
              <ForensicsRow label="Clock" value={selectedEvent.timestamp_kind} />
              <ForensicsRow label="Marking" value={selectedEvent.marking} />
              {selectedEvent.source_id && (
                <ForensicsRow label="Source" value={selectedEvent.source_id} mono />
              )}
            </dl>
            {Object.keys(selectedEvent.metadata).length > 0 && (
              <div className="mt-3">
                <p className="text-[10px] uppercase" style={{ color: "var(--text-faint)" }}>
                  Metadata
                </p>
                <ul className="mt-1 space-y-1 text-[10px] mono">
                  {Object.entries(selectedEvent.metadata).map(([key, value]) => (
                    <li key={key}>
                      <span style={{ color: "var(--text-faint)" }}>{key}: </span>
                      {value}
                    </li>
                  ))}
                </ul>
              </div>
            )}
            <div className="mt-3 flex flex-wrap gap-2">
              {selectedEvent.entity_ids.map((entityId) => (
                <button
                  key={entityId}
                  type="button"
                  className="rounded-[3px] border px-2 py-1 text-[10px]"
                  style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
                  onClick={() => onSelectEntity(entityId)}
                  data-testid={`timeline-inspect-${entityId}`}
                >
                  Inspect {entityLabel(entityId)}
                </button>
              ))}
              <button
                type="button"
                className="rounded-[3px] border px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--accent)", color: "var(--accent)" }}
                disabled={selectedEvent.entity_ids.length === 0}
                onClick={() => openGraphForEvent(selectedEvent)}
                data-testid="timeline-open-graph"
              >
                Open in graph
              </button>
              {onInspectGraphAsOf && (
                <button
                  type="button"
                  className="rounded-[3px] border px-2 py-1 text-[11px]"
                  style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
                  onClick={() => onInspectGraphAsOf(selectedEvent.timestamp)}
                  data-testid="timeline-inspect-asof"
                >
                  Graph as-of
                </button>
              )}
              <button
                type="button"
                className="rounded-[3px] border px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--border)", color: "var(--text-faint)" }}
                onClick={() => patch({ selectedEventId: null })}
                data-testid="timeline-close-forensics"
              >
                Close
              </button>
            </div>
          </aside>
        )}
      </div>
    </div>
  );
}

function TimelineEventRow({
  event,
  selected,
  entityLabel,
  onSelect,
}: {
  event: CaseTimelineEvent;
  selected: boolean;
  entityLabel: (id: string) => string;
  onSelect: () => void;
}) {
  const prov = normalizedProvenanceBadge(event.provenance);
  return (
    <li>
      <button
        type="button"
        className="w-full rounded-[3px] border px-3 py-2 text-left"
        style={{
          borderColor: selected ? "var(--accent)" : "var(--border)",
          background: selected ? "var(--accent-soft)" : "var(--bg-1)",
        }}
        onClick={onSelect}
        data-testid={`timeline-event-${event.id}`}
      >
        <div className="flex flex-wrap items-center gap-2">
          <span
            className="mono rounded-[2px] px-1.5 py-[1px] text-[10px] uppercase"
            style={{
              background: `${TRACK_BAR_FILL[event.track]}33`,
              color: "var(--text)",
              border: `1px solid ${TRACK_BAR_FILL[event.track]}`,
            }}
          >
            {event.track.replace("_", " ")}
          </span>
          <span className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
            {formatTimestamp(event.timestamp)}
          </span>
          {prov && <ProvenanceBadge provenance={prov} />}
          <MarkingPill marking={event.marking} />
        </div>
        <div className="mt-1 text-[13px] font-medium">{event.title}</div>
        <div className="mt-0.5 text-[11px]" style={{ color: "var(--text-muted)" }}>
          {event.summary}
        </div>
        {event.entity_ids.length > 0 && (
          <div className="mt-2 flex flex-wrap gap-1">
            {event.entity_ids.map((entityId) => (
              <span
                key={entityId}
                className="mono rounded-[2px] border px-1.5 py-[1px] text-[10px]"
                style={{ borderColor: "var(--border)", color: "var(--text-faint)" }}
              >
                {entityLabel(entityId)}
              </span>
            ))}
          </div>
        )}
      </button>
    </li>
  );
}

function ForensicsRow({
  label,
  value,
  mono = false,
}: {
  label: string;
  value: string;
  mono?: boolean;
}) {
  return (
    <div className="flex justify-between gap-2">
      <dt style={{ color: "var(--text-faint)" }}>{label}</dt>
      <dd className={mono ? "mono text-right" : "text-right"} style={{ color: "var(--text)" }}>
        {value}
      </dd>
    </div>
  );
}

function StackedTimelineHistogram({
  buckets,
  windowFrom,
  windowTo,
  onSelectBucket,
}: {
  buckets: TimelineHistogramBucket[];
  windowFrom: string | null;
  windowTo: string | null;
  onSelectBucket: (bucket: TimelineHistogramBucket) => void;
}) {
  const max = Math.max(...buckets.map((bucket) => bucket.count), 1);
  const height = 80;
  const width = Math.max(buckets.length * 20, 280);
  const barWidth = width / Math.max(buckets.length, 1);

  if (buckets.length === 0) {
    return (
      <div className="text-[11px]" style={{ color: "var(--text-faint)" }} data-testid="timeline-histogram">
        No histogram buckets yet.
      </div>
    );
  }

  return (
    <div className="w-full overflow-x-auto" data-testid="timeline-histogram">
      <svg
        role="img"
        aria-label="Stacked timeline activity histogram"
        width="100%"
        viewBox={`0 0 ${width} ${height + 20}`}
        className="min-w-full"
      >
        {buckets.map((bucket, index) => {
          const x = index * barWidth;
          const selected = histogramBucketSelected(bucket, windowFrom, windowTo);
          const segments = stackSegmentsForBucket(bucket);
          let yOffset = height;
          return (
            <g key={`${bucket.start}-${bucket.end}`}>
              {segments.map((segment) => {
                const segmentHeight = (segment.count / max) * height;
                yOffset -= segmentHeight;
                return (
                  <rect
                    key={`${bucket.start}-${segment.track}`}
                    x={x + 1}
                    y={yOffset}
                    width={Math.max(barWidth - 2, 1)}
                    height={Math.max(segmentHeight, segment.count > 0 ? 1 : 0)}
                    fill={selected ? "var(--accent)" : TRACK_BAR_FILL[segment.track]}
                    className="cursor-pointer"
                    onClick={() => onSelectBucket(bucket)}
                  />
                );
              })}
              {bucket.count === 0 && (
                <rect
                  x={x + 1}
                  y={height - 1}
                  width={Math.max(barWidth - 2, 1)}
                  height={1}
                  fill="var(--border)"
                  className="cursor-pointer"
                  onClick={() => onSelectBucket(bucket)}
                />
              )}
              <title>
                {bucket.label}: {bucket.count}
              </title>
              <rect
                x={x}
                y={0}
                width={barWidth}
                height={height}
                fill="transparent"
                className="cursor-pointer"
                onClick={() => onSelectBucket(bucket)}
                data-testid={`histogram-bucket-${index}`}
              />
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
