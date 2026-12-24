import { describe, expect, it } from "vitest";
import { AchCorroborationStudio, AchMatrixView } from "./AchMatrixView";

describe("AchMatrixView re-export", () => {
  it("aliases the ACH Corroboration Studio to avoid duplicate ACH UI", () => {
    expect(AchMatrixView).toBe(AchCorroborationStudio);
  });
});
