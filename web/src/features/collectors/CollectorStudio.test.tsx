import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { CollectorStudioView, SidecarManifestValidationReport } from "../../api/types";
import { CollectorStudio } from "./CollectorStudio";

const studioView: CollectorStudioView = {
  safety: {
    passive_only: true,
    active_tools_refused: true,
    no_shell_execution: true,
    zero_writeback: true,
    provenance_enforced: "collected",
  },
  kpis: {
    builtin_passive_collector_count: 11,
    supported_entity_kinds_count: 8,
    custom_sidecar_count: 1,
    custom_sidecar_admitted: 0,
    custom_sidecar_refused: 1,
    case_snapshot_count: 2,
  },
  collectors: [
    {
      id: "dns",
      name: "DNS",
      source_tier: "built_in",
      mode: "passive",
      admitted: true,
      supported_entity_kinds: ["domain", "email"],
      provenance: "COL",
      description: "DNS records",
      requires_api_key: false,
      offline_safe: false,
      snapshot_count: 2,
    },
    {
      id: "probe",
      name: "probe",
      source_tier: "custom_sidecar",
      mode: "active_refused",
      admitted: false,
      refusal_reason: "external collector probe is marked active",
      supported_entity_kinds: ["domain"],
      provenance: "COL",
      description: "refused",
      requires_api_key: false,
      offline_safe: true,
    },
  ],
  compatibility: [{ entity_kind: "domain", collector_ids: ["dns"] }],
};

const refusedReport: SidecarManifestValidationReport = {
  valid: false,
  admitted: false,
  passive_compliant: false,
  zero_execution: true,
  zero_writeback: true,
  refusal_reasons: ["external collector probe is marked active"],
  warnings: [],
  parsed: { tool_name: "probe", mode: "active", supported_entity_kinds: ["domain"] },
};

function mockClient(): ApiClient {
  return {
    getCollectorStudio: vi.fn().mockResolvedValue(studioView),
    validateCollectorManifest: vi.fn().mockResolvedValue(refusedReport),
  } as unknown as ApiClient;
}

describe("CollectorStudio", () => {
  it("renders catalog KPIs, COL badges, and the compatibility matrix", async () => {
    render(<CollectorStudio client={mockClient()} caseId="case-1" caseMarking="tlp:green" />);
    expect(await screen.findByTestId("collector-studio")).toBeInTheDocument();
    expect(screen.getByTestId("collector-kpis")).toHaveTextContent("11");
    expect(screen.getByTestId("collector-table")).toHaveTextContent("DNS");
    expect(screen.getAllByTestId("provenance-badge")[0]).toHaveAttribute("data-badge", "COL");
    expect(screen.getByTestId("collector-matrix")).toHaveTextContent("domain");
  });

  it("shows locked safety invariants on the policy tab", async () => {
    const user = userEvent.setup();
    render(<CollectorStudio client={mockClient()} />);
    await screen.findByTestId("collector-studio");
    await user.click(screen.getByTestId("collector-tab-policy"));
    expect(screen.getByTestId("collector-policy")).toHaveTextContent("Passive-only built-ins");
    expect(screen.getByTestId("collector-policy")).toHaveTextContent("LOCKED");
  });

  it("dry-runs an active manifest and shows the refusal", async () => {
    const user = userEvent.setup();
    const client = mockClient();
    render(<CollectorStudio client={client} />);
    await screen.findByTestId("collector-studio");
    await user.click(screen.getByTestId("collector-tab-validator"));
    await user.click(screen.getByText("Sample active (refused)"));
    await user.click(screen.getByTestId("collector-validate"));
    await waitFor(() => {
      expect(client.validateCollectorManifest).toHaveBeenCalled();
    });
    expect(screen.getByTestId("collector-validation-report")).toHaveTextContent("REFUSED");
    expect(screen.getByTestId("collector-validation-report")).toHaveTextContent("marked active");
  });
});
