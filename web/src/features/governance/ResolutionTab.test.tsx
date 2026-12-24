import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { ResolutionSuggestionView } from "../../api/types";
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

function createClient(overrides: Partial<ApiClient> = {}): ApiClient {
  return {
    listResolutionSuggestions: vi.fn(async () => ({ suggestions: [suggestion] })),
    mergeResolution: vi.fn(async () => ({
      resolution: {
        id: "r1",
        investigation_id: "c1",
        seq: 1,
        canonical_id: "e1",
        constituent_ids: ["e1", "e2"],
        status: "active",
        reason: "same host",
        created_by: "analyst",
        created_at: "2024-01-03T00:00:00Z",
        property_writes: [],
        source_writes: [],
      },
      conflicts: suggestion.conflicts,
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
  it("shows evidence and conflicts, then confirms a merge", async () => {
    const user = userEvent.setup();
    const confirmSpy = vi.spyOn(window, "confirm").mockReturnValue(true);
    const onSelectEntity = vi.fn();
    const client = createClient();
    render(
      <ResolutionTab client={client} caseId="c1" onSelectEntity={onSelectEntity} />,
    );

    await waitFor(() => {
      expect(screen.getByTestId("suggestion-rule")).toHaveTextContent(
        "same_canonical_value",
      );
    });
    expect(screen.getByTestId("evidence-list")).toHaveTextContent("domain_or_hostname");
    expect(screen.getByTestId("conflict-panel")).toHaveTextContent("Alice");
    expect(screen.getByTestId("conflict-panel")).toHaveTextContent("Bob");

    await user.click(screen.getByTestId("open-entity-e2"));
    expect(onSelectEntity).toHaveBeenCalledWith("e2");

    await user.click(screen.getByTestId("survivor-e2"));
    await user.click(screen.getByTestId("confirm-merge-e1:e2"));
    await waitFor(() => {
      expect(client.mergeResolution).toHaveBeenCalledWith("c1", {
        entity_ids: ["e1", "e2"],
        canonical_id: "e2",
        reason: "shared hostname/domain value",
      });
    });
    expect(confirmSpy).toHaveBeenCalled();
    confirmSpy.mockRestore();
  });

  it("marks a pair as not-same without merging", async () => {
    const user = userEvent.setup();
    const client = createClient({
      listResolutionSuggestions: vi
        .fn()
        .mockResolvedValueOnce({ suggestions: [suggestion] })
        .mockResolvedValueOnce({ suggestions: [] }),
    });
    render(<ResolutionTab client={client} caseId="c1" onSelectEntity={vi.fn()} />);
    await waitFor(() => expect(screen.getByTestId("suggestion-e1:e2")).toBeInTheDocument());

    await user.click(screen.getByTestId("mark-not-same-e1:e2"));
    await waitFor(() => {
      expect(client.rejectResolution).toHaveBeenCalledWith("c1", {
        entity_a: "e1",
        entity_b: "e2",
        reason: "not the same identity",
      });
    });
    await waitFor(() => {
      expect(screen.getByTestId("resolution-banner")).toHaveTextContent("not-same");
    });
    expect(client.mergeResolution).not.toHaveBeenCalled();
  });
});
