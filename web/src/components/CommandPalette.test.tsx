import { describe, expect, it } from "vitest";
import { filterPaletteItems } from "./CommandPalette";

describe("filterPaletteItems", () => {
  const items = [
    { label: "Open Workspace Overview", hint: "case KPIs", group: "Views" },
    { label: "Example Corp", hint: "01234567", group: "Cases" },
    { label: "example.com", hint: "E-1 · entity", group: "Search" },
  ];

  it("returns all items for empty query", () => {
    expect(filterPaletteItems(items, "")).toHaveLength(3);
  });

  it("filters by label and hint", () => {
    expect(filterPaletteItems(items, "example")).toEqual([
      items[1],
      items[2],
    ]);
    expect(filterPaletteItems(items, "workspace")).toEqual([items[0]]);
  });
});
