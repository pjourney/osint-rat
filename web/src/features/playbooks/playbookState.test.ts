import { describe, expect, it } from "vitest";
import type {
  Entity,
  PlaybookCatalogEntry,
  PlaybookPlanReport,
  PlaybookRunHistoryItem,
} from "../../api/types";
import {
  buildPlaybookPlanExportRows,
  catalogStepSafetyBadge,
  clearEntityTargetSelection,
  collectCatalogTargetKinds,
  collectRunHistoryStatuses,
  entitiesMatchingPlaybook,
  escapeCsvField,
  filterPlaybookCatalog,
  filterPlaybookRunHistory,
  formatPlaybookPlanCsv,
  formatPlaybookPlanJson,
  groupSkipReasons,
  passiveSafetyBadge,
  selectAllMatchingEntityTargets,
  summarizePlaybookPlan,
  toggleEntityTargetSelection,
  canExecutePassivePlaybook,
} from "./playbookState";

const entities: Entity[] = [
  {
    id: "b-entity",
    investigation_id: "c1",
    seq: 2,
    kind: "ip",
    value: "192.0.2.1",
    label: "Edge",
    notes: "",
    provenance: "collected",
    fields: [],
    source_ids: [],
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
  },
  {
    id: "a-entity",
    investigation_id: "c1",
    seq: 1,
    kind: "domain",
    value: "example.com",
    label: "Example",
    notes: "",
    provenance: "analyst",
    fields: [],
    source_ids: [],
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
  },
];

const catalog: PlaybookCatalogEntry[] = [
  {
    id: "domain-infra",
    name: "Domain infrastructure",
    description: "Passive DNS and routing",
    target_kinds: ["domain"],
    steps: [],
    passive_only: true,
    origin: "bundled",
    step_count: 2,
    executable: true,
  },
  {
    id: "ip-pivot",
    name: "IP pivot",
    description: "Neighbor scan refused over HTTP",
    target_kinds: ["ip"],
    steps: [],
    passive_only: true,
    origin: "bundled",
    step_count: 1,
    executable: false,
    blocked_reason: "active tool",
  },
];

const planFixture: PlaybookPlanReport = {
  playbook_id: "domain-infra",
  playbook_name: "Domain infrastructure",
  target_kinds: ["domain"],
  passive_only: true,
  zero_writeback: true,
  estimated_step_count: 2,
  selected_entity_count: 1,
  matched_entity_count: 1,
  passive_safety: {
    ok: true,
    passive_only: true,
    checked_steps: 2,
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
          id: "a-entity",
          short_ref: "E001",
          kind: "domain",
          value: "example.com",
          label: "Example",
        },
      ],
      skipped: [
        {
          entity_id: null,
          value: "orphan",
          reason: "kind mismatch",
        },
      ],
      detail: "dns",
    },
    {
      index: 1,
      kind: "run_tool",
      collector_or_tool: "sidecar",
      mode: "active",
      requires_network: true,
      safety: "refused",
      blocked_reason: "HTTP refused",
      matched_entities: [],
      skipped: [],
      detail: "blocked",
    },
  ],
  skipped_entities: [
    {
      entity_id: "b-entity",
      reason: "kind mismatch",
    },
  ],
  warnings: ["deterministic dry-run"],
};

describe("playbook catalog filters", () => {
  it("filters by target kind and search text", () => {
    expect(filterPlaybookCatalog(catalog, "", "")).toHaveLength(2);
    expect(filterPlaybookCatalog(catalog, "", "domain")).toHaveLength(1);
    expect(filterPlaybookCatalog(catalog, "pivot", "")).toHaveLength(1);
    expect(collectCatalogTargetKinds(catalog)).toEqual(["domain", "ip"]);
  });
});

describe("entity target selection", () => {
  it("toggles, selects matching, and clears targets", () => {
    expect(toggleEntityTargetSelection([], "a-entity")).toEqual(["a-entity"]);
    expect(
      toggleEntityTargetSelection(["a-entity", "b-entity"], "a-entity"),
    ).toEqual(["b-entity"]);
    expect(selectAllMatchingEntityTargets(entities, ["domain"])).toEqual([
      "a-entity",
    ]);
    expect(entitiesMatchingPlaybook(entities, ["domain"])).toHaveLength(1);
    expect(clearEntityTargetSelection()).toEqual([]);
  });
});

describe("dry-run summarization", () => {
  it("counts matches, skips, and step eligibility", () => {
    expect(summarizePlaybookPlan(planFixture)).toEqual({
      totalStepMatches: 1,
      totalStepSkips: 1,
      eligibleStepCount: 1,
      refusedStepCount: 1,
      playbookLevelSkips: 1,
    });
  });
});

describe("skip reason grouping", () => {
  it("groups deterministically by reason label", () => {
    const grouped = groupSkipReasons([
      { reason: "kind mismatch", value: "a" },
      { reason: "kind mismatch", value: "b" },
      { reason: "above marking ceiling", value: "c" },
    ]);
    expect(grouped).toEqual([
      { reason: "above marking ceiling", count: 1 },
      { reason: "kind mismatch", count: 2 },
    ]);
  });
});

describe("passive safety badges", () => {
  it("maps ok and refused passive safety", () => {
    expect(passiveSafetyBadge(planFixture.passive_safety).label).toBe("PASSIVE OK");
    expect(
      passiveSafetyBadge({
        ok: false,
        passive_only: true,
        checked_steps: 2,
        refused_steps: 1,
        blocked_reason: "active tool",
      }).label,
    ).toBe("REFUSED");
    expect(catalogStepSafetyBadge("ok").tone).toBe("ok");
    expect(catalogStepSafetyBadge("refused", "blocked").detail).toBe("blocked");
  });
});

describe("run history filtering", () => {
  const runs: PlaybookRunHistoryItem[] = [
    {
      id: "run-1",
      kind: "playbook_run",
      playbook_id: "domain-infra",
      playbook_name: "Domain infrastructure",
      seed_kind: "domain",
      seed_value: "example.com",
      target_entity_ids: ["a-entity"],
      dry_run: true,
      automation: false,
      status: "succeeded",
      summary: "planned",
      provenance: "COL",
      created_at: "2024-02-01T00:00:00Z",
    },
    {
      id: "run-2",
      kind: "playbook_run",
      playbook_id: "ip-pivot",
      playbook_name: "IP pivot",
      seed_kind: "ip",
      seed_value: "192.0.2.1",
      target_entity_ids: [],
      dry_run: false,
      automation: false,
      status: "failed",
      summary: "refused",
      error: "active",
      provenance: "COL",
      created_at: "2024-01-01T00:00:00Z",
    },
  ];

  it("filters by search and status", () => {
    expect(
      filterPlaybookRunHistory(runs, { search: "domain", status: "" }),
    ).toHaveLength(1);
    expect(
      filterPlaybookRunHistory(runs, { search: "", status: "failed" }),
    ).toHaveLength(1);
    expect(collectRunHistoryStatuses(runs)).toEqual(["failed", "succeeded"]);
  });
});

describe("plan export helpers", () => {
  it("formats RFC 4180 CSV and JSON deterministically", () => {
    expect(escapeCsvField('say "hi", please')).toBe('"say ""hi"", please"');
    const rows = buildPlaybookPlanExportRows(planFixture);
    expect(rows).toHaveLength(2);
    const csv = formatPlaybookPlanCsv(rows);
    expect(csv).toContain("step_index,step_kind");
    expect(csv.endsWith("\r\n")).toBe(true);
    const json = formatPlaybookPlanJson(planFixture);
    expect(JSON.parse(json).playbook_id).toBe("domain-infra");
  });
});

describe("execute guard", () => {
  it("requires executable catalog entry and safe zero-writeback plan", () => {
    const executable = catalog[0] ?? null;
    const blocked = catalog[1] ?? null;
    expect(canExecutePassivePlaybook(planFixture, executable)).toBe(true);
    expect(canExecutePassivePlaybook(planFixture, blocked)).toBe(false);
    expect(canExecutePassivePlaybook(null, executable)).toBe(false);
  });
});