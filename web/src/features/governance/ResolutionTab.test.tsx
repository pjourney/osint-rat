import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { EntityMergeView, ResolutionSuggestionView } from "../../api/types";
import { ResolutionTab } from "./ResolutionTab";

const suggestion: ResolutionSuggestionView = {
  score: 90,
  rule: "same_canonical_value",
  reason: "shared hostname/domain value",
  evidence: [
    {
      type: "canonical_value_match",
      kind: "domain_or_hostname",
      canonical: "example.com",
      left_value: "example.com",
      right_value: "EXAMPLE.COM",
    },
  ],
  conflicts: [
    {
      key: "owner",
      assertions: [
        {
          assertion_id: "a1",
          entity_id: "e1",
          value: "Alice",
          provenance: "collected",
          confidence: "high",
          asserted_at: "2024-01-01T00:00:00Z",
        },
        {
          assertion_id: "a2",
          entity_id: "e2",
          value: "Bob",
          provenance: "external",
          confidence: "medium",
          asserted_at: "2024-01-02T00:00:00Z",
        },
      ],
    },
  ],
  entities: [
    {
      id: "e1",
      reference: "E-1",
      kind: "domain",
      value: "example.com",
      label: "Example",
      provenance: "collected",
    },
    {
      id: "e2",
      reference: "E-2",
      kind: "hostname",
      value: "EXAMPLE.COM",
      label: "",
      provenance: "external",
    },
  ],
};

const mergeRecord: EntityMergeView = {
  id: "m1",
  investigation_id: "c1",
  kept_entity_id: "e1",
  absorbed_entity_id: "e2",
  absorbed_entity: {
    id: "e2",
    investigation_id: "c1",
    seq: 2,
    kind: "hostname",
    canonical_value: "EXAMPLE.COM",
    label: "",
    notes: "",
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
    reparented_assertions: ["a2"],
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

function createClient(overrides: Partial<ApiClient> = {}): ApiClient {
  return {
    listResolutionSuggestions: vi.fn(async () => ({ suggestions: [suggestion] })),
    listMerges: vi.fn(async () => ({ merges: [mergeRecord] })),
    listEntities: vi.fn(async () => ({
      entities: [
        {
          id: "e1",
          investigation_id: "c1",
          seq: 1,
          kind: "domain",
          value: "example.com",
          label: "Example",
          notes: "",
          provenance: "collected",
          fields: [],
          source_ids: [],
          created_at: "2024-01-01T00:00:00Z",
          updated_at: "2024-01-01T00:00:00Z",
        },
        {
          id: "e2",
          investigation_id: "c1",
          seq: 2,
          kind: "hostname",
          value: "EXAMPLE.COM",
          label: "",
          notes: "",
          provenance: "external",
          fields: [],
          source_ids: [],
          created_at: "2024-01-01T00:00:00Z",
          updated_at: "2024-01-02T00:00:00Z",
        },
      ],
    })),
    mergeEntities: vi.fn(async () => ({
      merge: mergeRecord,
      survivor: mergeRecord.survivor,
    })),
    unmergeEntities: vi.fn(async () => ({
      merge: { ...mergeRecord, status: "unmerged" as const, unmerged_at: "2024-01-05T00:00:00Z" },
      restored_entity: mergeRecord.absorbed_entity,
    })),
    rejectResolution: vi.fn(async () => ({
      investigation_id: "c1",
      entity_a: "e1",
      entity_b: "e2",
      reason: "not the same",
      created_at: "2024-01-03T00:00:00Z",
    })),
    ...overrides,
  } as unknown as ApiClient;
}

describe("ResolutionTab", () => {
  it("shows evidence and conflicts, then opens Compare & Merge from a suggestion", async () => {
    const user = userEvent.setup();
    const client = createClient();
    render(<ResolutionTab client={client} caseId="c1" onSelectEntity={vi.fn()} />);

    await waitFor(() => {
      expect(screen.getByTestId("suggestion-e1:e2")).toBeInTheDocument();
    });
    expect(screen.getByTestId("evidence-list")).toHaveTextContent("example.com");
    expect(screen.getByTestId("conflict-panel")).toHaveTextContent("Alice");

    await user.click(screen.getByTestId("compare-merge-e1:e2"));
    await waitFor(() => {
      expect(screen.getByTestId("merge-compare-drawer")).toBeInTheDocument();
    });
    expect(screen.getByTestId("compare-survivor")).toHaveValue("e1");
    expect(screen.getByTestId("compare-absorbed")).toHaveValue("e2");
    expect(screen.getByTestId("compare-reason")).toHaveValue("shared hostname/domain value");
  });

  it("marks a pair as not-same without merging", async () => {
    const user = userEvent.setup();
    const client = createClient();
    render(<ResolutionTab client={client} caseId="c1" onSelectEntity={vi.fn()} />);

    await waitFor(() => expect(screen.getByTestId("mark-not-same-e1:e2")).toBeInTheDocument());
    await user.click(screen.getByTestId("mark-not-same-e1:e2"));
    await waitFor(() => {
      expect(client.rejectResolution).toHaveBeenCalledWith("c1", {
        entity_a: "e1",
        entity_b: "e2",
        reason: "not the same identity",
      });
    });
    expect(client.mergeEntities).not.toHaveBeenCalled();
  });

  it("embeds the merge ledger studio with status badges", async () => {
    const client = createClient();
    render(<ResolutionTab client={client} caseId="c1" onSelectEntity={vi.fn()} />);

    await waitFor(() => {
      expect(screen.getByTestId("merge-ledger-studio")).toBeInTheDocument();
    });
    await waitFor(() => {
      expect(screen.getByTestId("merge-row-m1")).toHaveTextContent("analyst confirmed same host");
    });
    expect(screen.getByTestId("merge-status-m1")).toHaveTextContent("ACTIVE");
  });
});
