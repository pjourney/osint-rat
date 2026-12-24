import { describe, expect, it } from "vitest";
import type { Entity, GraphTemporalDiffView, Relationship } from "../../api/types";
import {
  computeTemporalDeltaSummary,
  extractTimelineAnchors,
  formatTemporalDeltaPill,
  mergeTemporalGraph,
} from "./temporalDiff";

const entity = (id: string, seq: number, createdAt: string): Entity => ({
  id,
  investigation_id: "c1",
  seq,
  kind: "domain",
  value: `${id}.example`,
  label: "",
  notes: "",
  provenance: "collected",
  fields: [],
  source_ids: [],
  created_at: createdAt,
  updated_at: createdAt,
});

const relationship = (
  id: string,
  seq: number,
  from: string,
  to: string,
  createdAt: string,
  validFrom?: string | null,
  validTo?: string | null,
): Relationship => ({
  id,
  investigation_id: "c1",
  seq,
  from_id: from,
  to_id: to,
  kind: "resolves_to",
  provenance: "collected",
  confidence: "high",
  notes: "",
  source_ids: [],
  created_at: createdAt,
  valid_from: validFrom ?? null,
  valid_to: validTo ?? null,
});

describe("extractTimelineAnchors", () => {
  it("returns sorted unique RFC3339 stamps from entities, relationships, and events", () => {
    const actual = extractTimelineAnchors({
      entities: [
        { created_at: "2024-03-01T00:00:00Z", updated_at: "2024-06-01T00:00:00Z" },
        { created_at: "2024-01-01T00:00:00Z" },
      ],
      relationships: [
        {
          created_at: "2024-02-01T00:00:00Z",
          valid_from: "2024-02-15T00:00:00Z",
          valid_to: "2024-08-01T00:00:00Z",
        },
      ],
      events: [
        {
          created_at: "2024-04-01T00:00:00Z",
          started_at: "2024-01-01T00:00:00Z",
          ended_at: "not-a-date",
        },
      ],
    });
    expect(actual).toEqual([
      "2024-01-01T00:00:00Z",
      "2024-02-01T00:00:00Z",
      "2024-02-15T00:00:00Z",
      "2024-03-01T00:00:00Z",
      "2024-04-01T00:00:00Z",
      "2024-06-01T00:00:00Z",
      "2024-08-01T00:00:00Z",
    ]);
  });
});

describe("mergeTemporalGraph", () => {
  const liveEntities = [
    entity("e1", 1, "2024-01-01T00:00:00Z"),
    entity("e2", 2, "2024-01-01T00:00:00Z"),
    entity("e3", 3, "2024-06-01T00:00:00Z"),
  ];
  const liveRelationships = [
    relationship("r1", 1, "e1", "e2", "2024-01-01T00:00:00Z"),
    relationship("r2", 2, "e1", "e3", "2024-06-01T00:00:00Z"),
  ];

  it("marks live mode payloads as live", () => {
    const actual = mergeTemporalGraph({
      mode: "live",
      liveEntities,
      liveRelationships,
    });
    expect(actual.nodes.every((node) => node.status === "live")).toBe(true);
    expect(actual.edges.every((edge) => edge.status === "live")).toBe(true);
    expect(actual.summary.unchangedNodes).toBe(3);
  });

  it("marks as-of snapshot nodes and edges as unchanged", () => {
    const actual = mergeTemporalGraph({
      mode: "as-of",
      liveEntities,
      liveRelationships,
      asOf: {
        valid_at: "2024-03-01T00:00:00Z",
        entities: [liveEntities[0]!, liveEntities[1]!],
        relationships: [liveRelationships[0]!],
        entity_count: 2,
        relationship_count: 1,
      },
    });
    expect(actual.nodes.map((node) => node.entity.id)).toEqual(["e1", "e2"]);
    expect(actual.nodes.every((node) => node.status === "unchanged")).toBe(true);
    expect(actual.edges).toHaveLength(1);
    expect(actual.edges[0]?.status).toBe("unchanged");
  });

  it("unions diff snapshots with added/removed/unchanged statuses", () => {
    const diff: GraphTemporalDiffView = {
      from: "2024-01-01T00:00:00Z",
      to: "2024-09-01T00:00:00Z",
      axis: "valid_time",
      added_entities: ["e3"],
      removed_entities: [],
      added_relationships: ["r2"],
      removed_relationships: ["r1"],
      unchanged_entities: 2,
      unchanged_relationships: 0,
      added_assertions: [],
      removed_assertions: [],
      changed_properties: [],
      from_snapshot: {
        entities: [liveEntities[0]!, liveEntities[1]!],
        relationships: [liveRelationships[0]!],
      },
      to_snapshot: {
        entities: liveEntities,
        relationships: [liveRelationships[1]!],
      },
    };
    const actual = mergeTemporalGraph({
      mode: "diff",
      liveEntities,
      liveRelationships,
      diff,
    });
    expect(actual.nodes.find((node) => node.entity.id === "e3")?.status).toBe("added");
    expect(actual.edges.find((edge) => edge.relationship.id === "r2")?.status).toBe("added");
    expect(actual.edges.find((edge) => edge.relationship.id === "r1")?.status).toBe("removed");
    expect(actual.summary).toEqual({
      addedNodes: 1,
      removedNodes: 0,
      unchangedNodes: 2,
      addedEdges: 1,
      removedEdges: 1,
      unchangedEdges: 0,
    });
    expect(formatTemporalDeltaPill(actual.summary)).toBe("+1 / −0 nodes · +1 / −1 edges");
  });
});

describe("computeTemporalDeltaSummary", () => {
  it("counts statuses including live as unchanged", () => {
    const summary = computeTemporalDeltaSummary(
      [
        { entity: entity("e1", 1, "2024-01-01T00:00:00Z"), status: "live" },
        { entity: entity("e2", 2, "2024-01-01T00:00:00Z"), status: "added" },
      ],
      [
        {
          relationship: relationship("r1", 1, "e1", "e2", "2024-01-01T00:00:00Z"),
          status: "removed",
        },
      ],
    );
    expect(summary.unchangedNodes).toBe(1);
    expect(summary.addedNodes).toBe(1);
    expect(summary.removedEdges).toBe(1);
  });
});
