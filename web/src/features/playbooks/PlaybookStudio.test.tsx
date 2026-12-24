import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type {
  Entity,
  PlaybookCatalog,
  PlaybookCollectionHistory,
  PlaybookPlanReport,
  PlaybookRunReport,
} from "../../api/types";
import { PlaybookStudio } from "./PlaybookStudio";

const entities: Entity[] = [
  {
    id: "ent-domain",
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
];

const catalogEntry: PlaybookCatalog["playbooks"][number] = {
  id: "domain-infra",
  name: "Domain infrastructure",
  description: "Passive DNS",
  target_kinds: ["domain"],
  steps: [
    {
      index: 0,
      kind: "collect",
      collector_or_tool: "dns_passive",
      mode: "passive",
      expected_provenance: "COL",
      required_inputs: ["domain seed"],
      requires_network: false,
      safety: "ok",
      detail: "Look up DNS",
    },
  ],
  passive_only: true,
  origin: "bundled",
  step_count: 1,
  executable: true,
};

const planReport: PlaybookPlanReport = {
  playbook_id: "domain-infra",
  playbook_name: "Domain infrastructure",
  target_kinds: ["domain"],
  passive_only: true,
  zero_writeback: true,
  estimated_step_count: 1,
  selected_entity_count: 1,
  matched_entity_count: 1,
  passive_safety: {
    ok: true,
    passive_only: true,
    checked_steps: 1,
    refused_steps: 0,
  },
  steps: [
    {
      index: 0,
      kind: "collect",
      collector_or_tool: "dns_passive",
      mode: "passive",
      expected_provenance: "COL",
      requires_network: false,
      safety: "ok",
      matched_entities: [
        {
          id: "ent-domain",
          short_ref: "E001",
          kind: "domain",
          value: "example.com",
          label: "Example",
        },
      ],
      skipped: [],
      detail: "ok",
    },
  ],
  skipped_entities: [],
  warnings: [],
};

const runReport: PlaybookRunReport = {
  dry_run: true,
  executed: false,
  passive_safety: planReport.passive_safety,
  plan: planReport,
  message: "HTTP live execution refused",
};

const history: PlaybookCollectionHistory = {
  playbook_runs: [
    {
      id: "run-1",
      kind: "playbook_run",
      playbook_id: "domain-infra",
      playbook_name: "Domain infrastructure",
      seed_kind: "domain",
      seed_value: "example.com",
      target_entity_ids: ["ent-domain"],
      dry_run: true,
      automation: false,
      status: "succeeded",
      summary: "planned",
      provenance: "COL",
      created_at: "2024-02-01T00:00:00Z",
    },
  ],
  collector_snapshots: [],
};

function createClient(overrides: Partial<ApiClient> = {}): ApiClient {
  return {
    listInvestigationPlaybooks: vi.fn(async () => ({
      playbooks: [catalogEntry],
      passive_only: true as const,
    })),
    listPlaybookRuns: vi.fn(async () => history),
    planPlaybook: vi.fn(async () => planReport),
    runPlaybook: vi.fn(async () => runReport),
    ...overrides,
  } as unknown as ApiClient;
}

describe("PlaybookStudio", () => {
  it("renders catalog rail with passive badges and pipeline steps", async () => {
    render(
      <PlaybookStudio
        client={createClient()}
        caseId="c1"
        entities={entities}
        onSelectEntity={vi.fn()}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("playbook-catalog-domain-infra")).toBeInTheDocument();
    });
    expect(screen.getByText("PASSIVE ONLY")).toBeInTheDocument();
    await userEvent.click(screen.getByTestId("playbook-catalog-domain-infra"));
    expect(screen.getByTestId("playbook-step-0")).toBeInTheDocument();
    expect(screen.getByTestId("step-safety-0")).toHaveTextContent("PASSIVE OK");
  });

  it("runs dry-run plan and shows zero-writeback summary", async () => {
    const planPlaybook = vi.fn(async () => planReport);
    render(
      <PlaybookStudio
        client={createClient({ planPlaybook })}
        caseId="c1"
        entities={entities}
        caseMarking="tlp:clear"
        onSelectEntity={vi.fn()}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("playbook-catalog-domain-infra")).toBeInTheDocument();
    });
    await userEvent.click(screen.getByTestId("playbook-catalog-domain-infra"));
    await userEvent.click(screen.getByTestId("playbook-run-dry-plan"));
    await waitFor(() => {
      expect(screen.getByTestId("playbook-plan-report")).toBeInTheDocument();
    });
    expect(screen.getByTestId("plan-zero-writeback")).toHaveTextContent("zero_writeback=true");
    expect(planPlaybook).toHaveBeenCalledWith(
      "c1",
      "domain-infra",
      expect.objectContaining({ maxMarking: "tlp:clear" }),
    );
  });

  it("requires confirmation then calls runPlaybook with dry_run", async () => {
    const runPlaybook = vi.fn(async () => runReport);
    render(
      <PlaybookStudio
        client={createClient({ runPlaybook })}
        caseId="c1"
        entities={entities}
        caseMarking="tlp:clear"
        onSelectEntity={vi.fn()}
        onOpenInGraph={vi.fn()}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("playbook-catalog-domain-infra")).toBeInTheDocument();
    });
    await userEvent.click(screen.getByTestId("playbook-catalog-domain-infra"));
    await userEvent.click(screen.getByTestId("playbook-run-dry-plan"));
    await waitFor(() => {
      expect(screen.getByTestId("playbook-execute-open")).toBeEnabled();
    });
    await userEvent.click(screen.getByTestId("playbook-execute-open"));
    expect(screen.getByTestId("playbook-execute-dialog")).toBeInTheDocument();
    await userEvent.click(screen.getByTestId("playbook-execute-confirm"));
    await waitFor(() => {
      expect(runPlaybook).toHaveBeenCalledWith(
        "c1",
        "domain-infra",
        expect.objectContaining({ dryRun: true }),
      );
    });
    expect(screen.getByTestId("playbook-run-report")).toHaveTextContent("executed=false");
    expect(screen.getByTestId("playbook-run-inspect-run-1")).toBeInTheDocument();
    expect(screen.getByTestId("playbook-run-graph-run-1")).toBeInTheDocument();
  });
});