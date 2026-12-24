/** Pure helpers for the Cross-Case Bridge Matrix workbench (zero side effects). */

import type {
  Marking,
  PivotMatrixBridge,
  PivotMatrixCase,
  PivotMatrixPair,
  PivotMatrixReport,
} from "../../api/types";

export type CeilingFilter = "all" | Marking;

export type MinCasesFilter = 2 | 3;

export type CasePairKey = {
  caseAId: string;
  caseBId: string;
};

export type MatrixUiState = {
  ceiling: CeilingFilter;
  kind: string;
  minCases: MinCasesFilter;
  selectedPair: CasePairKey | null;
};

export const CEILING_OPTIONS: Array<{ value: CeilingFilter; label: string }> = [
  { value: "all", label: "All" },
  { value: "tlp:clear", label: "TLP:CLEAR" },
  { value: "tlp:green", label: "TLP:GREEN" },
  { value: "tlp:amber", label: "TLP:AMBER" },
  { value: "tlp:amber+strict", label: "TLP:AMBER+STRICT" },
  { value: "tlp:red", label: "TLP:RED" },
];

export const MIN_CASES_OPTIONS: Array<{ value: MinCasesFilter; label: string }> = [
  { value: 2, label: "2+" },
  { value: 3, label: "3+" },
];

export const ENTITY_KIND_OPTIONS: string[] = [
  "",
  "domain",
  "ip",
  "hostname",
  "email",
  "person",
  "organization",
  "url",
  "username",
  "asn",
  "phone",
  "certificate",
  "file",
  "repository",
  "location",
];

export function createInitialMatrixUiState(ceiling: CeilingFilter = "all"): MatrixUiState {
  return {
    ceiling,
    kind: "",
    minCases: 2,
    selectedPair: null,
  };
}

export function setMatrixCeiling(state: MatrixUiState, ceiling: CeilingFilter): MatrixUiState {
  return { ...state, ceiling, selectedPair: null };
}

export function setMatrixKind(state: MatrixUiState, kind: string): MatrixUiState {
  return { ...state, kind, selectedPair: null };
}

export function setMatrixMinCases(state: MatrixUiState, minCases: MinCasesFilter): MatrixUiState {
  return { ...state, minCases, selectedPair: null };
}

export function selectMatrixPair(
  state: MatrixUiState,
  caseAId: string,
  caseBId: string,
): MatrixUiState {
  const normalized = normalizePairKey(caseAId, caseBId);
  if (
    state.selectedPair &&
    state.selectedPair.caseAId === normalized.caseAId &&
    state.selectedPair.caseBId === normalized.caseBId
  ) {
    return { ...state, selectedPair: null };
  }
  return { ...state, selectedPair: normalized };
}

export function clearMatrixPair(state: MatrixUiState): MatrixUiState {
  return { ...state, selectedPair: null };
}

export function normalizePairKey(caseAId: string, caseBId: string): CasePairKey {
  if (caseAId <= caseBId) {
    return { caseAId, caseBId };
  }
  return { caseAId: caseBId, caseBId: caseAId };
}

export function pairKeyEquals(left: CasePairKey | null, right: CasePairKey | null): boolean {
  if (!left || !right) {
    return left === right;
  }
  const normalizedLeft = normalizePairKey(left.caseAId, left.caseBId);
  const normalizedRight = normalizePairKey(right.caseAId, right.caseBId);
  return (
    normalizedLeft.caseAId === normalizedRight.caseAId &&
    normalizedLeft.caseBId === normalizedRight.caseBId
  );
}

export function findPairCell(
  pairs: PivotMatrixPair[],
  caseAId: string,
  caseBId: string,
): PivotMatrixPair | null {
  const wanted = normalizePairKey(caseAId, caseBId);
  return (
    pairs.find(
      (pair) =>
        (pair.case_a_id === wanted.caseAId && pair.case_b_id === wanted.caseBId) ||
        (pair.case_a_id === wanted.caseBId && pair.case_b_id === wanted.caseAId),
    ) ?? null
  );
}

export function maxSharedCount(pairs: PivotMatrixPair[]): number {
  let max = 0;
  for (const pair of pairs) {
    if (pair.shared_count > max) {
      max = pair.shared_count;
    }
  }
  return max;
}

/** 0..1 intensity for heatmap shading; empty cells stay 0. */
export function cellIntensity(sharedCount: number, maxShared: number): number {
  if (sharedCount <= 0 || maxShared <= 0) {
    return 0;
  }
  return sharedCount / maxShared;
}

export function bridgeTouchesPair(bridge: PivotMatrixBridge, pair: CasePairKey): boolean {
  const caseIds = new Set(bridge.occurrences.map((occurrence) => occurrence.investigation_id));
  return caseIds.has(pair.caseAId) && caseIds.has(pair.caseBId);
}

export function filterBridgesForPair(
  bridges: PivotMatrixBridge[],
  pair: CasePairKey | null,
): PivotMatrixBridge[] {
  if (!pair) {
    return bridges;
  }
  return bridges.filter((bridge) => bridgeTouchesPair(bridge, pair));
}

export function caseNameById(cases: PivotMatrixCase[]): Map<string, string> {
  const map = new Map<string, string>();
  for (const item of cases) {
    map.set(item.id, item.name);
  }
  return map;
}

export function pairFilterLabel(
  pair: CasePairKey,
  cases: PivotMatrixCase[],
): string {
  const names = caseNameById(cases);
  const left = names.get(pair.caseAId) ?? pair.caseAId.slice(0, 8);
  const right = names.get(pair.caseBId) ?? pair.caseBId.slice(0, 8);
  return `${left} ↔ ${right}`;
}

export function ceilingToApi(ceiling: CeilingFilter): Marking | undefined {
  if (ceiling === "all") {
    return undefined;
  }
  return ceiling;
}

export function emptyMatrixReport(): PivotMatrixReport {
  return { cases: [], pairs: [], bridges: [] };
}
