import { describe, expect, it } from "vitest";
import type { CollectorSnapshot, SnapshotDelta } from "../../api/types";
import {
  buildDiffRows,
  canCompareLatestVsPrevious,
  computeSnapshotTelemetry,
  createInitialSnapshotState,
  emptyLedgerMessage,
  filterDiffRows,
  filterSnapshots,
  findPreviousRun,
  formatSnapshotPairLabel,
  metricTotals,
  patchSnapshotState,
  resolveLatestVsPrevious,
  uniqueCollectors,
  uniqueTargets,
} from "./snapshotState";

function snapshot(
  partial: Partial<CollectorSnapshot> & Pick<CollectorSnapshot, "id">,
): CollectorSnapshot {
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
      head_provenance: "collected",
    },
  ],
};

describe("snapshotState", () => {
  it("creates initial state with optional case marking ceiling", () => {
    expect(createInitialSnapshotState("tlp:green").maxMarking).toBe("tlp:green");
    expect(createInitialSnapshotState("unmarked").maxMarking).toBe("");
    expect(patchSnapshotState(createInitialSnapshotState(), { kindFilter: "added" }).kindFilter).toBe(
      "added",
    );
  });

  it("filters the ledger by search query", () => {
    expect(filterSnapshots(LEDGER, "rdap")).toHaveLength(1);
    expect(filterSnapshots(LEDGER, "example.com")).toHaveLength(2);
    expect(filterSnapshots(LEDGER, "")).toHaveLength(3);
  });

  it("finds the previous run and latest-vs-previous pair", () => {
    const previous = findPreviousRun(LEDGER, LEDGER[0]!);
    expect(previous?.id).toBe("snap-old");
    expect(findPreviousRun(LEDGER, LEDGER[2]!)).toBeNull();
    const pair = resolveLatestVsPrevious(LEDGER, { collector: "dns" });
    expect(pair?.baseline.id).toBe("snap-old");
    expect(pair?.compare.id).toBe("snap-new");
    expect(canCompareLatestVsPrevious(LEDGER, { collector: "rdap" })).toBe(false);
    expect(canCompareLatestVsPrevious(LEDGER, { collector: "dns" })).toBe(true);
  });

  it("builds typed diff rows and filters them", () => {
    const rows = buildDiffRows(SAMPLE_DELTA);
    expect(rows.some((row) => row.kind === "added" && row.entityId === "entity-new")).toBe(
      true,
    );
    expect(rows.some((row) => row.kind === "removed" && row.entityId === "entity-old")).toBe(
      true,
    );
    expect(rows.some((row) => row.kind === "changed" && row.label === "ttl")).toBe(true);
    expect(filterDiffRows(rows, "added", "all")).toHaveLength(1);
    expect(filterDiffRows(rows, "all", "assertions")).toHaveLength(1);
  });

  it("computes deterministic telemetry and empty-state copy", () => {
    const metrics = metricTotals(SAMPLE_DELTA);
    expect(metrics).toEqual({ added: 1, removed: 1, changed: 1 });
    const telemetry = computeSnapshotTelemetry(LEDGER, SAMPLE_DELTA);
    expect(telemetry.totalSnapshots).toBe(3);
    expect(telemetry.distinctCollectors).toBe(2);
    expect(telemetry.distinctTargets).toBe(2);
    expect(telemetry.added).toBe(1);
    expect(uniqueCollectors(LEDGER)).toEqual(["dns", "rdap"]);
    expect(uniqueTargets(LEDGER)).toEqual(["example.com", "other.example"]);
    expect(emptyLedgerMessage(0)).toContain("No passive collector snapshots yet");
    expect(emptyLedgerMessage(1)).toContain("Only one passive snapshot");
    expect(formatSnapshotPairLabel("aaaaaaaa", "bbbbbbbb")).toBe("A aaaaaaaa → B bbbbbbbb");
  });
});
