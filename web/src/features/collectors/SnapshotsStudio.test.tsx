import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { CollectorSnapshot, SnapshotDelta } from "../../api/types";
import { SnapshotsStudio } from "./SnapshotsStudio";
import {
  buildDiffRows,
  filterSnapshots,
  findPreviousRun,
} from "./snapshotHelpers";

function snapshot(partial: Partial<CollectorSnapshot> & Pick<CollectorSnapshot, "id">): CollectorSnapshot {
  return {
    investigation_id: "case-1",
    seq: 1,
    short_ref: "S-1",
    collector: "dns",
    target: "example.com",
    title: "DNS records for example.com",
    kind: "dns",
    collected_at: "2024-02-01T00:00:00Z",
    content_hash: "abcdef0123456789",
    provenance: "collected",
    status: "complete",
    summary: { entities: 2, relationships: 1, assertions: 0 },
    ...partial,
  };
}

const LEDGER: CollectorSnapshot[] = [
  snapshot({
    id: "snap-new",
    seq: 2,
    short_ref: "S-2",
    collected_at: "2024-02-01T00:00:00Z",
    content_hash: "hash-new-aaaaaaaa",
  }),
  snapshot({
    id: "snap-old",
    seq: 1,
    short_ref: "S-1",
    collected_at: "2024-01-01T00:00:00Z",
    content_hash: "hash-old-bbbbbbbb",
  }),
  snapshot({
    id: "snap-rdap",
    seq: 3,
    short_ref: "S-3",
    collector: "rdap",
    target: "other.example",
    title: "RDAP for other.example",
    collected_at: "2024-01-15T00:00:00Z",
    content_hash: "hash-rdap-cccccccc",
  }),
];

const SAMPLE_DELTA: SnapshotDelta = {
  mode: "source_run",
  investigation_id: "case-1",
  base_source_id: "snap-old",
  head_source_id: "snap-new",
  counts: {
    appeared_entities: 1,
    disappeared_entities: 1,
    changed_entities: 0,
    appeared_relationships: 0,
    disappeared_relationships: 0,
    added_assertions: 0,
    removed_assertions: 0,
    changed_assertions: 1,
  },
  appeared_entities: [
    {
      id: "entity-new",
      kind: "hostname",
      normalized_value: "new.example.com",
      label: "new.example.com",
      provenance: "collected",
    },
  ],
  disappeared_entities: [
    {
      id: "entity-old",
      kind: "hostname",
      normalized_value: "old.example.com",
      label: "old.example.com",
      provenance: "collected",
    },
  ],
  changed_entities: [],
  appeared_relationships: [],
  disappeared_relationships: [],
  added_assertions: [],
  removed_assertions: [],
  changed_assertions: [
    {
      entity_id: "entity-domain",
      key: "ttl",
      base_values: ["300"],
      head_values: ["60"],
    },
  ],
};

function createClient(overrides: Partial<ApiClient> = {}): ApiClient {
  return {
    listSnapshots: vi.fn(async () => ({ snapshots: LEDGER })),
    diffSnapshots: vi.fn(async () => SAMPLE_DELTA),
    ...overrides,
  } as unknown as ApiClient;
}

describe("snapshotHelpers", () => {
  it("filters the ledger by search query", () => {
    expect(filterSnapshots(LEDGER, "rdap")).toHaveLength(1);
    expect(filterSnapshots(LEDGER, "example.com")).toHaveLength(2);
    expect(filterSnapshots(LEDGER, "")).toHaveLength(3);
  });

  it("finds the previous run for the same collector and target", () => {
    const previous = findPreviousRun(LEDGER, LEDGER[0]!);
    expect(previous?.id).toBe("snap-old");
    expect(findPreviousRun(LEDGER, LEDGER[2]!)).toBeNull();
  });

  it("builds typed diff rows from SnapshotDelta", () => {
    const rows = buildDiffRows(SAMPLE_DELTA);
    expect(rows.some((row) => row.kind === "added" && row.entityId === "entity-new")).toBe(
      true,
    );
    expect(rows.some((row) => row.kind === "removed" && row.entityId === "entity-old")).toBe(
      true,
    );
    expect(rows.some((row) => row.kind === "changed" && row.label === "ttl")).toBe(true);
  });
});

describe("SnapshotsStudio", () => {
  it("renders the passive banner and filterable ledger", async () => {
    const user = userEvent.setup();
    const client = createClient();
    render(
      <SnapshotsStudio
        client={client}
        caseId="case-1"
        onSelectEntity={vi.fn()}
      />,
    );

    expect(screen.getByTestId("passive-only-banner")).toHaveTextContent("PASSIVE");
    await waitFor(() => expect(screen.getByTestId("snapshot-row-snap-new")).toBeInTheDocument());
    expect(screen.getAllByText("dns").length).toBeGreaterThan(0);
    expect(screen.getAllByText("example.com").length).toBeGreaterThan(0);

    await user.type(screen.getByTestId("snapshot-search"), "rdap");
    expect(screen.queryByTestId("snapshot-row-snap-new")).not.toBeInTheDocument();
    expect(screen.getByTestId("snapshot-row-snap-rdap")).toBeInTheDocument();
  });

  it("diffs Baseline A vs Compare B and opens entities in the inspector", async () => {
    const user = userEvent.setup();
    const onSelectEntity = vi.fn();
    const client = createClient();
    render(
      <SnapshotsStudio
        client={client}
        caseId="case-1"
        onSelectEntity={onSelectEntity}
      />,
    );

    await waitFor(() => expect(screen.getByTestId("snapshot-row-snap-old")).toBeInTheDocument());
    await user.click(screen.getByTestId("snapshot-baseline-snap-old"));
    await user.click(screen.getByTestId("snapshot-compare-snap-new"));

    await waitFor(() => expect(client.diffSnapshots).toHaveBeenCalledWith("case-1", {
      from: "snap-old",
      to: "snap-new",
    }));
    await waitFor(() => expect(screen.getByTestId("diff-metrics")).toBeInTheDocument());
    expect(screen.getByTestId("diff-metrics")).toHaveTextContent("+ Added");
    expect(screen.getByTestId("diff-row-entity:added:entity-new")).toBeInTheDocument();

    await user.click(screen.getByTestId("diff-open-entity-new"));
    expect(onSelectEntity).toHaveBeenCalledWith("entity-new");
  });

  it("Compare with Previous Run picks the prior collector+target snapshot", async () => {
    const user = userEvent.setup();
    const client = createClient();
    render(
      <SnapshotsStudio
        client={client}
        caseId="case-1"
        onSelectEntity={vi.fn()}
      />,
    );

    await waitFor(() => expect(screen.getByTestId("snapshot-previous-snap-new")).toBeInTheDocument());
    await user.click(screen.getByTestId("snapshot-previous-snap-new"));

    await waitFor(() =>
      expect(client.diffSnapshots).toHaveBeenCalledWith("case-1", {
        from: "snap-old",
        to: "snap-new",
      }),
    );
    await waitFor(() => expect(screen.getByTestId("diff-pair-label")).toHaveTextContent("A snap-old"));
    const metrics = screen.getByTestId("diff-metrics");
    expect(within(metrics).getByText("+ Added")).toBeInTheDocument();
    expect(within(metrics).getByText("− Removed")).toBeInTheDocument();
    expect(within(metrics).getByText("~ Changed")).toBeInTheDocument();
  });
});
