import { describe, expect, it } from "vitest";
import { resolvePreferredCaseId } from "./caseSelection";

const cases = [
  { investigation: { id: "a1b2c3d4-e5f6-4abc-8000-000000000001", name: "Gotham Showcase" } },
  { investigation: { id: "01234567-89ab-4cde-8000-000000000001", name: "Example Corp" } },
];

describe("resolvePreferredCaseId", () => {
  it("resolves UUID, name, and unique prefix", () => {
    expect(resolvePreferredCaseId(cases, "a1b2c3d4-e5f6-4abc-8000-000000000001")).toBe(
      "a1b2c3d4-e5f6-4abc-8000-000000000001",
    );
    expect(resolvePreferredCaseId(cases, "Gotham Showcase")).toBe(
      "a1b2c3d4-e5f6-4abc-8000-000000000001",
    );
    expect(resolvePreferredCaseId(cases, "01234567")).toBe("01234567-89ab-4cde-8000-000000000001");
  });

  it("falls back to the first case when preferred is missing", () => {
    expect(resolvePreferredCaseId(cases, null)).toBe("a1b2c3d4-e5f6-4abc-8000-000000000001");
    expect(resolvePreferredCaseId([], "Gotham Showcase")).toBeNull();
  });
});
