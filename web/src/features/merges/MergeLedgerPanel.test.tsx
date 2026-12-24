import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { Entity, EntityMergeView } from "../../api/types";
import { MergeLedgerPanel } from "./MergeLedgerPanel";

const survivorEntity: Entity = {
  id: "e1",
  investigation_id: "c1",
  seq: 1,
  kind: "domain",
  value: "example.com",
  label: "Example",
  notes: "primary",
  provenance: "collected",
  fields: [],
  source_ids: [],
  created_at: "2024-01-01T00:00:00Z",
  updated_at: "2024-01-01T00:00:00Z",
};

const absorbedEntity: Entity = {
  id: "e2",
  investigation_id: "c1",
  seq: 2,
  kind: "hostname",
  value: "www.example.com",
  label: "",
  notes: "alias host",
  provenance: "external",
  fields: [],
  source_ids: [],
  created_at: "2024-01-01T00:00:00Z",
  updated_at: "2024-01-02T00:00:00Z",
};

const activeMerge: EntityMergeView = {
  id: "m1",
  investigation_id: "c1",
  kept_entity_id: "e1",
  absorbed_entity_id: "e2",
  absorbed_entity: {
    id: "e2",
    investigation_id: "c1",
    seq: 2,
    kind: "hostname",
    canonical_value: "www.example.com",
    label: "",
    notes: "alias host",
    provenance: "external",
    fields: [],
    source_ids: [],
    marking: "unmarked",
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-02T00:00:00Z",
  },
  repointed_state: {
    resolution_id: "r1",
    property_writes: [],
    source_writes: [],
    reparented_assertions: [],
    aliases_added: [],
    repointed_relationships: [],
  },
  reason: "analyst confirmed same host",
  merged_by: "analyst",
  merged_at: "2024-01-03T12:00:00Z",
  status: "active",
  survivor: {
    id: "e1",
    reference: "E-1",
    kind: "domain",
    value: "example.com",
    label: "Example",
    provenance: "collected",
  },
  actor: "analyst",
  created_at: "2024-01-03T12:00:00Z",
};

const unmergedMerge: EntityMergeView = {
  ...activeMerge,
  id: "m2",
  status: "unmerged",
  unmerged_at: "2024-01-04T00:00:00Z",
  unmerged_by: "analyst",
  unmerge_reason: "false positive",
};

function createClient(overrides: Partial<ApiClient> = {}): ApiClient {
  return {
    listMerges: vi.fn(async () => ({ merges: [activeMerge, unmergedMerge] })),
    listEntities: vi.fn(async () => ({ entities: [survivorEntity, absorbedEntity] })),
    mergeEntities: vi.fn(async () => ({
      merge: activeMerge,
      survivor: activeMerge.survivor,
    })),
    unmergeEntities: vi.fn(async () => ({
      merge: { ...activeMerge, status: "unmerged" as const, unmerged_at: "2024-01-05T00:00:00Z" },
      restored_entity: activeMerge.absorbed_entity,
    })),
    ...overrides,
  } as unknown as ApiClient;
}

describe("MergeLedgerPanel", () => {
  it("opens compare drawer, shows side-by-side diff, and gates merge on rationale", async () => {
    const user = userEvent.setup();
    const client = createClient({
      listMerges: vi.fn(async () => ({ merges: [] })),
    });
    const onSelectEntity = vi.fn();
    render(
      <MergeLedgerPanel
        client={client}
        caseId="c1"
        onSelectEntity={onSelectEntity}
      />,
    );

    await waitFor(() => expect(client.listMerges).toHaveBeenCalled());
    await user.click(screen.getByTestId("open-compare-merge"));
    expect(screen.getByTestId("merge-compare-drawer")).toBeInTheDocument();

    await user.selectOptions(screen.getByTestId("compare-survivor"), "e1");
    await user.selectOptions(screen.getByTestId("compare-absorbed"), "e2");
    await waitFor(() => {
      expect(screen.getByTestId("compare-diff-table")).toBeInTheDocument();
    });
    expect(screen.getByTestId("compare-row-kind")).toHaveTextContent("domain");
    expect(screen.getByTestId("compare-row-kind")).toHaveTextContent("hostname");
    expect(screen.getByTestId("confirm-reversible-merge")).toBeDisabled();

    const reasonInput = screen.getByTestId("compare-reason");
    await user.clear(reasonInput);
    await user.type(reasonInput, "same identity");
    await waitFor(() => {
      expect(reasonInput).toHaveValue("same identity");
      expect(screen.getByTestId("confirm-reversible-merge")).not.toBeDisabled();
    });
    await user.click(screen.getByTestId("confirm-reversible-merge"));
    await waitFor(() => {
      expect(client.mergeEntities).toHaveBeenCalledWith("c1", {
        survivor_id: "e1",
        absorbed_id: "e2",
        reason: "same identity",
      });
    });
  });

  it("filters ledger rows and confirms safe unmerge with entity jump", async () => {
    const user = userEvent.setup();
    let merges: EntityMergeView[] = [activeMerge, unmergedMerge];
    const listMerges = vi.fn(async () => ({ merges }));
    const unmergeEntities = vi.fn(async () => {
      merges = [
        {
          ...activeMerge,
          status: "unmerged",
          unmerged_at: "2024-01-05T00:00:00Z",
          unmerge_reason: "split identities",
        },
        unmergedMerge,
      ];
      return {
        merge: merges[0]!,
        restored_entity: activeMerge.absorbed_entity,
      };
    });
    const client = createClient({ listMerges, unmergeEntities });
    const onSelectEntity = vi.fn();
    render(
      <MergeLedgerPanel
        client={client}
        caseId="c1"
        onSelectEntity={onSelectEntity}
      />,
    );

    await waitFor(() => expect(screen.getByTestId("merge-row-m1")).toBeInTheDocument());
    expect(screen.getByTestId("merge-status-m1")).toHaveTextContent("ACTIVE");
    expect(screen.getByTestId("merge-status-m2")).toHaveTextContent("UNMERGED");

    await user.click(screen.getByTestId("merge-filter-active"));
    expect(screen.getByTestId("merge-row-m1")).toBeInTheDocument();
    expect(screen.queryByTestId("merge-row-m2")).not.toBeInTheDocument();

    await user.click(screen.getByTestId("survivor-chip-m1"));
    expect(onSelectEntity).toHaveBeenCalledWith("e1");

    await user.click(screen.getByTestId("unmerge-m1"));
    expect(screen.getByTestId("unmerge-confirm-m1")).toBeInTheDocument();
    expect(screen.getByTestId("unmerge-confirm-btn-m1")).toBeDisabled();
    const reasonInput = screen.getByTestId("unmerge-reason-m1");
    await user.clear(reasonInput);
    await user.type(reasonInput, "split identities");
    expect(reasonInput).toHaveValue("split identities");
    expect(screen.getByTestId("unmerge-confirm-btn-m1")).not.toBeDisabled();
    await user.click(screen.getByTestId("unmerge-confirm-btn-m1"));
    await waitFor(() => {
      expect(unmergeEntities).toHaveBeenCalledWith("c1", "m1", {
        reason: "split identities",
      });
    });
    await waitFor(() => {
      expect(screen.getByTestId("jump-restored-entity")).toBeInTheDocument();
    });
    await user.click(screen.getByTestId("jump-restored-entity"));
    expect(onSelectEntity).toHaveBeenCalledWith("e2");
  });

  it("accepts compare prefill from a resolution suggestion", async () => {
    const user = userEvent.setup();
    const client = createClient({
      listMerges: vi.fn(async () => ({ merges: [] })),
    });
    const onConsumed = vi.fn();
    render(
      <MergeLedgerPanel
        client={client}
        caseId="c1"
        comparePrefill={{
          survivorId: "e1",
          absorbedId: "e2",
          reason: "shared hostname",
        }}
        onComparePrefillConsumed={onConsumed}
        onSelectEntity={vi.fn()}
      />,
    );

    await waitFor(() => expect(screen.getByTestId("merge-compare-drawer")).toBeInTheDocument());
    expect(screen.getByTestId("compare-survivor")).toHaveValue("e1");
    expect(screen.getByTestId("compare-absorbed")).toHaveValue("e2");
    expect(screen.getByTestId("compare-reason")).toHaveValue("shared hostname");
    expect(onConsumed).toHaveBeenCalled();
    expect(screen.getByTestId("confirm-reversible-merge")).not.toBeDisabled();
    await user.click(screen.getByTestId("confirm-reversible-merge"));
    await waitFor(() => {
      expect(client.mergeEntities).toHaveBeenCalled();
    });
  });
});
