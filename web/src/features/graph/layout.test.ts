import { describe, expect, it } from "vitest";
import {
  computeLayout,
  layoutCommunity,
  layoutForce,
  layoutHierarchy,
  layoutRadial,
  seededUnit,
  type LayoutEdge,
  type LayoutNode,
} from "./layout";

const nodes: LayoutNode[] = [
  { id: "a", kind: "domain", hop: 0 },
  { id: "b", kind: "ip", hop: 1 },
  { id: "c", kind: "email", hop: 1 },
  { id: "d", kind: "ip", hop: 2, communityId: 1 },
];

const edges: LayoutEdge[] = [
  { id: "e1", from: "a", to: "b" },
  { id: "e2", from: "a", to: "c" },
  { id: "e3", from: "b", to: "d" },
];

describe("seededUnit", () => {
  it("is deterministic for the same id", () => {
    expect(seededUnit("entity-1")).toBe(seededUnit("entity-1"));
    expect(seededUnit("entity-1")).not.toBe(seededUnit("entity-2"));
  });
});

describe("layoutForce", () => {
  it("returns stable positions across identical runs", () => {
    const first = layoutForce(nodes, edges, { width: 800, height: 600, iterations: 40 });
    const second = layoutForce(nodes, edges, { width: 800, height: 600, iterations: 40 });
    expect([...first.positions.entries()]).toEqual([...second.positions.entries()]);
    expect(first.positions.size).toBe(4);
  });
});

describe("layoutRadial", () => {
  it("places the anchor at the center and keeps hop rings deterministic", () => {
    const first = layoutRadial(nodes, edges, { anchorId: "a", width: 800, height: 600 });
    const second = layoutRadial(nodes, edges, { anchorId: "a", width: 800, height: 600 });
    expect(first.positions.get("a")).toEqual({ x: 400, y: 300 });
    expect([...first.positions.entries()]).toEqual([...second.positions.entries()]);
  });
});

describe("layoutCommunity", () => {
  it("groups by community id when present and stays deterministic", () => {
    const clustered: LayoutNode[] = [
      { id: "a", kind: "domain", communityId: 0 },
      { id: "b", kind: "ip", communityId: 0 },
      { id: "c", kind: "email", communityId: 1 },
      { id: "d", kind: "person", communityId: 1 },
    ];
    const first = layoutCommunity(clustered, edges, { width: 900, height: 700 });
    const second = layoutCommunity(clustered, edges, { width: 900, height: 700 });
    expect([...first.positions.entries()]).toEqual([...second.positions.entries()]);
  });

  it("spreads a single community across the canvas instead of collapsing to a blob", () => {
    const clustered: LayoutNode[] = [
      { id: "a", kind: "domain", communityId: 0 },
      { id: "b", kind: "ip", communityId: 0 },
      { id: "c", kind: "email", communityId: 0 },
      { id: "d", kind: "person", communityId: 0 },
    ];
    const result = layoutCommunity(clustered, edges, { width: 900, height: 700 });
    const xs = [...result.positions.values()].map((point) => point.x);
    const ys = [...result.positions.values()].map((point) => point.y);
    expect(Math.max(...xs) - Math.min(...xs)).toBeGreaterThan(160);
    expect(Math.max(...ys) - Math.min(...ys)).toBeGreaterThan(160);
  });

  it("falls back to entity kind when community ids are absent", () => {
    const result = layoutCommunity(
      [
        { id: "a", kind: "domain" },
        { id: "b", kind: "domain" },
        { id: "c", kind: "ip" },
      ],
      [],
      { width: 800, height: 600 },
    );
    expect(result.positions.size).toBe(3);
  });
});

describe("layoutHierarchy", () => {
  it("places the anchor on the first rank and stays deterministic", () => {
    const first = layoutHierarchy(nodes, edges, { anchorId: "a", width: 800, height: 600 });
    const second = layoutHierarchy(nodes, edges, { anchorId: "a", width: 800, height: 600 });
    expect(first.positions.get("a")?.y).toBe(56);
    expect([...first.positions.entries()]).toEqual([...second.positions.entries()]);
  });
});

describe("computeLayout", () => {
  it("dispatches to named layouts", () => {
    const force = computeLayout({ kind: "force", nodes, edges, width: 400, height: 400 });
    const radial = computeLayout({
      kind: "radial",
      nodes,
      edges,
      anchorId: "a",
      width: 400,
      height: 400,
    });
    const hierarchy = computeLayout({
      kind: "hierarchy",
      nodes,
      edges,
      anchorId: "a",
      width: 400,
      height: 400,
    });
    expect(force.positions.size).toBe(4);
    expect(radial.positions.get("a")).toEqual({ x: 200, y: 200 });
    expect(hierarchy.positions.size).toBe(4);
  });
});
