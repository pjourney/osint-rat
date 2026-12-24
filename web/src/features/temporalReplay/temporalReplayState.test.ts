import { describe, expect, it } from "vitest";
import type { TemporalReplayView } from "../../api/types";
import {
  circularReplayLayout,
  compareFrames,
  createInitialTemporalReplayState,
  formatTemporalReplayCsv,
  formatTemporalReplayJson,
  shouldDrawReplayCanvasLabels,
  sparklinePoints,
  toTemporalReplayQuery,
  toggleBookmark,
  truncateReplayLabel,
} from "./temporalReplayState";

function viewFixture(): TemporalReplayView {
  return {
    investigation_id: "case-1",
    marking_ceiling: "tlp:green",
    known_at: null,
    window_start: "2024-01-01T00:00:00Z",
    window_end: "2024-01-03T00:00:00Z",
    total_candidate_timestamps: 3,
    downsampled: false,
    summary: {
      total_frames: 2,
      peak_entities: 2,
      peak_relationships: 1,
      net_entity_growth: 1,
      net_relationship_growth: 1,
      most_active_frame_index: 1,
      provenance_mix: { collected: 2, external: 0, analyst: 0, analytical: 0, agent: 0 },
    },
    frames: [
      {
        index: 0,
        timestamp: "2024-01-01T00:00:00Z",
        label: "t0",
        metrics: {
          entity_count: 1,
          relationship_count: 0,
          evidence_count: 1,
          hypothesis_count: 0,
          ai_only_entity_count: 0,
          connected_components: 1,
          density: 0,
          max_degree: 0,
        },
        delta_from_prev: {
          added_entities: ["a"],
          removed_entities: [],
          added_relationships: [],
          removed_relationships: [],
          property_changes: [],
          new_evidence_ids: ["e1"],
        },
        nodes: [
          {
            id: "a",
            label: "alpha.example",
            kind: "domain",
            provenance: "collected",
            provenance_badge: "COL",
            confidence: "unknown",
            degree: 0,
            status: "added",
            in_focus_neighborhood: true,
          },
        ],
        edges: [],
      },
      {
        index: 1,
        timestamp: "2024-01-02T00:00:00Z",
        label: "t1",
        metrics: {
          entity_count: 2,
          relationship_count: 1,
          evidence_count: 1,
          hypothesis_count: 0,
          ai_only_entity_count: 0,
          connected_components: 1,
          density: 0.5,
          max_degree: 1,
        },
        delta_from_prev: {
          added_entities: ["b"],
          removed_entities: [],
          added_relationships: ["r1"],
          removed_relationships: [],
          property_changes: [
            {
              entity_id: "a",
              key: "registrar",
              provenance: "analyst",
              provenance_badge: "ANL",
            },
          ],
          new_evidence_ids: [],
        },
        nodes: [
          {
            id: "a",
            label: "alpha.example",
            kind: "domain",
            provenance: "collected",
            provenance_badge: "COL",
            confidence: "high",
            degree: 1,
            status: "changed",
            in_focus_neighborhood: true,
          },
          {
            id: "b",
            label: "beta.example",
            kind: "domain",
            provenance: "collected",
            provenance_badge: "COL",
            confidence: "high",
            degree: 1,
            status: "added",
            in_focus_neighborhood: true,
          },
        ],
        edges: [
          {
            id: "r1",
            source_id: "a",
            target_id: "b",
            kind: "resolves_to",
            provenance: "collected",
            provenance_badge: "COL",
            confidence: "high",
            status: "added",
          },
        ],
      },
    ],
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

describe("temporalReplayState", () => {
  it("builds a deterministic query and circular layout", () => {
    const state = createInitialTemporalReplayState("2024-01-02T00:00:00Z", "a");
    const query = toTemporalReplayQuery(
      { ...state, kind: "domain", minConfidence: "0.5", maxFrames: 12 },
      { markingCeiling: "tlp:green" },
    );
    expect(query.max_frames).toBe(12);
    expect(query.kind).toBe("domain");
    expect(query.focus_entity_id).toBe("a");
    const layout = circularReplayLayout(viewFixture().frames[1]?.nodes ?? []);
    const again = circularReplayLayout(viewFixture().frames[1]?.nodes ?? []);
    expect(layout).toEqual(again);
    expect(layout).toHaveLength(2);
  });

  it("compares frames, bookmarks, sparkline, and exports", () => {
    const view = viewFixture();
    const rows = compareFrames(view, 0, 1);
    expect(rows.some((row) => row.id === "b" && row.change === "added")).toBe(true);
    expect(rows.some((row) => row.id === "r1" && row.kind === "relationship")).toBe(true);
    expect(rows.some((row) => row.kind === "property" && row.id === "a:registrar")).toBe(true);
    expect(compareFrames(view, 0, 0)).toEqual([]);
    expect(compareFrames(view, 1, 1)).toEqual([]);
    expect(toggleBookmark([], 1)).toEqual([1]);
    expect(toggleBookmark([1], 1)).toEqual([]);
    expect(sparklinePoints(view).length).toBeGreaterThan(0);
    expect(sparklinePoints({ ...view, frames: view.frames.slice(0, 1) }).split(" ")).toHaveLength(2);
    expect(truncateReplayLabel("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")).toBe("aaaaaaaaaaaaaaa…");
    expect(shouldDrawReplayCanvasLabels(2)).toBe(true);
    expect(shouldDrawReplayCanvasLabels(20)).toBe(false);
    expect(formatTemporalReplayJson(view)).toContain("investigation_id");
    expect(formatTemporalReplayCsv(view)).toContain("frame_index");
  });
});
