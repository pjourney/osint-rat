import type { WatchCondition, WatchConditionKind } from "../../api/types";

export const CONDITION_KINDS: Array<{
  kind: WatchConditionKind;
  label: string;
}> = [
  { kind: "oql_match_count", label: "OQL match count" },
  { kind: "schema_violation", label: "Schema violations" },
  { kind: "bridge_detected", label: "Bridge detected" },
  { kind: "cycle_detected", label: "Cycle detected" },
  { kind: "cross_case_pivot", label: "Cross-case pivot" },
];

export function conditionKindLabel(kind: WatchConditionKind | string): string {
  const found = CONDITION_KINDS.find((item) => item.kind === kind);
  return found?.label ?? kind;
}

export function describeCondition(condition: WatchCondition): string {
  switch (condition.type) {
    case "oql_match_count":
      return `OQL ≥ ${condition.min_matches}: ${condition.query}`;
    case "schema_violation":
      return `Schema violations ≥ ${condition.min_violations}`;
    case "bridge_detected":
      return `Bridges ≥ ${condition.min_bridges}`;
    case "cycle_detected":
      return `Cycles ≥ ${condition.min_cycles} (len ≤ ${condition.max_cycle_len}, ${
        condition.directed ? "directed" : "undirected"
      })`;
    case "cross_case_pivot":
      return `Cross-case overlaps ≥ ${condition.min_overlaps}`;
  }
}

export function defaultCondition(kind: WatchConditionKind): WatchCondition {
  switch (kind) {
    case "oql_match_count":
      return { type: "oql_match_count", query: "kind = domain", min_matches: 1 };
    case "schema_violation":
      return { type: "schema_violation", min_violations: 1 };
    case "bridge_detected":
      return { type: "bridge_detected", min_bridges: 1 };
    case "cycle_detected":
      return {
        type: "cycle_detected",
        directed: true,
        max_cycle_len: 5,
        min_cycles: 1,
      };
    case "cross_case_pivot":
      return { type: "cross_case_pivot", min_overlaps: 1 };
  }
}
