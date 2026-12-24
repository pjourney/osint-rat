/** Pure equirectangular projection and antimeridian-safe great-circle arcs. */

export type LonLat = {
  lon: number;
  lat: number;
};

export type ProjectedPoint = {
  x: number;
  y: number;
};

export const MAP_WIDTH = 1000;
export const MAP_HEIGHT = 500;

const DEG_TO_RAD = Math.PI / 180;
const RAD_TO_DEG = 180 / Math.PI;
const EARTH_RADIUS_KM = 6371;

export function projectEquirectangular(
  lon: number,
  lat: number,
  width: number = MAP_WIDTH,
  height: number = MAP_HEIGHT,
): ProjectedPoint {
  const clampedLat = Math.max(-90, Math.min(90, lat));
  const clampedLon = Math.max(-180, Math.min(180, lon));
  return {
    x: ((clampedLon + 180) / 360) * width,
    y: ((90 - clampedLat) / 180) * height,
  };
}

export function unprojectEquirectangular(
  x: number,
  y: number,
  width: number = MAP_WIDTH,
  height: number = MAP_HEIGHT,
): LonLat {
  return {
    lon: (x / width) * 360 - 180,
    lat: 90 - (y / height) * 180,
  };
}

/** Spherical interpolation along the great-circle from `from` to `to` at fraction `t` ∈ [0,1]. */
export function interpolateGreatCircle(from: LonLat, to: LonLat, t: number): LonLat {
  const lat1 = from.lat * DEG_TO_RAD;
  const lon1 = from.lon * DEG_TO_RAD;
  const lat2 = to.lat * DEG_TO_RAD;
  const lon2 = to.lon * DEG_TO_RAD;
  const d =
    2 *
    Math.asin(
      Math.sqrt(
        Math.sin((lat2 - lat1) / 2) ** 2 +
          Math.cos(lat1) * Math.cos(lat2) * Math.sin((lon2 - lon1) / 2) ** 2,
      ),
    );
  if (d < 1e-12) {
    return { lon: from.lon, lat: from.lat };
  }
  const a = Math.sin((1 - t) * d) / Math.sin(d);
  const b = Math.sin(t * d) / Math.sin(d);
  const x = a * Math.cos(lat1) * Math.cos(lon1) + b * Math.cos(lat2) * Math.cos(lon2);
  const y = a * Math.cos(lat1) * Math.sin(lon1) + b * Math.cos(lat2) * Math.sin(lon2);
  const z = a * Math.sin(lat1) + b * Math.sin(lat2);
  return {
    lat: Math.atan2(z, Math.sqrt(x * x + y * y)) * RAD_TO_DEG,
    lon: Math.atan2(y, x) * RAD_TO_DEG,
  };
}

export function haversineKm(from: LonLat, to: LonLat): number {
  const lat1 = from.lat * DEG_TO_RAD;
  const lat2 = to.lat * DEG_TO_RAD;
  const dLat = (to.lat - from.lat) * DEG_TO_RAD;
  const dLon = (to.lon - from.lon) * DEG_TO_RAD;
  const chord =
    Math.sin(dLat / 2) ** 2 + Math.cos(lat1) * Math.cos(lat2) * Math.sin(dLon / 2) ** 2;
  const distance = 2 * EARTH_RADIUS_KM * Math.asin(Math.sqrt(chord));
  return Math.round(distance * 1000) / 1000;
}

/**
 * Builds an SVG path for a great-circle arc. Splits at the antimeridian so the
 * stroke never wraps as a horizontal streak across the map.
 */
export function greatCircleArcPath(
  from: LonLat,
  to: LonLat,
  width: number = MAP_WIDTH,
  height: number = MAP_HEIGHT,
  samples: number = 48,
): string {
  const points: ProjectedPoint[] = [];
  for (let index = 0; index <= samples; index += 1) {
    const sample = interpolateGreatCircle(from, to, index / samples);
    points.push(projectEquirectangular(sample.lon, sample.lat, width, height));
  }
  return projectedPolylinePath(points, width);
}

/** Join projected points into one or more SVG path commands, splitting on wrap jumps. */
export function projectedPolylinePath(points: ProjectedPoint[], width: number = MAP_WIDTH): string {
  if (points.length === 0) {
    return "";
  }
  const half = width / 2;
  const parts: string[] = [];
  let started = false;
  let previous: ProjectedPoint | null = null;
  for (const point of points) {
    if (!previous || Math.abs(point.x - previous.x) > half) {
      parts.push(`M${formatCoord(point.x)} ${formatCoord(point.y)}`);
      started = true;
    } else if (started) {
      parts.push(`L${formatCoord(point.x)} ${formatCoord(point.y)}`);
    }
    previous = point;
  }
  return parts.join(" ");
}

export function polygonToSvgPath(
  ring: Array<[number, number]>,
  width: number = MAP_WIDTH,
  height: number = MAP_HEIGHT,
): string {
  if (ring.length === 0) {
    return "";
  }
  const projected = ring.map(([lon, lat]) => projectEquirectangular(lon, lat, width, height));
  const head = projected[0];
  if (!head) {
    return "";
  }
  const commands = [`M${formatCoord(head.x)} ${formatCoord(head.y)}`];
  for (let index = 1; index < projected.length; index += 1) {
    const point = projected[index];
    if (!point) {
      continue;
    }
    commands.push(`L${formatCoord(point.x)} ${formatCoord(point.y)}`);
  }
  commands.push("Z");
  return commands.join(" ");
}

function formatCoord(value: number): string {
  return value.toFixed(2);
}
