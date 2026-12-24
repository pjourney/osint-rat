import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { PivotMatrixReport } from "../../api/types";
import { BridgeMatrixPanel } from "./BridgeMatrixPanel";

const report: PivotMatrixReport = {
  cases: [
    {
      id: "a",
      name: "Alpha",
      marking: "tlp:clear",
      entity_count: 2,
      bridge_count: 1,
    },
    {
      id: "b",
      name: "Bravo",
      marking: "tlp:green",
      entity_count: 2,
      bridge_count: 1,
    },
  ],
  pairs: [
    {
      case_a_id: "a",
      case_b_id: "b",
      shared_count: 1,
      sample_keys: ["shared.example"],
    },
  ],
  bridges: [
    {
      kind: "domain",
      canonical_key: "shared.example",
      display_label: "shared.example",
      case_count: 2,
      highest_marking: "tlp:green",
      occurrences: [
        {
          investigation_id: "a",
          investigation_name: "Alpha",
          investigation_marking: "tlp:clear",
          entity_id: "e-a",
          short_ref: "E-1",
          entity_marking: "tlp:clear",
          provenance: "collected",
        },
        {
          investigation_id: "b",
          investigation_name: "Bravo",
          investigation_marking: "tlp:green",
          entity_id: "e-b",
          short_ref: "E-1",
          entity_marking: "tlp:green",
          provenance: "analyst",
        },
      ],
    },
  ],
};

function createClient(overrides: Partial<ApiClient> = {}): ApiClient {
  return {
    pivotMatrix: vi.fn(async () => report),
    ...overrides,
  } as unknown as ApiClient;
}

describe("BridgeMatrixPanel", () => {
  it("reloads on TLP ceiling change and filters bridges on pair click", async () => {
    const user = userEvent.setup();
    const pivotMatrix = vi.fn(async () => report);
    const onJumpToEntity = vi.fn();
    render(
      <BridgeMatrixPanel
        client={createClient({ pivotMatrix })}
        initialCeiling="all"
        onJumpToEntity={onJumpToEntity}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId("matrix-bridge-shared.example")).toBeInTheDocument();
    });
    expect(pivotMatrix).toHaveBeenCalledWith(
      expect.objectContaining({ minCases: 2 }),
    );

    await user.selectOptions(screen.getByTestId("matrix-ceiling"), "tlp:green");
    await waitFor(() => {
      expect(pivotMatrix).toHaveBeenCalledWith(
        expect.objectContaining({ ceiling: "tlp:green" }),
      );
    });

    await user.click(screen.getByTestId("matrix-cell-a-b"));
    expect(screen.getByTestId("matrix-pair-filter")).toHaveTextContent("Alpha ↔ Bravo");
    expect(screen.getByTestId("matrix-bridge-shared.example")).toBeInTheDocument();

    await user.click(screen.getByTestId("matrix-clear-pair"));
    expect(screen.queryByTestId("matrix-pair-filter")).not.toBeInTheDocument();

    await user.click(screen.getByTestId("matrix-occ-e-b"));
    expect(onJumpToEntity).toHaveBeenCalledWith({
      investigationId: "b",
      entityId: "e-b",
    });
  });
});
