import { useCallback, useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import type { Entity, Marking, TemporalReplayView } from "../../api/types";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import {
  PLAYBACK_SPEEDS,
  activeFrame,
  circularReplayLayout,
  clampFrameIndex,
  clampMaxFrames,
  compareFrames,
  createInitialTemporalReplayState,
  downloadTemporalReplayExport,
  formatTemporalReplayCsv,
  formatTemporalReplayJson,
  playbackIntervalMs,
  shouldDrawReplayCanvasLabels,
  sparklinePoints,
  temporalReplayExportFilename,
  toTemporalReplayQuery,
  toggleBookmark,
  truncateReplayLabel,
  type PlaybackSpeed,
  type TemporalReplayUiState,
} from "./temporalReplayState";

type Props = {
  client: ApiClient;
  caseId: string;
  caseMarking?: Marking;
  knownAt?: string;
  entities: Entity[];
  selectedEntityId: string | null;
  onSelectEntity: (entityId: string) => void;
  onOpenDossier360: (entityId: string) => void;
};

const CANVAS_WIDTH = 640;
const CANVAS_HEIGHT = 420;
const CONTROL_BUTTON =
  "rounded-[3px] border px-2 py-1 text-[12px]";

export function TemporalReplayStudio({
  client,
  caseId,
  caseMarking = "tlp:clear",
  knownAt = "",
  entities,
  selectedEntityId,
  onSelectEntity,
  onOpenDossier360,
}: Props) {
  const [ui, setUi] = useState<TemporalReplayUiState>(() =>
    createInitialTemporalReplayState(knownAt, selectedEntityId ?? ""),
  );
  const [view, setView] = useState<TemporalReplayView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const patch = useCallback((partial: Partial<TemporalReplayUiState>) => {
    setUi((current) => ({ ...current, ...partial }));
  }, []);

  const load = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const next = await client.getTemporalReplay(
        caseId,
        toTemporalReplayQuery(ui, { markingCeiling: caseMarking }),
      );
      setView(next);
      setUi((current) => ({
        ...current,
        frameIndex: clampFrameIndex(current.frameIndex, next.frames.length),
        playing: false,
      }));
    } catch (caught) {
      setView(null);
      setError(caught instanceof Error ? caught.message : "temporal replay failed");
    } finally {
      setBusy(false);
    }
  }, [
    caseId,
    caseMarking,
    client,
    ui.focusEntityId,
    ui.kind,
    ui.knownAt,
    ui.maxFrames,
    ui.minConfidence,
  ]);

  useEffect(() => {
    void load();
  }, [caseId, caseMarking, load]);

  useEffect(() => {
    if (!ui.playing || !view || view.frames.length === 0) {
      return;
    }
    const handle = window.setInterval(() => {
      setUi((current) => {
        const nextIndex = current.frameIndex + 1;
        if (nextIndex >= view.frames.length) {
          return { ...current, playing: false, frameIndex: view.frames.length - 1 };
        }
        return { ...current, frameIndex: nextIndex };
      });
    }, playbackIntervalMs(ui.speed));
    return () => {
      window.clearInterval(handle);
    };
  }, [ui.playing, ui.speed, view]);

  const frame = activeFrame(view, ui.frameIndex);
  const layout = useMemo(
    () => circularReplayLayout(frame?.nodes ?? [], CANVAS_WIDTH, CANVAS_HEIGHT),
    [frame],
  );
  const positions = useMemo(() => new Map(layout.map((point) => [point.id, point])), [layout]);
  const spark = sparklinePoints(view);
  const drawCanvasLabels = shouldDrawReplayCanvasLabels(frame?.nodes.length ?? 0);
  const compareRows = useMemo(() => {
    if (!view || ui.compareA === null || ui.compareB === null) {
      return [];
    }
    return compareFrames(view, ui.compareA, ui.compareB);
  }, [ui.compareA, ui.compareB, view]);

  const step = (delta: number) => {
    if (!view) {
      return;
    }
    patch({
      playing: false,
      frameIndex: clampFrameIndex(ui.frameIndex + delta, view.frames.length),
    });
  };

  return (
    <div className="flex h-full min-h-0 flex-col gap-3 overflow-auto p-3" data-testid="temporal-replay-studio">
      <header className="flex shrink-0 flex-wrap items-end justify-between gap-2">
        <div>
          <div className="text-[11px] uppercase tracking-wide" style={{ color: "var(--text-faint)" }}>
            Temporal Replay
          </div>
          <h2 className="text-[16px] font-semibold">Graph Evolution Studio</h2>
        </div>
        <div className="flex flex-wrap gap-2">
          <button
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[12px]"
            style={{ borderColor: "var(--border)" }}
            onClick={() => {
              if (!view) {
                return;
              }
              downloadTemporalReplayExport(
                formatTemporalReplayJson(view),
                temporalReplayExportFilename(caseId, "json"),
                "application/json",
              );
            }}
            data-testid="replay-export-json"
          >
            Export JSON
          </button>
          <button
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[12px]"
            style={{ borderColor: "var(--border)" }}
            onClick={() => {
              if (!view) {
                return;
              }
              downloadTemporalReplayExport(
                formatTemporalReplayCsv(view),
                temporalReplayExportFilename(caseId, "csv"),
                "text/csv",
              );
            }}
            data-testid="replay-export-csv"
          >
            Export CSV
          </button>
        </div>
      </header>

      <section className="grid shrink-0 gap-2 md:grid-cols-5">
        <label className="text-[11px]">
          Max frames
          <input
            className="mt-1 w-full rounded-[3px] border px-2 py-1"
            style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
            type="number"
            min={2}
            max={48}
            value={ui.maxFrames}
            onChange={(event) => patch({ maxFrames: clampMaxFrames(Number(event.target.value)) })}
            data-testid="replay-max-frames"
          />
        </label>
        <label className="text-[11px]">
          Known at
          <input
            className="mt-1 w-full rounded-[3px] border px-2 py-1"
            style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
            value={ui.knownAt}
            onChange={(event) => patch({ knownAt: event.target.value })}
            placeholder="RFC3339"
            data-testid="replay-known-at"
          />
        </label>
        <label className="text-[11px]">
          Kind
          <input
            className="mt-1 w-full rounded-[3px] border px-2 py-1"
            style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
            value={ui.kind}
            onChange={(event) => patch({ kind: event.target.value })}
            placeholder="domain,ip"
            data-testid="replay-kind"
          />
        </label>
        <label className="text-[11px]">
          Min confidence
          <input
            className="mt-1 w-full rounded-[3px] border px-2 py-1"
            style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
            value={ui.minConfidence}
            onChange={(event) => patch({ minConfidence: event.target.value })}
            placeholder="0.0–1.0"
            data-testid="replay-min-confidence"
          />
        </label>
        <label className="text-[11px]">
          Focus entity
          <select
            className="mt-1 w-full rounded-[3px] border px-2 py-1"
            style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
            value={ui.focusEntityId}
            onChange={(event) => patch({ focusEntityId: event.target.value })}
            data-testid="replay-focus"
          >
            <option value="">None</option>
            {entities.map((entity) => (
              <option key={entity.id} value={entity.id}>
                {entity.label || entity.value}
              </option>
            ))}
          </select>
        </label>
      </section>
      <button
        type="button"
        className="w-fit rounded-[3px] px-3 py-1 text-[12px] font-semibold"
        style={{ background: "var(--accent)", color: "#f4f8ff" }}
        onClick={() => {
          void load();
        }}
        data-testid="replay-apply"
      >
        {busy ? "Loading…" : "Apply filters"}
      </button>

      {error && (
        <div className="rounded-[3px] border px-2 py-1 text-[12px]" style={{ borderColor: "var(--danger, #c44)" }} data-testid="replay-error">
          {error}
        </div>
      )}

      {view && (
        <div className="grid gap-2 md:grid-cols-4" data-testid="replay-summary">
          <Metric label="Frames" value={String(view.summary.total_frames)} />
          <Metric label="Peak entities" value={String(view.summary.peak_entities)} />
          <Metric label="Net entity growth" value={String(view.summary.net_entity_growth)} />
          <Metric label="Most active frame" value={String(view.summary.most_active_frame_index)} />
        </div>
      )}

      <section className="flex shrink-0 flex-wrap items-center gap-2" data-testid="replay-transport">
        <button
          type="button"
          className={CONTROL_BUTTON}
          style={{ borderColor: "var(--border)" }}
          onClick={() => patch({ playing: false, frameIndex: 0 })}
          data-testid="replay-jump-start"
        >
          Jump start
        </button>
        <button
          type="button"
          className={CONTROL_BUTTON}
          style={{ borderColor: "var(--border)" }}
          onClick={() => step(-1)}
          data-testid="replay-step-back"
        >
          Step back
        </button>
        <button
          type="button"
          className={CONTROL_BUTTON}
          style={{ borderColor: "var(--border)" }}
          onClick={() => patch({ playing: !ui.playing })}
          data-testid="replay-play"
        >
          {ui.playing ? "Pause" : "Play"}
        </button>
        <button
          type="button"
          className={CONTROL_BUTTON}
          style={{ borderColor: "var(--border)" }}
          onClick={() => step(1)}
          data-testid="replay-step-forward"
        >
          Step forward
        </button>
        <button
          type="button"
          className={CONTROL_BUTTON}
          style={{ borderColor: "var(--border)" }}
          onClick={() =>
            patch({ playing: false, frameIndex: view ? Math.max(0, view.frames.length - 1) : 0 })
          }
          data-testid="replay-jump-end"
        >
          Jump end
        </button>
        {PLAYBACK_SPEEDS.map((speed) => (
          <button
            key={speed}
            type="button"
            className={CONTROL_BUTTON}
            onClick={() => patch({ speed: speed as PlaybackSpeed })}
            data-testid={`replay-speed-${speed}`}
            style={{ borderColor: "var(--border)", fontWeight: ui.speed === speed ? 700 : 400 }}
          >
            {speed}x
          </button>
        ))}
        <input
          type="range"
          min={0}
          max={Math.max(0, (view?.frames.length ?? 1) - 1)}
          value={ui.frameIndex}
          onChange={(event) => patch({ playing: false, frameIndex: Number(event.target.value) })}
          className="min-w-[140px] flex-1"
          data-testid="replay-scrubber"
        />
        <button
          type="button"
          className={CONTROL_BUTTON}
          style={{ borderColor: "var(--border)" }}
          onClick={() => patch({ bookmarks: toggleBookmark(ui.bookmarks, ui.frameIndex) })}
          data-testid="replay-bookmark"
        >
          Bookmark
        </button>
      </section>

      {view && (
        <svg
          className="h-12 w-full shrink-0"
          width="100%"
          height="48"
          viewBox="0 0 320 48"
          preserveAspectRatio="none"
          data-testid="replay-sparkline"
          role="img"
          aria-label="Replay activity sparkline"
        >
          <polyline fill="none" stroke="var(--accent)" strokeWidth="2" points={spark} />
        </svg>
      )}

      <div className="flex shrink-0 flex-wrap gap-1" data-testid="replay-bookmarks">
        {ui.bookmarks.map((index) => (
          <button
            key={index}
            type="button"
            className={CONTROL_BUTTON}
            style={{ borderColor: "var(--border)" }}
            onClick={() => patch({ frameIndex: index, playing: false })}
            data-testid={`replay-bookmark-${index}`}
          >
            Frame {index}
          </button>
        ))}
      </div>

      <div className="grid shrink-0 gap-3 lg:grid-cols-[minmax(0,1fr)_280px]">
        <svg
          viewBox={`0 0 ${CANVAS_WIDTH} ${CANVAS_HEIGHT}`}
          className="h-[420px] w-full shrink-0 rounded-[3px] border"
          style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
          data-testid="replay-canvas"
        >
          {(frame?.edges ?? []).map((edge) => {
            const source = positions.get(edge.source_id);
            const target = positions.get(edge.target_id);
            if (!source || !target) {
              return null;
            }
            return (
              <line
                key={edge.id}
                x1={source.x}
                y1={source.y}
                x2={target.x}
                y2={target.y}
                stroke={edge.status === "added" ? "var(--accent)" : "var(--border-strong)"}
                strokeWidth={edge.status === "added" ? 2.5 : 1.25}
                data-testid={`replay-edge-${edge.id}`}
              />
            );
          })}
          {(frame?.nodes ?? []).map((node) => {
            const point = positions.get(node.id);
            if (!point) {
              return null;
            }
            const ring =
              node.status === "added"
                ? "#3d9b6a"
                : node.status === "changed"
                  ? "#d4923c"
                  : "var(--border-strong)";
            return (
              <g
                key={node.id}
                transform={`translate(${point.x} ${point.y})`}
                onClick={() => onSelectEntity(node.id)}
                style={{ cursor: "pointer" }}
                data-testid={`replay-node-${node.id}`}
              >
                <circle
                  r={node.in_focus_neighborhood ? 16 : 12}
                  fill="var(--bg-2, #152033)"
                  stroke={ring}
                  strokeWidth={node.status === "added" ? 3 : 2}
                />
                {node.status === "added" && (
                  <circle r="20" fill="none" stroke="#3d9b6a" strokeOpacity="0.45" strokeWidth="2">
                    <animate attributeName="r" values="16;22;16" dur="1.4s" repeatCount="indefinite" />
                    <animate
                      attributeName="stroke-opacity"
                      values="0.7;0.15;0.7"
                      dur="1.4s"
                      repeatCount="indefinite"
                    />
                  </circle>
                )}
                {drawCanvasLabels && (
                  <text y="28" textAnchor="middle" fontSize="10" fill="var(--text)">
                    {truncateReplayLabel(node.label, 28)}
                  </text>
                )}
              </g>
            );
          })}
        </svg>

        <aside className="flex max-h-[420px] flex-col gap-2 overflow-auto text-[12px]">
          {frame && (
            <div data-testid="replay-frame-label">
              {frame.label} · {frame.timestamp}
            </div>
          )}
          {(frame?.nodes ?? []).map((node) => (
            <div
              key={node.id}
              className="flex flex-col gap-1 rounded-[3px] border px-2 py-1"
              style={{
                borderColor: selectedEntityId === node.id ? "var(--accent)" : "var(--border)",
              }}
            >
              <button type="button" className="break-all text-left" onClick={() => onSelectEntity(node.id)}>
                {node.label}
              </button>
              <div className="flex flex-wrap items-center gap-2">
                <ProvenanceBadge provenance={node.provenance} />
                <span>{node.status}</span>
                <button
                  type="button"
                  className={`${CONTROL_BUTTON} whitespace-nowrap`}
                  style={{ borderColor: "var(--border)" }}
                  onClick={() => onOpenDossier360(node.id)}
                  data-testid={`replay-dossier-${node.id}`}
                >
                  Dossier 360
                </button>
              </div>
            </div>
          ))}
        </aside>
      </div>

      <section className="shrink-0 rounded-[3px] border p-2" style={{ borderColor: "var(--border)" }} data-testid="replay-compare">
        <div className="mb-2 flex flex-wrap gap-2">
          <button
            type="button"
            className={CONTROL_BUTTON}
            style={{ borderColor: "var(--border)" }}
            onClick={() => patch({ compareA: ui.frameIndex })}
            data-testid="replay-set-a"
          >
            Set Frame A
          </button>
          <button
            type="button"
            className={CONTROL_BUTTON}
            style={{ borderColor: "var(--border)" }}
            onClick={() => patch({ compareB: ui.frameIndex })}
            data-testid="replay-set-b"
          >
            Set Frame B
          </button>
          <span>
            A {ui.compareA ?? "—"} → B {ui.compareB ?? "—"}
          </span>
        </div>
        <table className="w-full text-left text-[12px]">
          <thead>
            <tr>
              <th>Kind</th>
              <th>Change</th>
              <th>Label</th>
            </tr>
          </thead>
          <tbody>
            {compareRows.map((row) => (
              <tr key={`${row.kind}-${row.change}-${row.id}`} data-testid={`replay-diff-${row.id}`}>
                <td>{row.kind}</td>
                <td>{row.change}</td>
                <td>{row.label}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </section>
    </div>
  );
}

function Metric({ label, value }: { label: string; value: string }) {
  return (
    <div className="rounded-[3px] border px-2 py-1" style={{ borderColor: "var(--border)" }}>
      <div className="text-[10px] uppercase" style={{ color: "var(--text-faint)" }}>
        {label}
      </div>
      <div className="text-[14px] font-semibold">{value}</div>
    </div>
  );
}
