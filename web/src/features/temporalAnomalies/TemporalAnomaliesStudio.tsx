import { useCallback, useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import type {
  Marking,
  TemporalAnomaly,
  TemporalAnomalyBucket,
  TemporalAnomalyKind,
  TemporalAnomalySeverity,
  TemporalAnomalyView,
} from "../../api/types";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import {
  ANOMALY_KINDS,
  ANOMALY_SEVERITIES,
  CHART_HEIGHT,
  CHART_WIDTH,
  MAX_ANOMALY_WINDOW,
  MIN_ANOMALY_WINDOW,
  buildAnomalyChartBars,
  createInitialTemporalAnomaliesState,
  downloadTemporalAnomaliesExport,
  filterAnomalies,
  formatTemporalAnomaliesCsv,
  formatTemporalAnomaliesJson,
  formatTemporalAnomaliesMarkdown,
  patchTemporalAnomaliesState,
  provenanceBadges,
  temporalAnomaliesExportFilename,
  toTemporalAnomalyQuery,
  type TemporalAnomaliesUiState,
} from "./temporalAnomaliesState";

type Props = {
  client: ApiClient;
  caseId: string;
  caseMarking?: Marking;
  asOf?: string;
  knownAt?: string;
  selectedEntityId: string | null;
  onSelectEntity: (entityId: string) => void;
  onOpenDossier360: (entityId: string) => void;
  onOpenEgoNetwork: (entityId: string) => void;
  onOpenTimeline: () => void;
  onOpenTemporalReplay: () => void;
};

const BUCKET_CHOICES: TemporalAnomalyBucket[] = ["hour", "day", "week"];
const MARKING_CHOICES: Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];
const CONTROL =
  "rounded-[3px] border px-2 py-1 text-[12px] bg-transparent";

export function TemporalAnomaliesStudio({
  client,
  caseId,
  caseMarking = "tlp:clear",
  asOf = "",
  knownAt = "",
  selectedEntityId,
  onSelectEntity,
  onOpenDossier360,
  onOpenEgoNetwork,
  onOpenTimeline,
  onOpenTemporalReplay,
}: Props) {
  const [ui, setUi] = useState<TemporalAnomaliesUiState>(() =>
    createInitialTemporalAnomaliesState(caseMarking),
  );
  const [view, setView] = useState<TemporalAnomalyView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [hoverBucket, setHoverBucket] = useState<string | null>(null);

  const patch = useCallback((partial: Partial<TemporalAnomaliesUiState>) => {
    setUi((current) => patchTemporalAnomaliesState(current, partial));
  }, []);

  const load = useCallback(async () => {
    const query = toTemporalAnomalyQuery(ui, {
      markingCeiling: caseMarking,
      asOf: asOf.trim() || undefined,
      knownAt: knownAt.trim() || undefined,
    });
    setBusy(true);
    setError(null);
    try {
      const next = await client.getTemporalAnomaliesStudio(caseId, query);
      setView(next);
    } catch (err) {
      setView(null);
      setError(err instanceof Error ? err.message : "anomaly detection failed");
    } finally {
      setBusy(false);
    }
  }, [asOf, caseId, caseMarking, client, knownAt, ui]);

  useEffect(() => {
    void load();
  }, [load]);

  const visibleAnomalies = useMemo(
    () => (view ? filterAnomalies(view.anomalies, ui) : []),
    [ui, view],
  );
  const selected = visibleAnomalies.find((row) => row.id === ui.selectedAnomalyId)
    ?? visibleAnomalies[0]
    ?? null;
  const bars = useMemo(
    () => (view ? buildAnomalyChartBars(view, ui.selectedBucketStart) : []),
    [ui.selectedBucketStart, view],
  );
  const hoverStats = view?.buckets.find(
    (bucket) => bucket.bucket_start === (hoverBucket ?? ui.selectedBucketStart),
  );

  return (
    <div className="flex h-full min-h-0 flex-col" data-testid="temporal-anomalies-studio">
      <div
        className="flex flex-wrap items-center gap-2 border-b px-3 py-2"
        style={{ borderColor: "var(--border)" }}
      >
        <strong className="text-[13px]">Temporal Anomalies</strong>
        {BUCKET_CHOICES.map((bucket) => (
          <button
            key={bucket}
            type="button"
            className={CONTROL}
            style={{
              borderColor: ui.bucket === bucket ? "var(--accent)" : "var(--border)",
            }}
            onClick={() => patch({ bucket })}
            data-testid={`temporal-anomalies-bucket-${bucket}`}
          >
            {bucket === "hour" ? "Hour" : bucket === "day" ? "Day" : "Week"}
          </button>
        ))}
        <label className="flex items-center gap-1 text-[11px]">
          Window
          <input
            type="number"
            min={MIN_ANOMALY_WINDOW}
            max={MAX_ANOMALY_WINDOW}
            value={ui.window}
            onChange={(event) => patch({ window: Number(event.target.value) })}
            className={CONTROL}
            data-testid="temporal-anomalies-window"
          />
        </label>
        <label className="flex items-center gap-1 text-[11px]">
          Z
          <input
            type="number"
            min={1.5}
            max={6}
            step={0.1}
            value={ui.zThreshold}
            onChange={(event) => patch({ zThreshold: Number(event.target.value) })}
            className={CONTROL}
            data-testid="temporal-anomalies-z"
          />
        </label>
        <label className="flex items-center gap-1 text-[11px]">
          Min events
          <input
            type="number"
            min={1}
            max={100}
            value={ui.minEvents}
            onChange={(event) => patch({ minEvents: Number(event.target.value) })}
            className={CONTROL}
            data-testid="temporal-anomalies-min-events"
          />
        </label>
        <select
          className={CONTROL}
          value={ui.kindFilter}
          onChange={(event) =>
            patch({ kindFilter: event.target.value as TemporalAnomalyKind | "all" })
          }
          data-testid="temporal-anomalies-kind-filter"
        >
          <option value="all">All kinds</option>
          {ANOMALY_KINDS.map((kind) => (
            <option key={kind} value={kind}>
              {kind}
            </option>
          ))}
        </select>
        <select
          className={CONTROL}
          value={ui.severityFilter}
          onChange={(event) =>
            patch({
              severityFilter: event.target.value as TemporalAnomalySeverity | "all",
            })
          }
          data-testid="temporal-anomalies-severity-filter"
        >
          <option value="all">All severities</option>
          {ANOMALY_SEVERITIES.map((severity) => (
            <option key={severity} value={severity}>
              {severity}
            </option>
          ))}
        </select>
        <select
          className={CONTROL}
          value={ui.provenanceFilter}
          onChange={(event) =>
            patch({
              provenanceFilter: event.target.value as TemporalAnomaliesUiState["provenanceFilter"],
            })
          }
          data-testid="temporal-anomalies-provenance-filter"
        >
          <option value="all">All provenance</option>
          <option value="COL">COL</option>
          <option value="EXT">EXT</option>
          <option value="ANL">ANL</option>
          <option value="AI">AI</option>
        </select>
        <select
          className={CONTROL}
          value={ui.entityKindFilter}
          onChange={(event) => patch({ entityKindFilter: event.target.value })}
          data-testid="temporal-anomalies-entity-kind-filter"
        >
          <option value="">All entity kinds</option>
          {(view?.available_entity_kinds ?? []).map((kind) => (
            <option key={kind} value={kind}>
              {kind}
            </option>
          ))}
        </select>
        <select
          className={CONTROL}
          value={ui.markingCeiling || caseMarking}
          onChange={(event) => patch({ markingCeiling: event.target.value as Marking })}
          data-testid="temporal-anomalies-marking"
        >
          {MARKING_CHOICES.map((marking) => (
            <option key={marking} value={marking}>
              {marking}
            </option>
          ))}
        </select>
        {view && (
          <>
            <button
              type="button"
              className={CONTROL}
              style={{ borderColor: "var(--border)" }}
              onClick={() =>
                downloadTemporalAnomaliesExport(
                  formatTemporalAnomaliesJson(view),
                  temporalAnomaliesExportFilename(caseId, "json"),
                  "application/json",
                )
              }
              data-testid="temporal-anomalies-export-json"
            >
              JSON
            </button>
            <button
              type="button"
              className={CONTROL}
              style={{ borderColor: "var(--border)" }}
              onClick={() =>
                downloadTemporalAnomaliesExport(
                  formatTemporalAnomaliesCsv(view),
                  temporalAnomaliesExportFilename(caseId, "csv"),
                  "text/csv",
                )
              }
              data-testid="temporal-anomalies-export-csv"
            >
              CSV
            </button>
            <button
              type="button"
              className={CONTROL}
              style={{ borderColor: "var(--border)" }}
              onClick={() =>
                downloadTemporalAnomaliesExport(
                  formatTemporalAnomaliesMarkdown(view),
                  temporalAnomaliesExportFilename(caseId, "md"),
                  "text/markdown",
                )
              }
              data-testid="temporal-anomalies-export-md"
            >
              Markdown
            </button>
          </>
        )}
      </div>
      {error && (
        <div className="px-3 py-2 text-[12px]" style={{ color: "var(--danger)" }} data-testid="temporal-anomalies-error">
          {error}
        </div>
      )}
      {busy && !view && (
        <div className="px-3 py-2 text-[12px]" data-testid="temporal-anomalies-loading">
          Detecting anomalies…
        </div>
      )}
      {view && (
        <div className="grid min-h-0 flex-1 grid-cols-[minmax(0,1.4fr)_minmax(280px,0.8fr)]">
          <div className="flex min-h-0 flex-col border-r" style={{ borderColor: "var(--border)" }}>
            <div className="px-3 py-2 text-[11px]" data-testid="temporal-anomalies-kpis">
              {view.summary.anomaly_count} anomalies · peak z {view.summary.peak_z_score} ·{" "}
              {view.summary.total_count} records
            </div>
            <svg
              width="100%"
              viewBox={`0 0 ${CHART_WIDTH} ${CHART_HEIGHT}`}
              role="img"
              aria-label="Activity and z-score anomaly timeline"
              data-testid="temporal-anomalies-chart"
            >
              {bars.map((bar) => (
                <rect
                  key={bar.bucketStart}
                  x={bar.x}
                  y={bar.y}
                  width={bar.width}
                  height={Math.max(bar.height, 1)}
                  fill={
                    bar.anomalyCount > 0
                      ? "var(--danger)"
                      : bar.selected
                        ? "var(--accent)"
                        : "var(--text-muted)"
                  }
                  opacity={bar.selected ? 1 : 0.75}
                  onMouseEnter={() => setHoverBucket(bar.bucketStart)}
                  onMouseLeave={() => setHoverBucket(null)}
                  onClick={() =>
                    patch({
                      selectedBucketStart:
                        ui.selectedBucketStart === bar.bucketStart ? null : bar.bucketStart,
                    })
                  }
                  data-testid={`temporal-anomalies-bar-${bar.bucketStart}`}
                />
              ))}
            </svg>
            {hoverStats && (
              <div className="px-3 pb-2 text-[11px]" data-testid="temporal-anomalies-bucket-stats">
                {hoverStats.bucket_start}: observed {hoverStats.total_count} vs baseline{" "}
                {hoverStats.baseline_mean} · z {hoverStats.z_score} · events {hoverStats.event_count}{" "}
                · links {hoverStats.relationship_count} · evidence {hoverStats.evidence_count}
              </div>
            )}
            <div className="min-h-0 flex-1 overflow-auto px-3 pb-3" data-testid="temporal-anomalies-feed">
              {visibleAnomalies.length === 0 && (
                <div className="text-[12px]" data-testid="temporal-anomalies-empty">
                  No anomalies in the current filter.
                </div>
              )}
              {visibleAnomalies.map((anomaly) => (
                <button
                  key={anomaly.id}
                  type="button"
                  className="mb-2 w-full rounded-[3px] border px-2 py-2 text-left text-[12px]"
                  style={{
                    borderColor:
                      selected?.id === anomaly.id ? "var(--accent)" : "var(--border)",
                  }}
                  onClick={() => patch({ selectedAnomalyId: anomaly.id })}
                  data-testid={`temporal-anomalies-row-${anomaly.id}`}
                >
                  <div className="flex items-center justify-between gap-2">
                    <span>
                      {anomaly.severity} · {anomaly.kind}
                    </span>
                    <span>z {anomaly.z_score}</span>
                  </div>
                  <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                    {anomaly.explanation}
                  </div>
                </button>
              ))}
            </div>
          </div>
          <aside className="min-h-0 overflow-auto p-3" data-testid="temporal-anomalies-inspector">
            {selected ? (
              <AnomalyInspector
                anomaly={selected}
                selectedEntityId={selectedEntityId}
                onSelectEntity={onSelectEntity}
                onOpenDossier360={onOpenDossier360}
                onOpenEgoNetwork={onOpenEgoNetwork}
                onOpenTimeline={onOpenTimeline}
                onOpenTemporalReplay={onOpenTemporalReplay}
              />
            ) : (
              <div className="text-[12px]">Select an anomaly to inspect forensic math.</div>
            )}
          </aside>
        </div>
      )}
    </div>
  );
}

function AnomalyInspector({
  anomaly,
  selectedEntityId,
  onSelectEntity,
  onOpenDossier360,
  onOpenEgoNetwork,
  onOpenTimeline,
  onOpenTemporalReplay,
}: {
  anomaly: TemporalAnomaly;
  selectedEntityId: string | null;
  onSelectEntity: (entityId: string) => void;
  onOpenDossier360: (entityId: string) => void;
  onOpenEgoNetwork: (entityId: string) => void;
  onOpenTimeline: () => void;
  onOpenTemporalReplay: () => void;
}) {
  const pivotId = anomaly.entity_ids[0] ?? selectedEntityId;
  return (
    <div className="flex flex-col gap-2 text-[12px]">
      <strong>{anomaly.kind}</strong>
      <div>{anomaly.explanation}</div>
      <div>
        Observed {anomaly.observed_count} vs baseline {anomaly.baseline_mean} ±{" "}
        {anomaly.baseline_stddev} (z {anomaly.z_score})
      </div>
      <div>
        Window {anomaly.bucket_start} → {anomaly.bucket_end}
      </div>
      <div className="flex flex-wrap gap-1" data-testid="temporal-anomalies-provenance">
        {provenanceBadges(anomaly.provenance_mix).map((badge) => (
          <ProvenanceBadge
            key={badge}
            provenance={badge === "COL" ? "collected" : badge === "EXT" ? "external" : badge === "AI" ? "agent" : "analyst"}
          />
        ))}
      </div>
      <div>Entities: {anomaly.entity_ids.join(", ") || "—"}</div>
      <div>Events: {anomaly.event_ids.join(", ") || "—"}</div>
      <div>Relationships: {anomaly.relationship_ids.join(", ") || "—"}</div>
      <div className="flex flex-wrap gap-2">
        <button
          type="button"
          className={CONTROL}
          disabled={!pivotId}
          onClick={() => pivotId && onOpenDossier360(pivotId)}
          data-testid="temporal-anomalies-open-dossier"
        >
          Dossier 360
        </button>
        <button
          type="button"
          className={CONTROL}
          disabled={!pivotId}
          onClick={() => pivotId && onOpenEgoNetwork(pivotId)}
          data-testid="temporal-anomalies-open-ego"
        >
          Ego Net
        </button>
        <button
          type="button"
          className={CONTROL}
          onClick={onOpenTimeline}
          data-testid="temporal-anomalies-open-timeline"
        >
          Timeline
        </button>
        <button
          type="button"
          className={CONTROL}
          onClick={onOpenTemporalReplay}
          data-testid="temporal-anomalies-open-replay"
        >
          Temporal Replay
        </button>
        {pivotId && (
          <button
            type="button"
            className={CONTROL}
            onClick={() => onSelectEntity(pivotId)}
            data-testid="temporal-anomalies-select-entity"
          >
            Select entity
          </button>
        )}
      </div>
    </div>
  );
}
