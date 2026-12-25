import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { IdentifierCorrelationView } from "../../api/types";
import { IdentifierCorrelationStudio } from "./IdentifierCorrelationStudio";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>("../../api/client");
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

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
      {
        cluster_id: "idc:email:alice@examplecorp.com",
        kind: "email",
        normalized_value: "alice@examplecorp.com",
        raw_variants: ["Alice@ExampleCorp.com"],
        entity_count: 2,
        sighting_count: 2,
        collision_risk: "high",
        provenance_mix: { collected: 1, external: 0, analyst: 0, analytical: 0, agent: 1 },
        source_fields: ["fields.email"],
        sightings: [
          {
            entity_id: "alice",
            entity_name: "Alice Example",
            entity_kind: "person",
            field: "fields.email",
            raw_value: "Alice@ExampleCorp.com",
            provenance: "collected",
            provenance_badge: "COL",
            confidence: "unknown",
          },
        ],
      },
    ],
    collision_pairs: [
      {
        pair_id: "icp:alice:bob",
        left_entity_id: "alice",
        right_entity_id: "bob",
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
      total_unique_identifiers: 1,
      shared_identifier_count: 1,
      collision_pair_count: 1,
      high_critical_collision_count: 1,
      by_kind: [{ key: "email", count: 1 }],
      by_provenance: [
        { key: "COL", count: 1 },
        { key: "AI", count: 1 },
      ],
      provenance_mix: { collected: 1, external: 0, analyst: 0, analytical: 0, agent: 1 },
    },
    available_entity_kinds: ["person"],
    truncated: false,
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
    never_auto_merge: true,
  };
}

describe("IdentifierCorrelationStudio", () => {
  it("renders KPIs, directory, inspector, and pivots", async () => {
    const user = userEvent.setup();
    const getIdentifierCorrelationStudio = vi.fn().mockResolvedValue(viewFixture());
    const onOpenResolution = vi.fn();
    const onOpenDossier360 = vi.fn();
    const onOpenEgoNetwork = vi.fn();
    const onOpenGraph = vi.fn();
    render(
      <IdentifierCorrelationStudio
        client={{ getIdentifierCorrelationStudio } as unknown as ApiClient}
        caseId="case-1"
        caseMarking="tlp:green"
        selectedEntityId="alice"
        onSelectEntity={vi.fn()}
        onOpenResolution={onOpenResolution}
        onOpenDossier360={onOpenDossier360}
        onOpenEgoNetwork={onOpenEgoNetwork}
        onOpenGraph={onOpenGraph}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("identifier-correlation-kpis")).toHaveTextContent("1 identifiers");
    });
    expect(screen.getByTestId("identifier-correlation-inspector")).toHaveTextContent(
      "alice@examplecorp.com",
    );
    expect(screen.getByTestId("identifier-correlation-provenance")).toHaveTextContent("COL");
    expect(screen.getByTestId("identifier-correlation-provenance")).toHaveTextContent("AI");
    await user.click(screen.getByTestId("identifier-correlation-open-resolution"));
    expect(onOpenResolution).toHaveBeenCalled();
    await user.click(screen.getByTestId("identifier-correlation-open-dossier"));
    expect(onOpenDossier360).toHaveBeenCalledWith("alice");
    await user.click(screen.getByTestId("identifier-correlation-open-ego"));
    expect(onOpenEgoNetwork).toHaveBeenCalledWith("alice");
    await user.click(screen.getByTestId("identifier-correlation-open-graph"));
    expect(onOpenGraph).toHaveBeenCalledWith("alice");
    await user.click(screen.getByTestId("identifier-correlation-tab-pairs"));
    expect(screen.getByTestId("identifier-correlation-pair-icp:alice:bob")).toHaveTextContent(
      "same-kind merge candidate",
    );
    await user.click(screen.getByTestId("identifier-correlation-kind-pill-email"));
    await waitFor(() => {
      expect(getIdentifierCorrelationStudio).toHaveBeenCalledWith(
        "case-1",
        expect.objectContaining({ kinds: "email" }),
      );
    });
  });
});
