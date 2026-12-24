import { describe, expect, it } from "vitest";
import {
  MAP_HEIGHT,
  MAP_WIDTH,
  greatCircleArcPath,
  haversineKm,
  projectEquirectangular,
  projectedPolylinePath,
  unprojectEquirectangular,
} from "./geoProjection";

describe("projectEquirectangular", () => {
  it("maps corners and origin to expected bounds", () => {
    expect(projectEquirectangular(-180, 90)).toEqual({ x: 0, y: 0 });
    expect(projectEquirectangular(180, -90)).toEqual({ x: MAP_WIDTH, y: MAP_HEIGHT });
    expect(projectEquirectangular(0, 0)).toEqual({ x: MAP_WIDTH / 2, y: MAP_HEIGHT / 2 });
    const roundTrip = unprojectEquirectangular(MAP_WIDTH / 2, MAP_HEIGHT / 2);
    expect(roundTrip.lon).toBeCloseTo(0, 6);
    expect(roundTrip.lat).toBeCloseTo(0, 6);
  });
});

describe("greatCircleArcPath", () => {
  it("produces a continuous path for a short arc", () => {
    const path = greatCircleArcPath(
      { lon: -74.006, lat: 40.7128 },
      { lon: -0.1278, lat: 51.5074 },
    );
    expect(path.startsWith("M")).toBe(true);
    expect(path.includes("L")).toBe(true);
    expect(path.split("M").length - 1).toBe(1);
  });

  it("splits antimeridian-crossing arcs instead of wrapping horizontally", () => {
    const path = greatCircleArcPath({ lon: 170, lat: 0 }, { lon: -170, lat: 0 }, 1000, 500, 24);
    const moves = path.split("M").length - 1;
    expect(moves).toBeGreaterThan(1);
    // A single subpath from near-right edge to near-left edge would contain a huge Δx jump.
    const segments = path.split(/(?=M)/).filter((part) => part.length > 0);
    for (const segment of segments) {
      const xs = [...segment.matchAll(/[ML]([-\d.]+)/g)].map((match) => Number(match[1]));
      for (let index = 1; index < xs.length; index += 1) {
        const prev = xs[index - 1] ?? 0;
        const next = xs[index] ?? 0;
        expect(Math.abs(next - prev)).toBeLessThan(500);
      }
    }
  });
});

describe("projectedPolylinePath", () => {
  it("starts a new subpath when x jumps across half the width", () => {
    const path = projectedPolylinePath(
      [
        { x: 10, y: 100 },
        { x: 20, y: 100 },
        { x: 900, y: 100 },
      ],
      1000,
    );
    expect(path.split("M").length - 1).toBe(2);
  });
});

describe("haversineKm", () => {
  it("matches NYC↔London distance and zero for identical points", () => {
    const distance = haversineKm(
      { lon: -74.006, lat: 40.7128 },
      { lon: -0.1278, lat: 51.5074 },
    );
    expect(Math.abs(distance - 5570)).toBeLessThan(30);
    expect(haversineKm({ lon: 0, lat: 0 }, { lon: 0, lat: 0 })).toBe(0);
  });
});
