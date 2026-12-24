import { describe, expect, it } from "vitest";
import type { PivotMatrixBridge, PivotMatrixPair } from "../../api/types";
import {
  bridgeTouchesPair,
  ceilingToApi,
  cellIntensity,
  clearMatrixPair,
  createInitialMatrixUiState,
  filterBridgesForPair,
  findPairCell,
  maxSharedCount,
  normalizePairKey,
  pairFilterLabel,
  pairKeyEquals,
  selectMatrixPair,
  setMatrixCeiling,
  setMatrixKind,
  setMatrixMinCases,
} from "./matrixState";

const bridges: PivotMatrixBridge[] = [
  {
    kind: "domain",
    canonical_key: "shared.example",
    display_label: "Shared",
    case_count: 2,
    highest_marking: "tlp:green",
    occurrences: [
      {
        investigation_id: "a",
        investigation_name: "Alpha",
        investigation_marking: "tlp:clear",
        entity_id: "e1",
        short_ref: "E-1",
        entity_marking: "tlp:clear",
        provenance: "collected",
      },
      {
        investigation_id: "b",
        investigation_name: "Bravo",
        investigation_marking: "tlp:green",
        entity_id: "e2",
        short_ref: "E-1",
        entity_marking: "tlp:green",
        provenance: "analyst",
      },
    ],
  },
  {
    kind: "ip",
    canonical_key: "192.0.2.1",
    display_label: "192.0.2.1",
    case_count: 3,
    highest_marking: "tlp:amber",
    occurrences: [
      {
        investigation_id: "a",
        investigation_name: "Alpha",
        investigation_marking: "tlp:clear",
        entity_id: "e3",
        short_ref: "E-2",
        entity_marking: "tlp:clear",
        provenance: "collected",
      },
      {
        investigation_id: "b",
        investigation_name: "Bravo",
        investigation_marking: "tlp:green",
        entity_id: "e4",
        short_ref: "E-2",
        entity_marking: "tlp:amber",
        provenance: "collected",
      },
      {
        investigation_id: "c",
        investigation_name: "Charlie",
        investigation_marking: "tlp:clear",
        entity_id: "e5",
        short_ref: "E-1",
        entity_marking: "tlp:clear",
        provenance: "external",
      },
    ],
  },
];

const pairs: PivotMatrixPair[] = [
  {
    case_a_id: "a",
    case_b_id: "b",
    shared_count: 2,
    sample_keys: ["Shared", "192.0.2.1"],
  },
  {
    case_a_id: "a",
    case_b_id: "c",
    shared_count: 1,
    sample_keys: ["192.0.2.1"],
  },
];

describe("matrixState", () => {
  it("normalizes pair keys and toggles selection", () => {
    let state = createInitialMatrixUiState("tlp:green");
    expect(ceilingToApi(state.ceiling)).toBe("tlp:green");
    state = setMatrixCeiling(state, "all");
    expect(ceilingToApi(state.ceiling)).toBeUndefined();
    state = setMatrixKind(state, "domain");
    state = setMatrixMinCases(state, 3);
    expect(state.kind).toBe("domain");
    expect(state.minCases).toBe(3);

    state = selectMatrixPair(state, "b", "a");
    expect(state.selectedPair).toEqual(normalizePairKey("a", "b"));
    state = selectMatrixPair(state, "a", "b");
    expect(state.selectedPair).toBeNull();
    state = selectMatrixPair(state, "a", "c");
    state = clearMatrixPair(state);
    expect(state.selectedPair).toBeNull();
  });

  it("finds pair cells and computes intensity", () => {
    expect(findPairCell(pairs, "b", "a")?.shared_count).toBe(2);
    expect(findPairCell(pairs, "c", "b")).toBeNull();
    expect(maxSharedCount(pairs)).toBe(2);
    expect(cellIntensity(0, 2)).toBe(0);
    expect(cellIntensity(1, 2)).toBe(0.5);
    expect(cellIntensity(2, 2)).toBe(1);
  });

  it("filters bridges to the selected case pair", () => {
    const pair = normalizePairKey("a", "b");
    const domainBridge = bridges[0]!;
    const ipBridge = bridges[1]!;
    expect(bridgeTouchesPair(domainBridge, pair)).toBe(true);
    expect(bridgeTouchesPair(ipBridge, pair)).toBe(true);
    expect(bridgeTouchesPair(domainBridge, normalizePairKey("a", "c"))).toBe(false);
    const filtered = filterBridgesForPair(bridges, pair);
    expect(filtered).toHaveLength(2);
    expect(filterBridgesForPair(bridges, normalizePairKey("a", "c"))).toHaveLength(1);
    expect(filterBridgesForPair(bridges, null)).toHaveLength(2);
    expect(
      pairFilterLabel(pair, [
        { id: "a", name: "Alpha", marking: "tlp:clear", entity_count: 1, bridge_count: 1 },
        { id: "b", name: "Bravo", marking: "tlp:green", entity_count: 1, bridge_count: 1 },
      ]),
    ).toBe("Alpha ↔ Bravo");
    expect(pairKeyEquals(pair, { caseAId: "a", caseBId: "b" })).toBe(true);
  });
});
