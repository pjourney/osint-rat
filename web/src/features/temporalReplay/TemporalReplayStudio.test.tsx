import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { Entity, TemporalReplayView } from "../../api/types";
import { TemporalReplayStudio } from "./TemporalReplayStudio";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>("../../api/client");
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

function entityFixture(id: string, label: string): Entity {
  return {
    id,
    investigation_id: "case-1",
    seq: 1,
    kind: "domain",
    value: label,
    label,
    notes: "",
    provenance: "collected",
    fields: [],
    source_ids: [],
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
  };
}

function viewFixture(): TemporalReplayView {
  return {
    investigation_id: "case-1",
    marking_ceiling: "tlp:green",
    total_candidate_timestamps: 2,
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
        label: "t0 · 1e/0r · +1/-0",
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
          new_evidence_ids: [],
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
            in_focus_neighborhood: false,
          },
        ],
        edges: [],
      },
      {
        index: 1,
        timestamp: "2024-01-02T00:00:00Z",
        label: "t1 · 2e/1r · +2/-0",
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
          property_changes: [],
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
            status: "persisted",
            in_focus_neighborhood: false,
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
            in_focus_neighborhood: false,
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

describe("TemporalReplayStudio", () => {
  it("loads frames, steps forward, bookmarks, and pivots to dossier", async () => {
    const user = userEvent.setup();
    const getTemporalReplay = vi.fn().mockResolvedValue(viewFixture());
    const onOpenDossier360 = vi.fn();
    const onSelectEntity = vi.fn();
    render(
      <TemporalReplayStudio
        client={{ getTemporalReplay } as unknown as ApiClient}
        caseId="case-1"
        caseMarking="tlp:green"
        entities={[entityFixture("a", "alpha.example"), entityFixture("b", "beta.example")]}
        selectedEntityId="a"
        onSelectEntity={onSelectEntity}
        onOpenDossier360={onOpenDossier360}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("replay-frame-label")).toHaveTextContent("t0");
    });
    expect(getTemporalReplay).toHaveBeenCalled();
    await user.click(screen.getByTestId("replay-step-forward"));
    expect(screen.getByTestId("replay-frame-label")).toHaveTextContent("t1");
    expect(screen.getByTestId("replay-node-b")).toBeInTheDocument();
    await user.click(screen.getByTestId("replay-bookmark"));
    expect(screen.getByTestId("replay-bookmark-1")).toBeInTheDocument();
    await user.click(screen.getByTestId("replay-dossier-b"));
    expect(onOpenDossier360).toHaveBeenCalledWith("b");
    await user.click(screen.getByTestId("replay-set-a"));
    await user.click(screen.getByTestId("replay-jump-start"));
    await user.click(screen.getByTestId("replay-set-b"));
    await user.click(screen.getByTestId("replay-step-forward"));
    await user.click(screen.getByTestId("replay-set-a"));
  });
});
