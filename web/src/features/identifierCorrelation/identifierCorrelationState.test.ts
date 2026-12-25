import { describe, expect, it, vi } from "vitest";
import type { IdentifierCluster, IdentifierCorrelationView } from "../../api/types";
import {
  createInitialIdentifierCorrelationState,
  filterClusters,
  filterPairs,
  formatIdentifierCollisionCsv,
  formatIdentifierCorrelationCsv,
  formatIdentifierCorrelationJson,
  formatIdentifierCorrelationMarkdown,
  identifierCorrelationExportFilename,
  sortClusters,
  toIdentifierCorrelationQuery,
} from "./identifierCorrelationState";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>("../../api/client");
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

function clusterFixture(
  partial: Partial<IdentifierCluster> & Pick<IdentifierCluster, "cluster_id" | "kind" | "normalized_value">,
): IdentifierCluster {
  return {
    raw_variants: [partial.normalized_value],
    entity_count: 1,
    sighting_count: 1,
    collision_risk: "low",
    provenance_mix: { collected: 1, external: 0, analyst: 0, analytical: 0, agent: 0 },
    source_fields: ["value"],
    sightings: [
      {
        entity_id: "e1",
        entity_name: "Alice Example",
        entity_kind: "person",
        field: "fields.email",
        raw_value: partial.normalized_value,
        provenance: "collected",
        provenance_badge: "COL",
        confidence: "unknown",
      },
    ],
    ...partial,
  };
}

function viewFixture(): IdentifierCorrelationView {
  return {
    investigation_id: "case-1",
    case_name: "Demo",
    effective_marking: "tlp:green",
    kinds: [],
    entity_kinds: [],
    provenances: [],
    shared_only: false,
    min_entities: 1,
    limit: 200,
    clusters: [
      clusterFixture({
        cluster_id: "idc:email:alice@examplecorp.com",
        kind: "email",
        normalized_value: "alice@examplecorp.com",
        entity_count: 2,
        sighting_count: 2,
        collision_risk: "high",
        provenance_mix: { collected: 1, external: 0, analyst: 0, analytical: 0, agent: 1 },
      }),
      clusterFixture({
        cluster_id: "idc:handle:alice",
        kind: "handle",
        normalized_value: "alice",
      }),
    ],
    collision_pairs: [
      {
        pair_id: "icp:e1:e2",
        left_entity_id: "e1",
        right_entity_id: "e2",
        left_entity_name: "Alice Example",
        right_entity_name: "Bob Example",
        left_entity_kind: "person",
        right_entity_kind: "person",
        shared_identifiers: [
          {
            kind: "email",
            normalized_value: "alice@examplecorp.com",
            cluster_id: "idc:email:alice@examplecorp.com",
          },
        ],
        collision_score: 40,
        same_kind_merge_candidate: true,
        link_kind: "merge_candidate",
      },
    ],
    summary: {
      total_unique_identifiers: 2,
      shared_identifier_count: 1,
      collision_pair_count: 1,
      high_critical_collision_count: 1,
      by_kind: [
        { key: "email", count: 1 },
        { key: "handle", count: 1 },
      ],
      by_provenance: [
        { key: "COL", count: 2 },
        { key: "AI", count: 1 },
      ],
      provenance_mix: { collected: 2, external: 0, analyst: 0, analytical: 0, agent: 1 },
    },
    available_entity_kinds: ["person"],
    truncated: false,
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
    never_auto_merge: true,
  };
}

describe("identifierCorrelationState", () => {
  it("filters and sorts identifier clusters", () => {
    const state = createInitialIdentifierCorrelationState("tlp:green");
    const ranked = sortClusters(viewFixture().clusters);
    expect(ranked[0]?.collision_risk).toBe("high");
    const filtered = filterClusters(viewFixture().clusters, {
      ...state,
      kindFilter: "email",
      riskFilter: "high",
      provenanceFilter: "AI",
      query: "alice",
    });
    expect(filtered).toHaveLength(1);
    expect(filtered[0]?.kind).toBe("email");
  });

  it("filters collision pairs and builds query params", () => {
    const state = {
      ...createInitialIdentifierCorrelationState("tlp:green"),
      sharedOnly: true,
      kindFilter: "email" as const,
      query: "bob",
    };
    expect(filterPairs(viewFixture().collision_pairs, state)).toHaveLength(1);
    expect(toIdentifierCorrelationQuery(state, { markingCeiling: "tlp:green" })).toEqual(
      expect.objectContaining({
        shared_only: true,
        kinds: "email",
        q: "bob",
        marking_ceiling: "tlp:green",
      }),
    );
  });

  it("exports JSON, CSV, and Markdown identifier and collision reports", () => {
    const view = viewFixture();
    expect(formatIdentifierCorrelationJson(view)).toContain("alice@examplecorp.com");
    expect(formatIdentifierCorrelationCsv(view)).toContain("collision_risk");
    expect(formatIdentifierCollisionCsv(view)).toContain("merge_candidate");
    expect(formatIdentifierCorrelationMarkdown(view)).toContain("Collision pairs");
    expect(identifierCorrelationExportFilename("case 1", "md")).toBe(
      "identifier-correlation-case_1.md",
    );
  });
});
