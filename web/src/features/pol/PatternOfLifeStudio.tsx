import {
  useCallback,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import type { ApiClient } from "../../api/client";
import type {
  CoOccurrenceReport,
  Entity,
  PatternOfLifeReport,
} from "../../api/types";
import { formatTimestamp } from "../../lib/format";
import { CadenceHeatmap } from "./CadenceHeatmap";
import {
  BUCKET_SIZE_OPTIONS,
  CO_OCCUR_WINDOW_OPTIONS,
  MIN_CO_OCCUR_OPTIONS,
  TZ_OFFSET_OPTIONS,
  Z_THRESHOLD_OPTIONS,
  buildCadenceMatrix,
  classifyAndSortBursts,
  clearCadenceCell,
  computePolTelemetry,
  createInitialPolUiState,
  findCadenceCell,
  formatTimezoneOffset,
  rankCoOccurrencePairs,
  selectCadenceCell,
  setPolBucketSecs,
  setPolEntityId,
  setPolMinCoOccurrences,
  setPolTzOffset,
  setPolWindowSecs,
  setPolZThreshold,
  severityTone,
  type BucketSizeOption,
  type CoOccurWindowOption,
  type MinCoOccurOption,
  type ZThresholdOption,
} from "./polState";

type Props = {
  client: ApiClient;
  caseId: string;
  entities: Entity[];
  onSelectEntity: (entityId: string) => void;
  onOpenInGraph?: (entityId: string) => void;
};

export function PatternOfLifeStudio({
  client,
  caseId,
  entities,
  onSelectEntity,
  onOpenInGraph,
}: Props) {
  const [ui, setUi] = useState(createInitialPolUiState);
  const [pol, setPol] = useState<PatternOfLifeReport | null>(null);
  const [cooccur, setCooccur] = useState<CoOccurrenceReport | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const entityById = useMemo(() => {
    const map = new Map<string, Entity>();
    for (const entity of entities) {
      map.set(entity.id, entity);
    }
    return map;
  }, [entities]);

  const entityLabel = useCallback(
    (id: string) => {
      const entity = entityById.get(id);
      if (!entity) {
        return id.slice(0, 8);
      }
      return entity.label?.trim() || entity.value;
    },
    [entityById],
  );

  const entityKind = useCallback(
    (id: string) => {
      const entity = entityById.get(id);
      if (!entity) {
        return "unknown";
      }
      return typeof entity.kind === "string" ? entity.kind : entity.kind.other;
    },
    [entityById],
  );

  const reload = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const [patternReport, cooccurReport] = await Promise.all([
        client.patternOfLife(caseId, {
          entityId: ui.entityId || undefined,
          tzOffsetMinutes: ui.tzOffsetMinutes,
          bucketSecs: ui.bucketSecs,
          zThreshold: ui.zThreshold,
        }),
        client.coOccurrence(caseId, {
          windowSecs: ui.windowSecs,
          minCount: ui.minCoOccurrences,
          limit: 50,
        }),
      ]);
      setPol(patternReport);
      setCooccur(cooccurReport);
    } catch (err) {
      setError(err instanceof Error ? err.message : "pattern-of-life studio failed");
    } finally {
      setBusy(false);
    }
  }, [caseId, client, ui.bucketSecs, ui.entityId, ui.minCoOccurrences, ui.tzOffsetMinutes, ui.windowSecs, ui.zThreshold]);

  useEffect(() => {
    void reload();
  }, [reload]);

  const matrix = useMemo(() => buildCadenceMatrix(pol), [pol]);
  const bursts = useMemo(
    () => classifyAndSortBursts(pol?.bursts ?? []),
    [pol],
  );
  const pairs = useMemo(
    () => rankCoOccurrencePairs(cooccur, ui.minCoOccurrences),
    [cooccur, ui.minCoOccurrences],
  );
  const telemetry = useMemo(
    () => computePolTelemetry(pol, cooccur, matrix),
    [cooccur, matrix, pol],
  );
  const selectedCell = ui.selectedCell
    ? findCadenceCell(matrix, ui.selectedCell.day, ui.selectedCell.hour)
    : null;

  const openEntity = useCallback(
    (entityId: string) => {
      onSelectEntity(entityId);
    },
    [onSelectEntity],
  );

  const openInGraph = useCallback(
    (entityId: string) => {
      if (onOpenInGraph) {
        onOpenInGraph(entityId);
        return;
      }
      onSelectEntity(entityId);
    },
    [onOpenInGraph, onSelectEntity],
  );

  return (
    <div className="space-y-4" data-testid="pol-studio">
      <div
        className="rounded-[3px] border px-3 py-2 text-[11px]"
        style={{
          borderColor: "var(--border)",
          background: "var(--bg-1)",
          color: "var(--text-muted)",
        }}
        data-testid="pol-analytical-banner"
      >
        Analytical leads only · reads stored ontology timestamps · never probes · never
        auto-links · never merges · ANL provenance preserved
      </div>

      <section
        className="flex flex-wrap items-end gap-3 rounded-[3px] border px-3 py-3"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
        data-testid="pol-controls"
      >
        <Control label="Entity Focus">
          <select
            value={ui.entityId}
            onChange={(event) => setUi((state) => setPolEntityId(state, event.target.value))}
            className="field rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", minWidth: 200 }}
            data-testid="pol-entity-filter"
          >
            <option value="">All Entities</option>
            {entities.map((entity) => (
              <option key={entity.id} value={entity.id}>
                E-{entity.seq} · {entity.label || entity.value}
              </option>
            ))}
          </select>
        </Control>
        <Control label="Timezone Offset">
          <select
            value={ui.tzOffsetMinutes}
            onChange={(event) =>
              setUi((state) => setPolTzOffset(state, Number(event.target.value)))
            }
            className="field rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)" }}
            data-testid="pol-tz-offset"
          >
            {TZ_OFFSET_OPTIONS.map((option) => (
              <option key={option.minutes} value={option.minutes}>
                {option.label}
              </option>
            ))}
          </select>
        </Control>
        <Control label="Bucket Size">
          <select
            value={ui.bucketSecs}
            onChange={(event) =>
              setUi((state) =>
                setPolBucketSecs(state, Number(event.target.value) as BucketSizeOption),
              )
            }
            className="field rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)" }}
            data-testid="pol-bucket-size"
          >
            {BUCKET_SIZE_OPTIONS.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        </Control>
        <Control label="Z-Score Burst Threshold">
          <select
            value={ui.zThreshold}
            onChange={(event) =>
              setUi((state) =>
                setPolZThreshold(state, Number(event.target.value) as ZThresholdOption),
              )
            }
            className="field rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)" }}
            data-testid="pol-z-threshold"
          >
            {Z_THRESHOLD_OPTIONS.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        </Control>
        <Control label="Co-Occurrence Window">
          <select
            value={ui.windowSecs}
            onChange={(event) =>
              setUi((state) =>
                setPolWindowSecs(state, Number(event.target.value) as CoOccurWindowOption),
              )
            }
            className="field rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)" }}
            data-testid="pol-cooccur-window"
          >
            {CO_OCCUR_WINDOW_OPTIONS.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        </Control>
        <Control label="Min Co-Occurrences">
          <select
            value={ui.minCoOccurrences}
            onChange={(event) =>
              setUi((state) =>
                setPolMinCoOccurrences(
                  state,
                  Number(event.target.value) as MinCoOccurOption,
                ),
              )
            }
            className="field rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)" }}
            data-testid="pol-min-cooccur"
          >
            {MIN_CO_OCCUR_OPTIONS.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        </Control>
        <button
          type="button"
          className="rounded-[3px] border px-3 py-1.5 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          onClick={() => void reload()}
          disabled={busy}
          data-testid="pol-refresh"
        >
          {busy ? "Loading…" : "Refresh"}
        </button>
      </section>

      {error && (
        <div className="text-[12px]" style={{ color: "var(--danger)" }} data-testid="pol-error">
          {error}
        </div>
      )}

      <section
        className="grid gap-2 sm:grid-cols-2 lg:grid-cols-4"
        data-testid="pol-telemetry"
      >
        <TelemetryCard label="Total Timed Events" value={String(telemetry.totalTimedEvents)} />
        <TelemetryCard label="Peak Cadence Slot" value={telemetry.peakCadenceSlot} />
        <TelemetryCard
          label="Anomalous Bursts Detected"
          value={String(telemetry.anomalousBursts)}
        />
        <TelemetryCard
          label="Co-Occurring Entity Pairs"
          value={String(telemetry.coOccurringPairs)}
        />
      </section>

      <section
        className="rounded-[3px] border p-3"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
        data-testid="pol-heatmap-panel"
      >
        <div className="mb-2 flex flex-wrap items-baseline justify-between gap-2">
          <div>
            <h2
              className="text-[11px] uppercase tracking-wider"
              style={{ color: "var(--text-faint)" }}
            >
              7×24 Temporal Cadence Heatmap
            </h2>
            <p className="text-[11px]" style={{ color: "var(--text-muted)" }}>
              Mon–Sun × 00–23h · {formatTimezoneOffset(ui.tzOffsetMinutes)}
              {pol ? ` · entropy ${pol.cadence_entropy_bits.toFixed(2)} bits` : ""}
            </p>
          </div>
          {selectedCell && (
            <div
              className="mono text-[11px]"
              style={{ color: "var(--text-muted)" }}
              data-testid="pol-cell-detail"
            >
              {selectedCell.dayLabel} {selectedCell.hourLabel} · count={selectedCell.count} ·
              intensity={selectedCell.intensity}/4
              <button
                type="button"
                className="ml-2 hover:underline"
                style={{ color: "var(--accent)" }}
                onClick={() => setUi((state) => clearCadenceCell(state))}
              >
                Clear
              </button>
            </div>
          )}
        </div>
        <CadenceHeatmap
          matrix={matrix}
          selected={ui.selectedCell}
          onSelect={(day, hour) => setUi((state) => selectCadenceCell(state, day, hour))}
        />
      </section>

      <section data-testid="pol-bursts-panel">
        <h2
          className="mb-2 text-[11px] uppercase tracking-wider"
          style={{ color: "var(--text-faint)" }}
        >
          Statistical Burst / Z-Score Anomaly Strip
        </h2>
        <ul className="space-y-2" data-testid="pol-bursts">
          {bursts.length === 0 && (
            <li className="text-[12px]" style={{ color: "var(--text-muted)" }}>
              No anomalous bursts above threshold.
            </li>
          )}
          {bursts.map(({ burst, severity }) => (
            <li
              key={`${burst.bucket_start}-${burst.bucket_end}-${burst.z_score}`}
              className="rounded-[3px] border px-3 py-2"
              style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
              data-testid={`pol-burst-${burst.bucket_start}`}
            >
              <div className="flex flex-wrap items-center gap-2">
                <span
                  className="rounded-[3px] border px-1.5 py-0.5 text-[10px] uppercase tracking-wide"
                  style={{ borderColor: severityTone(severity), color: severityTone(severity) }}
                  data-testid="pol-burst-severity"
                >
                  {severity}
                </span>
                <span className="text-[12px] font-medium">
                  {formatTimestamp(burst.bucket_start)} → {formatTimestamp(burst.bucket_end)}
                </span>
                <span className="mono text-[10px]" style={{ color: "var(--text-muted)" }}>
                  z={burst.z_score.toFixed(2)} · observed={burst.count} · baseline=
                  {burst.baseline_mean.toFixed(2)}
                </span>
              </div>
              <div className="mt-1 flex flex-wrap gap-1">
                {burst.entity_ids.slice(0, 8).map((id) => (
                  <button
                    key={id}
                    type="button"
                    className="text-[10px] hover:underline"
                    style={{ color: "var(--accent)" }}
                    onClick={() => openEntity(id)}
                  >
                    {entityLabel(id)}
                  </button>
                ))}
              </div>
            </li>
          ))}
        </ul>
      </section>

      <section data-testid="pol-cooccur-panel">
        <h2
          className="mb-2 text-[11px] uppercase tracking-wider"
          style={{ color: "var(--text-faint)" }}
        >
          Temporal Co-Occurrence Explorer
        </h2>
        <p className="mb-2 text-[11px]" style={{ color: "var(--text-muted)" }}>
          Ranked entity pairs · analytical lead only · never auto-link · never identity merge
        </p>
        <div className="space-y-2" data-testid="cooccur-leads">
          {pairs.length === 0 && (
            <div className="text-[12px]" style={{ color: "var(--text-muted)" }}>
              {busy ? "Loading…" : "No co-occurrence pairs above threshold."}
            </div>
          )}
          {pairs.map(({ pair, strengthPercent }) => (
            <article
              key={`${pair.entity_a}:${pair.entity_b}`}
              className="rounded-[3px] border px-3 py-3"
              style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
              data-testid={`cooccur-pair-${pair.entity_a}-${pair.entity_b}`}
            >
              <div className="flex flex-wrap items-start justify-between gap-3">
                <div>
                  <div className="flex flex-wrap items-center gap-2 text-[13px] font-medium">
                    <KindPill kind={entityKind(pair.entity_a)} />
                    <button
                      type="button"
                      className="hover:underline"
                      onClick={() => openEntity(pair.entity_a)}
                    >
                      {entityLabel(pair.entity_a)}
                    </button>
                    <span style={{ color: "var(--text-faint)" }}>×</span>
                    <KindPill kind={entityKind(pair.entity_b)} />
                    <button
                      type="button"
                      className="hover:underline"
                      onClick={() => openEntity(pair.entity_b)}
                    >
                      {entityLabel(pair.entity_b)}
                    </button>
                  </div>
                  <div className="mono mt-1 text-[10px]" style={{ color: "var(--text-faint)" }}>
                    first={formatTimestamp(pair.first_co_occurrence)} · last=
                    {formatTimestamp(pair.last_co_occurrence)} · minΔ={pair.min_delta_secs}s ·
                    jaccard={pair.jaccard.toFixed(3)}
                  </div>
                  {pair.sample_timestamps.length > 0 && (
                    <div
                      className="mono mt-1 text-[10px]"
                      style={{ color: "var(--text-muted)" }}
                      data-testid={`cooccur-samples-${pair.entity_a}-${pair.entity_b}`}
                    >
                      samples:{" "}
                      {pair.sample_timestamps
                        .slice(0, 5)
                        .map((stamp) => formatTimestamp(stamp))
                        .join(" · ")}
                    </div>
                  )}
                </div>
                <div className="min-w-[140px]">
                  <div className="mono text-[11px]" style={{ color: "var(--text-muted)" }}>
                    co-occ={pair.co_occurrence_count}
                  </div>
                  <div
                    className="mt-1 h-1.5 overflow-hidden rounded-[2px]"
                    style={{ background: "var(--bg-3)" }}
                    data-testid={`cooccur-strength-${pair.entity_a}-${pair.entity_b}`}
                    aria-label={`Strength ${strengthPercent} percent`}
                  >
                    <div
                      className="h-full"
                      style={{
                        width: `${strengthPercent}%`,
                        background: "var(--accent)",
                      }}
                    />
                  </div>
                  <div className="mt-2 flex flex-wrap gap-1">
                    <ActionButton
                      label="Inspect A"
                      testId={`cooccur-inspect-a-${pair.entity_a}`}
                      onClick={() => openEntity(pair.entity_a)}
                    />
                    <ActionButton
                      label="Inspect B"
                      testId={`cooccur-inspect-b-${pair.entity_b}`}
                      onClick={() => openEntity(pair.entity_b)}
                    />
                    <ActionButton
                      label="Open in Graph"
                      testId={`cooccur-graph-${pair.entity_a}`}
                      onClick={() => openInGraph(pair.entity_a)}
                    />
                  </div>
                </div>
              </div>
            </article>
          ))}
        </div>
      </section>
    </div>
  );
}

function Control({
  label,
  children,
}: {
  label: string;
  children: ReactNode;
}) {
  return (
    <label className="flex flex-col gap-1 text-[10px] uppercase tracking-wider"
      style={{ color: "var(--text-faint)" }}
    >
      {label}
      {children}
    </label>
  );
}

function TelemetryCard({ label, value }: { label: string; value: string }) {
  return (
    <div
      className="rounded-[3px] border px-3 py-2"
      style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
    >
      <div className="text-[10px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
        {label}
      </div>
      <div className="mt-1 text-[15px] font-semibold tracking-tight" data-testid={`pol-kpi-${label}`}>
        {value}
      </div>
    </div>
  );
}

function KindPill({ kind }: { kind: string }) {
  return (
    <span
      className="rounded-[3px] border px-1.5 py-0.5 text-[10px] uppercase"
      style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
    >
      {kind}
    </span>
  );
}

function ActionButton({
  label,
  testId,
  onClick,
}: {
  label: string;
  testId: string;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      className="rounded-[3px] border px-2 py-0.5 text-[10px]"
      style={{ borderColor: "var(--border)" }}
      onClick={onClick}
      data-testid={testId}
    >
      {label}
    </button>
  );
}
