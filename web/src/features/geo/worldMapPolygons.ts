/**
 * Simplified Natural-Earth-style continent / major landmass rings.
 * Each ring is closed `[lon, lat]` pairs in degrees. Pure data — zero CDN.
 */

export type LonLatRing = Array<[number, number]>;

/** Dark Gotham landmass fill polygons (equirectangular-ready). */
export const WORLD_LAND_POLYGONS: LonLatRing[] = [
  // North America
  [
    [-168, 65],
    [-140, 70],
    [-120, 72],
    [-90, 72],
    [-70, 68],
    [-55, 55],
    [-65, 45],
    [-75, 35],
    [-80, 25],
    [-97, 18],
    [-110, 22],
    [-125, 32],
    [-130, 50],
    [-150, 60],
    [-168, 65],
  ],
  // Greenland
  [
    [-55, 83],
    [-20, 80],
    [-22, 70],
    [-40, 60],
    [-55, 65],
    [-70, 75],
    [-55, 83],
  ],
  // South America
  [
    [-80, 12],
    [-60, 10],
    [-35, -5],
    [-35, -25],
    [-55, -50],
    [-70, -55],
    [-75, -40],
    [-80, -10],
    [-80, 12],
  ],
  // Europe
  [
    [-10, 36],
    [-9, 44],
    [-5, 52],
    [5, 58],
    [15, 70],
    [30, 70],
    [40, 65],
    [40, 45],
    [30, 36],
    [20, 35],
    [10, 38],
    [0, 36],
    [-10, 36],
  ],
  // Africa
  [
    [-17, 35],
    [10, 37],
    [32, 32],
    [43, 12],
    [51, 12],
    [40, -5],
    [35, -25],
    [20, -35],
    [15, -30],
    [12, 5],
    [-5, 5],
    [-15, 15],
    [-17, 35],
  ],
  // Asia (mainland)
  [
    [40, 45],
    [50, 55],
    [70, 70],
    [100, 75],
    [140, 70],
    [160, 60],
    [145, 45],
    [140, 35],
    [120, 20],
    [100, 5],
    [95, 15],
    [80, 10],
    [70, 25],
    [60, 25],
    [50, 30],
    [40, 35],
    [40, 45],
  ],
  // India / South Asia wedge
  [
    [68, 24],
    [78, 32],
    [88, 26],
    [92, 22],
    [85, 10],
    [78, 8],
    [72, 18],
    [68, 24],
  ],
  // Southeast Asia / Indochina
  [
    [95, 20],
    [110, 22],
    [120, 15],
    [110, 5],
    [100, 5],
    [95, 10],
    [95, 20],
  ],
  // Japan (simplified)
  [
    [130, 45],
    [145, 44],
    [142, 35],
    [132, 33],
    [130, 40],
    [130, 45],
  ],
  // Australia
  [
    [113, -22],
    [130, -12],
    [145, -15],
    [153, -28],
    [150, -38],
    [135, -35],
    [115, -35],
    [113, -22],
  ],
  // New Zealand (north + south as one blob)
  [
    [166, -34],
    [178, -37],
    [176, -47],
    [167, -46],
    [166, -34],
  ],
  // Madagascar
  [
    [43, -12],
    [50, -15],
    [47, -25],
    [43, -25],
    [43, -12],
  ],
  // British Isles
  [
    [-8, 50],
    [-2, 51],
    [2, 53],
    [-2, 59],
    [-6, 58],
    [-8, 54],
    [-8, 50],
  ],
  // Antarctica (southern strip)
  [
    [-180, -65],
    [-90, -70],
    [0, -68],
    [90, -70],
    [180, -65],
    [180, -90],
    [-180, -90],
    [-180, -65],
  ],
];

/** Build a 30° lat/lon graticule as line segments (each segment is two LonLat ends). */
export function buildGraticuleLines(
  stepDegrees: number = 30,
): Array<{ from: [number, number]; to: [number, number]; kind: "meridian" | "parallel" }> {
  const lines: Array<{
    from: [number, number];
    to: [number, number];
    kind: "meridian" | "parallel";
  }> = [];
  for (let lon = -180; lon <= 180; lon += stepDegrees) {
    lines.push({
      from: [lon, -90],
      to: [lon, 90],
      kind: "meridian",
    });
  }
  for (let lat = -90; lat <= 90; lat += stepDegrees) {
    lines.push({
      from: [-180, lat],
      to: [180, lat],
      kind: "parallel",
    });
  }
  return lines;
}
