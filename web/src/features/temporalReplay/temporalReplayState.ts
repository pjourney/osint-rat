/** Pure helpers for Temporal Replay Studio. No network or storage. */

import { triggerBlobDownload } from "../../api/client";
import type {
  TemporalReplayFrame,
  TemporalReplayNode,
  TemporalReplayQuery,
  TemporalReplayView,
  Marking,
} from "../../api/types";

export const MIN_REPLAY_FRAMES = 2;
export const MAX_REPLAY_FRAMES = 48;
export const DEFAULT_REPLAY_FRAMES = 24;
export const PLAYBACK_SPEEDS = [0.5, 1, 2] as const;
export const BASE_PLAYBACK_MS = 900;

export type PlaybackSpeed = (typeof PLAYBACK_SPEEDS)[number];

export type TemporalReplayUiState = {
  maxFrames: number;
  knownAt: string;
  kind: string;
  minConfidence: string;
  focusEntityId: string;
  frameIndex: number;
  playing: boolean;
  speed: PlaybackSpeed;
  bookmarks: number[];
  compareA: number | null;
  compareB: number | null;
};

export type ReplayLayoutPoint = {
  id: string;
  x: number;
  y: number;
};

export type FrameCompareRow = {
  kind: "entity" | "relationship" | "property";
  change: "added" | "removed" | "changed";
  id: string;
  label: string;
};

export function createInitialTemporalReplayState(
  knownAt = "",
  focusEntityId = "",
): TemporalReplayUiState {
  return {
    maxFrames: DEFAULT_REPLAY_FRAMES,
    knownAt,
    kind: "",
    minConfidence: "",
    focusEntityId,
    frameIndex: 0,
    playing: false,
    speed: 1,
    bookmarks: [],
    compareA: null,
    compareB: null,
  };
}

export function clampFrameIndex(index: number, frameCount: number): number {
  if (frameCount <= 0) {
    return 0;
  }
  if (!Number.isFinite(index)) {
    return 0;
  }
  return Math.min(frameCount - 1, Math.max(0, Math.round(index)));
}

export function clampMaxFrames(value: number): number {
  if (!Number.isFinite(value)) {
    return DEFAULT_REPLAY_FRAMES;
  }
  return Math.min(MAX_REPLAY_FRAMES, Math.max(MIN_REPLAY_FRAMES, Math.round(value)));
}

export function playbackIntervalMs(speed: PlaybackSpeed): number {
  return Math.round(BASE_PLAYBACK_MS / speed);
}

export function toTemporalReplayQuery(
  state: TemporalReplayUiState,
  options: { markingCeiling?: Marking },
): TemporalReplayQuery {
  const query: TemporalReplayQuery = {
    max_frames: clampMaxFrames(state.maxFrames),
  };
  if (options.markingCeiling) {
    query.marking_ceiling = options.markingCeiling;
  }
  if (state.knownAt.trim()) {
    query.known_at = state.knownAt.trim();
  }
  if (state.kind.trim()) {
    query.kind = state.kind.trim();
  }
  if (state.minConfidence.trim()) {
    query.min_confidence = state.minConfidence.trim();
  }
  if (state.focusEntityId.trim()) {
    query.focus_entity_id = state.focusEntityId.trim();
  }
  return query;
}

export function activeFrame(
  view: TemporalReplayView | null,
  frameIndex: number,
): TemporalReplayFrame | null {
  if (!view || view.frames.length === 0) {
    return null;
  }
  return view.frames[clampFrameIndex(frameIndex, view.frames.length)] ?? null;
}

export function toggleBookmark(bookmarks: number[], frameIndex: number): number[] {
  if (bookmarks.includes(frameIndex)) {
    return bookmarks.filter((index) => index !== frameIndex);
  }
  return [...bookmarks, frameIndex].sort((left, right) => left - right);
}

export function circularReplayLayout(
  nodes: readonly TemporalReplayNode[],
  width = 640,
  height = 420,
): ReplayLayoutPoint[] {
  const sorted = [...nodes].sort((left, right) => left.id.localeCompare(right.id));
  if (sorted.length === 0) {
    return [];
  }
  const cx = width / 2;
  const cy = height / 2;
  const radius = Math.min(width, height) * 0.36;
  if (sorted.length === 1) {
    const only = sorted[0];
    return only ? [{ id: only.id, x: cx, y: cy }] : [];
  }
  return sorted.map((node, index) => {
    const angle = (Math.PI * 2 * index) / sorted.length - Math.PI / 2;
    return {
      id: node.id,
      x: cx + radius * Math.cos(angle),
      y: cy + radius * Math.sin(angle),
    };
  });
}

export function sparklinePoints(
  view: TemporalReplayView | null,
  width = 320,
  height = 48,
): string {
  if (!view || view.frames.length === 0) {
    return "";
  }
  const values = view.frames.map(
    (frame) =>
      frame.metrics.entity_count +
      frame.metrics.relationship_count +
      frame.delta_from_prev.added_entities.length +
      frame.delta_from_prev.removed_entities.length,
  );
  const max = Math.max(...values, 1);
  if (view.frames.length === 1) {
    const only = values[0] ?? 0;
    const y = height - (only / max) * (height - 4) - 2;
    return `0.00,${y.toFixed(2)} ${width.toFixed(2)},${y.toFixed(2)}`;
  }
  const step = width / (view.frames.length - 1);
  return values
    .map((value, index) => {
      const x = index * step;
      const y = height - (value / max) * (height - 4) - 2;
      return `${x.toFixed(2)},${y.toFixed(2)}`;
    })
    .join(" ");
}

export function truncateReplayLabel(label: string, maxChars = 16): string {
  const trimmed = label.trim();
  if (trimmed.length <= maxChars) {
    return trimmed;
  }
  return `${trimmed.slice(0, Math.max(1, maxChars - 1))}…`;
}

export function shouldDrawReplayCanvasLabels(nodeCount: number): boolean {
  return nodeCount > 0 && nodeCount <= 10;
}

export function compareFrames(
  view: TemporalReplayView,
  leftIndex: number,
  rightIndex: number,
): FrameCompareRow[] {
  const leftClamped = clampFrameIndex(leftIndex, view.frames.length);
  const rightClamped = clampFrameIndex(rightIndex, view.frames.length);
  const left = view.frames[leftClamped];
  const right = view.frames[rightClamped];
  if (!left || !right || leftClamped === rightClamped) {
    return [];
  }
  const leftEntities = new Map(left.nodes.map((node) => [node.id, node]));
  const rightEntities = new Map(right.nodes.map((node) => [node.id, node]));
  const leftEdges = new Map(left.edges.map((edge) => [edge.id, edge]));
  const rightEdges = new Map(right.edges.map((edge) => [edge.id, edge]));
  const rows: FrameCompareRow[] = [];
  for (const node of right.nodes) {
    const previous = leftEntities.get(node.id);
    if (!previous) {
      rows.push({ kind: "entity", change: "added", id: node.id, label: node.label });
    } else if (
      previous.degree !== node.degree ||
      previous.label !== node.label ||
      previous.kind !== node.kind ||
      previous.provenance !== node.provenance ||
      previous.confidence !== node.confidence
    ) {
      rows.push({ kind: "entity", change: "changed", id: node.id, label: node.label });
    }
  }
  for (const node of left.nodes) {
    if (!rightEntities.has(node.id)) {
      rows.push({ kind: "entity", change: "removed", id: node.id, label: node.label });
    }
  }
  for (const edge of right.edges) {
    if (!leftEdges.has(edge.id)) {
      rows.push({
        kind: "relationship",
        change: "added",
        id: edge.id,
        label: `${edge.kind} ${edge.source_id}→${edge.target_id}`,
      });
    }
  }
  for (const edge of left.edges) {
    if (!rightEdges.has(edge.id)) {
      rows.push({
        kind: "relationship",
        change: "removed",
        id: edge.id,
        label: `${edge.kind} ${edge.source_id}→${edge.target_id}`,
      });
    }
  }
  const start = Math.min(leftClamped, rightClamped);
  const end = Math.max(leftClamped, rightClamped);
  const seenProperties = new Set<string>();
  for (let index = start + 1; index <= end; index += 1) {
    const frame = view.frames[index];
    if (!frame) {
      continue;
    }
    for (const change of frame.delta_from_prev.property_changes) {
      const id = `${change.entity_id}:${change.key}`;
      if (seenProperties.has(id)) {
        continue;
      }
      seenProperties.add(id);
      rows.push({
        kind: "property",
        change: "changed",
        id,
        label: `${change.key} (${change.provenance_badge})`,
      });
    }
  }
  return rows.sort((a, b) => a.kind.localeCompare(b.kind) || a.id.localeCompare(b.id));
}

export function formatTemporalReplayJson(view: TemporalReplayView): string {
  return `${JSON.stringify(view, null, 2)}\n`;
}

export function formatTemporalReplayCsv(view: TemporalReplayView): string {
  const header = [
    "frame_index",
    "timestamp",
    "entity_count",
    "relationship_count",
    "added_entities",
    "removed_entities",
    "added_relationships",
    "removed_relationships",
    "property_changes",
    "new_evidence",
  ];
  const rows = view.frames.map((frame) =>
    [
      String(frame.index),
      frame.timestamp,
      String(frame.metrics.entity_count),
      String(frame.metrics.relationship_count),
      frame.delta_from_prev.added_entities.join("|"),
      frame.delta_from_prev.removed_entities.join("|"),
      frame.delta_from_prev.added_relationships.join("|"),
      frame.delta_from_prev.removed_relationships.join("|"),
      frame.delta_from_prev.property_changes.map((change) => `${change.entity_id}:${change.key}`).join("|"),
      frame.delta_from_prev.new_evidence_ids.join("|"),
    ]
      .map(csvEscape)
      .join(","),
  );
  return `${[header.join(","), ...rows].join("\n")}\n`;
}

export function temporalReplayExportFilename(caseId: string, format: "json" | "csv"): string {
  const safe = caseId.replace(/[^a-zA-Z0-9._-]+/g, "_");
  return `temporal-replay-${safe}.${format}`;
}

export function downloadTemporalReplayExport(
  content: string,
  filename: string,
  contentType: string,
): void {
  triggerBlobDownload({
    blob: new Blob([content], { type: contentType }),
    filename,
    contentType,
  });
}

function csvEscape(value: string): string {
  if (/[",\n]/.test(value)) {
    return `"${value.replace(/"/g, '""')}"`;
  }
  return value;
}
