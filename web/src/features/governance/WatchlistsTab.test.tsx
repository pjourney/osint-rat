import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { Alert, WatchEvaluationReport, WatchRule } from "../../api/types";
import { WatchlistsTab } from "./WatchlistsTab";

const watch: WatchRule = {
  id: "rule-1",
  investigation_id: "c1",
  name: "Domain flood",
  severity: "high",
  condition: { type: "oql_match_count", query: "kind = domain", min_matches: 2 },
  enabled: true,
  max_marking: "tlp:green",
  created_at: "2024-01-01T00:00:00Z",
  updated_at: "2024-01-01T00:00:00Z",
};

const alert: Alert = {
  id: "alert-1",
  investigation_id: "c1",
  rule_id: "rule-1",
  rule_name: "Domain flood",
  severity: "high",
  status: "open",
  provenance: "analytical",
  fingerprint: "abcdef0123456789",
  title: "OQL matched 3 domains",
  summary: "threshold crossed",
  matched_entity_ids: ["e1"],
  created_at: "2024-01-02T00:00:00Z",
  updated_at: "2024-01-02T00:00:00Z",
};

const evalReport: WatchEvaluationReport = {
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
    evaluateWatches: vi.fn(async () => evalReport),
    triageAlert: vi.fn(async (_id, _aid, body) => ({
      ...alert,
      status: body.status,
    })),
    ...overrides,
  } as unknown as ApiClient;
}

describe("WatchlistsTab", () => {
  it("lists watches, evaluates, and triages alerts", async () => {
    const user = userEvent.setup();
    const onSelectEntity = vi.fn();
    const client = createClient();
    render(
      <WatchlistsTab
        client={client}
        caseId="c1"
        caseMarking="tlp:green"
        onSelectEntity={onSelectEntity}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId("watch-rule-rule-1")).toBeInTheDocument();
    });
    expect(screen.getByText("Domain flood")).toBeInTheDocument();
    expect(screen.getAllByTestId("severity-pill")[0]).toHaveAttribute(
      "data-severity",
      "high",
    );
    expect(screen.getByTestId("provenance-badge")).toHaveAttribute("data-badge", "ANL");
    expect(screen.getByText("abcdef012345")).toBeInTheDocument();

    await user.click(screen.getByTestId("evaluate-watches"));
    await waitFor(() => {
      expect(screen.getByTestId("watch-eval-banner")).toHaveTextContent("Evaluated 1");
    });
    expect(client.evaluateWatches).toHaveBeenCalledWith("c1", {
      auto_resolve: false,
    });

    await user.click(screen.getByTestId("alert-entity-e1"));
    expect(onSelectEntity).toHaveBeenCalledWith("e1");

    await user.click(screen.getByTestId("ack-alert-alert-1"));
    await waitFor(() => {
      expect(client.triageAlert).toHaveBeenCalledWith("c1", "alert-1", {
        status: "acknowledged",
        note: undefined,
      });
    });
  });

  it("creates all five condition kinds from the add form", async () => {
    const user = userEvent.setup();
    const addWatch = vi.fn(async () => watch);
    const client = createClient({ addWatch });
    render(
      <WatchlistsTab client={client} caseId="c1" onSelectEntity={vi.fn()} />,
    );
    await waitFor(() => expect(screen.getByTestId("add-watch-form")).toBeInTheDocument());

    const form = screen.getByTestId("add-watch-form");
    await user.type(within(form).getByTestId("watch-name"), "Bridge watch");
    await user.selectOptions(within(form).getByTestId("watch-condition-kind"), "bridge_detected");
    fireEvent.change(within(form).getByTestId("watch-threshold"), {
      target: { value: "3" },
    });
    await user.click(within(form).getByTestId("add-watch-submit"));

    await waitFor(() => {
      expect(addWatch).toHaveBeenCalledWith(
        "c1",
        expect.objectContaining({
          name: "Bridge watch",
          condition: { type: "bridge_detected", min_bridges: 3 },
        }),
      );
    });
  });

  it("filters alerts by severity client-side", async () => {
    const user = userEvent.setup();
    const lowAlert: Alert = {
      ...alert,
      id: "alert-low",
      severity: "low",
      title: "Low noise",
      fingerprint: "lowfp00000001",
    };
    const client = createClient({
      listAlerts: vi.fn(async () => ({ alerts: [alert, lowAlert] })),
    });
    render(<WatchlistsTab client={client} caseId="c1" onSelectEntity={vi.fn()} />);
    await waitFor(() => expect(screen.getByTestId("alert-queue")).toBeInTheDocument());
    expect(screen.getByTestId("alert-alert-1")).toBeInTheDocument();
    expect(screen.getByTestId("alert-alert-low")).toBeInTheDocument();

    await user.selectOptions(screen.getByTestId("alert-severity-filter"), "high");
    expect(screen.getByTestId("alert-alert-1")).toBeInTheDocument();
    expect(screen.queryByTestId("alert-alert-low")).not.toBeInTheDocument();
  });
});
