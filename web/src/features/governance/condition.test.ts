import { describe, expect, it } from "vitest";
import {
  CONDITION_KINDS,
  conditionKindLabel,
  defaultCondition,
  describeCondition,
} from "./condition";

describe("governance condition helpers", () => {
  it("covers all five passive condition kinds", () => {
    expect(CONDITION_KINDS.map((item) => item.kind)).toEqual([
      "oql_match_count",
      "schema_violation",
      "bridge_detected",
      "cycle_detected",
      "cross_case_pivot",
    ]);
  });

  it("builds defaults and descriptions", () => {
    expect(defaultCondition("oql_match_count")).toEqual({
      type: "oql_match_count",
      query: "kind = domain",
      min_matches: 1,
    });
    expect(describeCondition(defaultCondition("schema_violation"))).toContain(
      "Schema violations",
    );
    expect(conditionKindLabel("bridge_detected")).toBe("Bridge detected");
  });
});
