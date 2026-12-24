import { describe, expect, it } from "vitest";
import { cellToStance, nextCellScore, stanceToCell } from "./stance";

describe("ACH cell scoring", () => {
  it("maps stance to C/I/N/— glyphs", () => {
    expect(stanceToCell("supports")).toBe("C");
    expect(stanceToCell("refutes")).toBe("I");
    expect(stanceToCell("neutral")).toBe("N");
    expect(stanceToCell(null)).toBe("—");
  });

  it("cycles C → I → N → — → C", () => {
    expect(nextCellScore("C")).toBe("I");
    expect(nextCellScore("I")).toBe("N");
    expect(nextCellScore("N")).toBe("—");
    expect(nextCellScore("—")).toBe("C");
  });

  it("maps cells back to API stances", () => {
    expect(cellToStance("C")).toBe("supports");
    expect(cellToStance("I")).toBe("refutes");
    expect(cellToStance("N")).toBe("neutral");
    expect(cellToStance("—")).toBeNull();
  });
});
