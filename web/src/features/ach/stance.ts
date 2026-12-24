import type { EvidenceStance } from "../../api/types";

export type CellScore = "C" | "I" | "N" | "—";

export function stanceToCell(stance: EvidenceStance | null | undefined): CellScore {
  switch (stance) {
    case "supports":
      return "C";
    case "refutes":
      return "I";
    case "neutral":
      return "N";
    default:
      return "—";
  }
}

export function cellToStance(cell: CellScore): EvidenceStance | null {
  switch (cell) {
    case "C":
      return "supports";
    case "I":
      return "refutes";
    case "N":
      return "neutral";
    default:
      return null;
  }
}

/** Cycle C → I → N → — → C for keyboard-friendly scoring. */
export function nextCellScore(current: CellScore): CellScore {
  switch (current) {
    case "C":
      return "I";
    case "I":
      return "N";
    case "N":
      return "—";
    default:
      return "C";
  }
}

export function cellLabel(cell: CellScore): string {
  switch (cell) {
    case "C":
      return "Consistent / supports";
    case "I":
      return "Inconsistent / refutes";
    case "N":
      return "Neutral";
    default:
      return "Unscored";
  }
}
