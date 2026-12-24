import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { Alert, WatchEvaluationReport, WatchRule } from "../../api/types";
import { WatchTriagePanel } from "./WatchTriagePanel";

const watch: WatchRule = {
  id: "rule-1",
  investigation_id: "c1",
  name: "Domains",
  severity: "high",
  condition: { type: "oql_match_count", query: "kind = domain", min_matches: 1 },
  enabled: true,
  created_at: "2024-01-01T00:00:00Z",
  updated_at: "2024-01-01T00:00:00Z",
};

const alert: Alert = {
  id: "alert-1",
  investigation_id: "c1",
  rule_id: "rule-1",
  rule_name: "Domains",
  severity: "high",
  status: "open",
  provenance: "analytical",
  fingerprint: "abcdef1234567890",
  title: "Domain match",
  summary: "Found matching domains",
  matched_entity_ids: ["e1"],
  created_at: "2024-01-02T00:00:00Z",
  updated_at: "2024-01-02T00:00:00Z",
};

const report: WatchEvaluationReport = {
  evaluated_rules: 1,
  triggered_rules: 1,
  created_alerts: 1,
  deduped_alerts: 0,
  auto_resolved_alerts: 0,
  alerts: [alert],
};

function createClient(overrides: Partial<ApiClient> = {}): ApiClient {
  return {
    listWatches: vi.fn(async () => ({ watches: [watch] })),
    listAlerts: vi.fn(async () => ({ alerts: [alert] })),
    addWatch: vi.fn(async () => watch),
    updateWatch: vi.fn(async (_id, _ruleId, body) => ({
      ...watch,
      enabled: body.enabled ?? watch.enabled,
    })),
    deleteWatch: vi.fn(async () => watch),
    evaluateWatches: vi.fn(async () => report),
    triageAlert: vi.fn(async (_id, _alertId, body) => ({
      ...alert,
      status: body.status,
      triage_note: body.note ?? null,
    })),
    ...overrides,
  } as unknown as ApiClient;
}

describe("WatchTriagePanel", () => {
  it("shows KPIs, evaluates, toggles rules, and triages alerts", async () => {
    const user = userEvent.setup();
    const onSelectEntity = vi.fn();
    const client = createClient();
    render(
      <WatchTriagePanel
        client={client}
        caseId="c1"
        onSelectEntity={onSelectEntity}
      />,
    );

    await waitFor(() => expect(screen.getByTestId("watch-rule-rule-1")).toBeInTheDocument());
    expect(screen.getByTestId("watch-kpi-strip")).toHaveTextContent("Open Alerts");
    expect(screen.getByTestId("watch-kpi-strip")).toHaveTextContent("1");

    await user.click(screen.getByTestId("evaluate-watches"));
    await waitFor(() =>
      expect(screen.getByTestId("watch-eval-banner")).toHaveTextContent("Evaluated 1"),
    );
    expect(client.evaluateWatches).toHaveBeenCalledWith("c1", { auto_resolve: false });

    await user.click(screen.getByTestId("toggle-watch-rule-1"));
    await waitFor(() =>
      expect(client.updateWatch).toHaveBeenCalledWith("c1", "rule-1", { enabled: false }),
    );

    await user.click(screen.getByTestId("alert-entity-e1"));
    expect(onSelectEntity).toHaveBeenCalledWith("e1");

    await user.type(screen.getByTestId("triage-note-alert-1"), "looking");
    await user.click(screen.getByTestId("ack-alert-alert-1"));
    await waitFor(() =>
      expect(client.triageAlert).toHaveBeenCalledWith("c1", "alert-1", {
        status: "acknowledged",
        note: "looking",
      }),
    );
  });

  it("creates a watch rule from the builder", async () => {
    const user = userEvent.setup();
    const addWatch = vi.fn(async () => watch);
    const client = createClient({ addWatch });
    render(<WatchTriagePanel client={client} caseId="c1" onSelectEntity={vi.fn()} />);
    await waitFor(() => expect(screen.getByTestId("add-watch-form")).toBeInTheDocument());
    const form = screen.getByTestId("add-watch-form");
    await user.type(within(form).getByTestId("watch-name"), "Bridge watch");
    await user.selectOptions(within(form).getByTestId("watch-condition-kind"), "bridge_detected");
    fireEvent.change(within(form).getByTestId("watch-threshold"), {
      target: { value: "2" },
    });
    await user.click(within(form).getByTestId("add-watch-submit"));
    await waitFor(() =>
      expect(addWatch).toHaveBeenCalledWith(
        "c1",
        expect.objectContaining({
          name: "Bridge watch",
          condition: { type: "bridge_detected", min_bridges: 2 },
        }),
      ),
    );
  });

  it("filters alerts by severity and text", async () => {
    const user = userEvent.setup();
    const lowAlert: Alert = {
      ...alert,
      id: "alert-low",
      severity: "low",
      title: "Low noise",
      status: "open",
    };
    const client = createClient({
      listAlerts: vi.fn(async () => ({ alerts: [alert, lowAlert] })),
    });
    render(<WatchTriagePanel client={client} caseId="c1" onSelectEntity={vi.fn()} />);
    await waitFor(() => expect(screen.getByTestId("alert-queue")).toBeInTheDocument());
    expect(screen.getByTestId("alert-alert-1")).toBeInTheDocument();
    expect(screen.getByTestId("alert-alert-low")).toBeInTheDocument();
    await user.selectOptions(screen.getByTestId("alert-severity-filter"), "high");
    expect(screen.getByTestId("alert-alert-1")).toBeInTheDocument();
    expect(screen.queryByTestId("alert-alert-low")).not.toBeInTheDocument();
    await user.selectOptions(screen.getByTestId("alert-severity-filter"), "all");
    await user.type(screen.getByTestId("alert-text-filter"), "noise");
    expect(screen.queryByTestId("alert-alert-1")).not.toBeInTheDocument();
    expect(screen.getByTestId("alert-alert-low")).toBeInTheDocument();
  });
});
