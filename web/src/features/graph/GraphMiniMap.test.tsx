import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { GraphMiniMap } from "./GraphMiniMap";

describe("GraphMiniMap", () => {
  it("keeps the viewport rectangle inside the mini-map bounds", () => {
    const positions = new Map([
      ["a", { x: 40, y: 40 }],
      ["b", { x: 400, y: 280 }],
    ]);
    render(
      <GraphMiniMap
        positions={positions}
        pan={{ x: -800, y: -600 }}
        zoom={0.4}
        width={1200}
        height={800}
        selectedNodeId="a"
        onSelectNode={() => undefined}
      />,
    );
    const viewport = screen.getByTestId("graph-minimap-viewport");
    const x = Number(viewport.getAttribute("x"));
    const y = Number(viewport.getAttribute("y"));
    const width = Number(viewport.getAttribute("width"));
    const height = Number(viewport.getAttribute("height"));
    expect(x).toBeGreaterThanOrEqual(0);
    expect(y).toBeGreaterThanOrEqual(0);
    expect(x + width).toBeLessThanOrEqual(168);
    expect(y + height).toBeLessThanOrEqual(112);
  });
});
