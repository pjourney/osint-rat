/** Deterministic pure-TypeScript graph layouts (no random jitter across renders). */

export type LayoutKind = "force" | "radial" | "hierarchy" | "community";

export type LayoutNode = {
  id: string;
  kind: string;
  /** Hop distance from anchor when known (Search Around / radial). */
  hop?: number;
  /** Community cluster id when communities overlay is loaded. */
  communityId?: number | null;
};

export type LayoutEdge = {
  id: string;
  from: string;
  to: string;
};

export type LayoutPoint = {
  x: number;
  y: number;
};

export type LayoutResult = {
  positions: Map<string, LayoutPoint>;
  width: number;
  height: number;
};

export type LayoutOptions = {
  kind: LayoutKind;
  nodes: LayoutNode[];
  edges: LayoutEdge[];
  /** Anchor entity for radial / Search Around layout. */
  anchorId?: string | null;
  /** Preferred canvas size used for centering. */
  width?: number;
  height?: number;
  /** Force-layout iteration count (deterministic). */
  iterations?: number;
};

const DEFAULT_WIDTH = 1200;
const DEFAULT_HEIGHT = 800;
const DEFAULT_FORCE_ITERATIONS = 80;

/** FNV-1a style 32-bit hash → deterministic [0, 1) float. */
export function seededUnit(id: string, salt = 0): number {
  let hash = 2166136261 ^ salt;
  for (let i = 0; i < id.length; i += 1) {
    hash ^= id.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  return ((hash >>> 0) % 1_000_000) / 1_000_000;
}

function seededAngle(id: string, salt: number): number {
  return seededUnit(id, salt) * Math.PI * 2;
}

function emptyResult(width: number, height: number): LayoutResult {
  return { positions: new Map(), width, height };
}

/**
 * Deterministic force-directed layout.
 * Initial positions are seeded from node ids (no Math.random).
 */
export function layoutForce(
  nodes: LayoutNode[],
  edges: LayoutEdge[],
  options: { width?: number; height?: number; iterations?: number } = {},
): LayoutResult {
  const width = options.width ?? DEFAULT_WIDTH;
  const height = options.height ?? DEFAULT_HEIGHT;
  const iterations = options.iterations ?? DEFAULT_FORCE_ITERATIONS;
  if (nodes.length === 0) {
    return emptyResult(width, height);
  }
  const positions = new Map<string, LayoutPoint>();
  const velocities = new Map<string, LayoutPoint>();
  const cx = width / 2;
  const cy = height / 2;
  const radius = Math.min(width, height) * 0.32;
  for (const node of nodes) {
    const angle = seededAngle(node.id, 1);
    const r = radius * (0.35 + seededUnit(node.id, 2) * 0.65);
    positions.set(node.id, {
      x: cx + Math.cos(angle) * r,
      y: cy + Math.sin(angle) * r,
    });
    velocities.set(node.id, { x: 0, y: 0 });
  }
  const ideal = Math.max(40, Math.sqrt((width * height) / Math.max(nodes.length, 1)));
  const repulsion = ideal * ideal;
  const attraction = 0.045;
  const damping = 0.82;
  const ordered = [...nodes].sort((a, b) => a.id.localeCompare(b.id));
  const edgeList = [...edges].sort((a, b) => a.id.localeCompare(b.id));
  for (let iter = 0; iter < iterations; iter += 1) {
    const forces = new Map<string, LayoutPoint>();
    for (const node of ordered) {
      forces.set(node.id, { x: 0, y: 0 });
    }
    for (let i = 0; i < ordered.length; i += 1) {
      const a = ordered[i]!;
      const pa = positions.get(a.id)!;
      for (let j = i + 1; j < ordered.length; j += 1) {
        const b = ordered[j]!;
        const pb = positions.get(b.id)!;
        let dx = pa.x - pb.x;
        let dy = pa.y - pb.y;
        let distSq = dx * dx + dy * dy;
        if (distSq < 0.01) {
          dx = (seededUnit(a.id, 3) - 0.5) * 0.01;
          dy = (seededUnit(b.id, 4) - 0.5) * 0.01;
          distSq = dx * dx + dy * dy;
        }
        const dist = Math.sqrt(distSq);
        const force = repulsion / distSq;
        const fx = (dx / dist) * force;
        const fy = (dy / dist) * force;
        const fa = forces.get(a.id)!;
        const fb = forces.get(b.id)!;
        fa.x += fx;
        fa.y += fy;
        fb.x -= fx;
        fb.y -= fy;
      }
    }
    for (const edge of edgeList) {
      const pa = positions.get(edge.from);
      const pb = positions.get(edge.to);
      if (!pa || !pb) {
        continue;
      }
      const dx = pb.x - pa.x;
      const dy = pb.y - pa.y;
      const dist = Math.sqrt(dx * dx + dy * dy) || 0.01;
      const force = (dist - ideal) * attraction;
      const fx = (dx / dist) * force;
      const fy = (dy / dist) * force;
      const fa = forces.get(edge.from);
      const fb = forces.get(edge.to);
      if (fa) {
        fa.x += fx;
        fa.y += fy;
      }
      if (fb) {
        fb.x -= fx;
        fb.y -= fy;
      }
    }
    for (const node of ordered) {
      const pos = positions.get(node.id)!;
      const vel = velocities.get(node.id)!;
      const force = forces.get(node.id)!;
      force.x += (cx - pos.x) * 0.01;
      force.y += (cy - pos.y) * 0.01;
      vel.x = (vel.x + force.x) * damping;
      vel.y = (vel.y + force.y) * damping;
      pos.x += vel.x;
      pos.y += vel.y;
    }
  }
  return { positions, width, height };
}

/**
 * Concentric rings by hop distance from an anchor node.
 * Missing hops fall back to graph BFS from the anchor (or first node).
 */
export function layoutRadial(
  nodes: LayoutNode[],
  edges: LayoutEdge[],
  options: { anchorId?: string | null; width?: number; height?: number } = {},
): LayoutResult {
  const width = options.width ?? DEFAULT_WIDTH;
  const height = options.height ?? DEFAULT_HEIGHT;
  if (nodes.length === 0) {
    return emptyResult(width, height);
  }
  const ids = new Set(nodes.map((node) => node.id));
  const anchorId =
    (options.anchorId && ids.has(options.anchorId) ? options.anchorId : null) ??
    [...ids].sort()[0]!;
  const hopById = new Map<string, number>();
  for (const node of nodes) {
    if (typeof node.hop === "number") {
      hopById.set(node.id, node.hop);
    }
  }
  if (!hopById.has(anchorId)) {
    hopById.set(anchorId, 0);
  }
  const adjacency = new Map<string, string[]>();
  for (const id of ids) {
    adjacency.set(id, []);
  }
  for (const edge of edges) {
    if (!ids.has(edge.from) || !ids.has(edge.to)) {
      continue;
    }
    adjacency.get(edge.from)!.push(edge.to);
    adjacency.get(edge.to)!.push(edge.from);
  }
  for (const [, neighbors] of adjacency) {
    neighbors.sort((a, b) => a.localeCompare(b));
  }
  const queue = [anchorId];
  const seen = new Set([anchorId]);
  while (queue.length > 0) {
    const current = queue.shift()!;
    const base = hopById.get(current) ?? 0;
    for (const next of adjacency.get(current) ?? []) {
      if (seen.has(next)) {
        continue;
      }
      seen.add(next);
      if (!hopById.has(next)) {
        hopById.set(next, base + 1);
      }
      queue.push(next);
    }
  }
  for (const node of nodes) {
    if (!hopById.has(node.id)) {
      hopById.set(node.id, 99);
    }
  }
  const rings = new Map<number, string[]>();
  for (const node of nodes) {
    const hop = hopById.get(node.id) ?? 99;
    const bucket = rings.get(hop) ?? [];
    bucket.push(node.id);
    rings.set(hop, bucket);
  }
  for (const [, members] of rings) {
    members.sort((a, b) => a.localeCompare(b));
  }
  const positions = new Map<string, LayoutPoint>();
  const cx = width / 2;
  const cy = height / 2;
  const maxHop = Math.max(...rings.keys(), 1);
  const ringGap = Math.min(width, height) / (2 * (maxHop + 1.5));
  for (const [hop, members] of [...rings.entries()].sort((a, b) => a[0] - b[0])) {
    if (hop === 0 && members.includes(anchorId)) {
      positions.set(anchorId, { x: cx, y: cy });
      const others = members.filter((id) => id !== anchorId);
      placeOnRing(others, positions, cx, cy, ringGap * 0.55);
      continue;
    }
    placeOnRing(members, positions, cx, cy, ringGap * Math.max(hop, 1));
  }
  return { positions, width, height };
}

function placeOnRing(
  members: string[],
  positions: Map<string, LayoutPoint>,
  cx: number,
  cy: number,
  radius: number,
): void {
  if (members.length === 0) {
    return;
  }
  const step = (Math.PI * 2) / members.length;
  const start = seededAngle(members[0]!, 7);
  for (let i = 0; i < members.length; i += 1) {
    const angle = start + step * i;
    positions.set(members[i]!, {
      x: cx + Math.cos(angle) * radius,
      y: cy + Math.sin(angle) * radius,
    });
  }
}

/**
 * Community / kind cluster layout: groups arranged in a circle of clusters,
 * members packed inside each cluster with seeded offsets.
 */
export function layoutCommunity(
  nodes: LayoutNode[],
  edges: LayoutEdge[],
  options: { width?: number; height?: number } = {},
): LayoutResult {
  const width = options.width ?? DEFAULT_WIDTH;
  const height = options.height ?? DEFAULT_HEIGHT;
  if (nodes.length === 0) {
    return emptyResult(width, height);
  }
  const groups = new Map<string, LayoutNode[]>();
  for (const node of nodes) {
    const key =
      node.communityId !== undefined && node.communityId !== null
        ? `c:${node.communityId}`
        : `k:${node.kind || "unknown"}`;
    const bucket = groups.get(key) ?? [];
    bucket.push(node);
    groups.set(key, bucket);
  }
  const groupKeys = [...groups.keys()].sort((a, b) => a.localeCompare(b));
  for (const key of groupKeys) {
    groups.get(key)!.sort((a, b) => a.id.localeCompare(b.id));
  }
  const positions = new Map<string, LayoutPoint>();
  const cx = width / 2;
  const cy = height / 2;
  const canvasSpan = Math.min(width, height);
  const clusterRadius = groupKeys.length === 1 ? 0 : canvasSpan * 0.28;
  groupKeys.forEach((key, index) => {
    const members = groups.get(key)!;
    const angle = (Math.PI * 2 * index) / groupKeys.length - Math.PI / 2;
    const clusterX = cx + Math.cos(angle) * clusterRadius;
    const clusterY = cy + Math.sin(angle) * clusterRadius;
    const localRadius = Math.max(
      canvasSpan * (groupKeys.length === 1 ? 0.32 : 0.12),
      Math.sqrt(members.length) * 28,
    );
    members.forEach((node, memberIndex) => {
      if (members.length === 1) {
        positions.set(node.id, { x: clusterX, y: clusterY });
        return;
      }
      const localAngle =
        seededAngle(node.id, 11) + (Math.PI * 2 * memberIndex) / members.length;
      const localR = localRadius * (0.55 + seededUnit(node.id, 12) * 0.45);
      positions.set(node.id, {
        x: clusterX + Math.cos(localAngle) * localR,
        y: clusterY + Math.sin(localAngle) * localR,
      });
    });
  });
  // Light attraction toward connected nodes across clusters for readability.
  const ordered = [...nodes].sort((a, b) => a.id.localeCompare(b.id));
  const attractionPasses = groupKeys.length === 1 ? 4 : 12;
  for (let pass = 0; pass < attractionPasses; pass += 1) {
    for (const edge of edges) {
      const pa = positions.get(edge.from);
      const pb = positions.get(edge.to);
      if (!pa || !pb) {
        continue;
      }
      const dx = pb.x - pa.x;
      const dy = pb.y - pa.y;
      pa.x += dx * 0.01;
      pa.y += dy * 0.01;
      pb.x -= dx * 0.01;
      pb.y -= dy * 0.01;
    }
    for (const node of ordered) {
      const pos = positions.get(node.id)!;
      pos.x += (cx - pos.x) * 0.002;
      pos.y += (cy - pos.y) * 0.002;
    }
  }
  fitPositionsToCanvas(positions, width, height, 56);
  return { positions, width, height };
}

function fitPositionsToCanvas(
  positions: Map<string, LayoutPoint>,
  width: number,
  height: number,
  pad: number,
): void {
  const bounds = layoutBounds(positions);
  if (!bounds) {
    return;
  }
  const spanX = Math.max(bounds.maxX - bounds.minX, 1);
  const spanY = Math.max(bounds.maxY - bounds.minY, 1);
  const scale = Math.min((width - pad * 2) / spanX, (height - pad * 2) / spanY);
  const midX = (bounds.minX + bounds.maxX) / 2;
  const midY = (bounds.minY + bounds.maxY) / 2;
  for (const [id, point] of positions) {
    positions.set(id, {
      x: width / 2 + (point.x - midX) * scale,
      y: height / 2 + (point.y - midY) * scale,
    });
  }
}

/**
 * Layered hierarchy: BFS depth from the anchor (or first sorted id), members
 * sorted by id on each rank. Deterministic — no random jitter.
 */
export function layoutHierarchy(
  nodes: LayoutNode[],
  edges: LayoutEdge[],
  options: { anchorId?: string | null; width?: number; height?: number } = {},
): LayoutResult {
  const width = options.width ?? DEFAULT_WIDTH;
  const height = options.height ?? DEFAULT_HEIGHT;
  if (nodes.length === 0) {
    return emptyResult(width, height);
  }
  const ids = new Set(nodes.map((node) => node.id));
  const anchorId =
    (options.anchorId && ids.has(options.anchorId) ? options.anchorId : null) ??
    [...ids].sort()[0]!;
  const hopById = new Map<string, number>();
  for (const node of nodes) {
    if (typeof node.hop === "number") {
      hopById.set(node.id, node.hop);
    }
  }
  if (!hopById.has(anchorId)) {
    hopById.set(anchorId, 0);
  }
  const adjacency = new Map<string, string[]>();
  for (const id of ids) {
    adjacency.set(id, []);
  }
  for (const edge of edges) {
    if (!ids.has(edge.from) || !ids.has(edge.to)) {
      continue;
    }
    adjacency.get(edge.from)!.push(edge.to);
    adjacency.get(edge.to)!.push(edge.from);
  }
  for (const [, neighbors] of adjacency) {
    neighbors.sort((a, b) => a.localeCompare(b));
  }
  const queue = [anchorId];
  const seen = new Set([anchorId]);
  while (queue.length > 0) {
    const current = queue.shift()!;
    const base = hopById.get(current) ?? 0;
    for (const next of adjacency.get(current) ?? []) {
      if (seen.has(next)) {
        continue;
      }
      seen.add(next);
      if (!hopById.has(next)) {
        hopById.set(next, base + 1);
      }
      queue.push(next);
    }
  }
  for (const node of nodes) {
    if (!hopById.has(node.id)) {
      hopById.set(node.id, 99);
    }
  }
  const ranks = new Map<number, string[]>();
  for (const node of nodes) {
    const hop = hopById.get(node.id) ?? 99;
    const bucket = ranks.get(hop) ?? [];
    bucket.push(node.id);
    ranks.set(hop, bucket);
  }
  for (const [, members] of ranks) {
    members.sort((a, b) => a.localeCompare(b));
  }
  const positions = new Map<string, LayoutPoint>();
  const orderedRanks = [...ranks.entries()].sort((a, b) => a[0] - b[0]);
  const padX = 64;
  const padY = 56;
  const usableW = Math.max(width - padX * 2, 1);
  const usableH = Math.max(height - padY * 2, 1);
  orderedRanks.forEach(([, members], rankIndex) => {
    const y =
      orderedRanks.length === 1
        ? height / 2
        : padY + (usableH * rankIndex) / Math.max(orderedRanks.length - 1, 1);
    members.forEach((id, index) => {
      const x =
        members.length === 1
          ? width / 2
          : padX + (usableW * index) / Math.max(members.length - 1, 1);
      positions.set(id, { x, y });
    });
  });
  return { positions, width, height };
}

/** Dispatch to a named deterministic layout. */
export function computeLayout(options: LayoutOptions): LayoutResult {
  const width = options.width ?? DEFAULT_WIDTH;
  const height = options.height ?? DEFAULT_HEIGHT;
  switch (options.kind) {
    case "radial":
      return layoutRadial(options.nodes, options.edges, {
        anchorId: options.anchorId,
        width,
        height,
      });
    case "hierarchy":
      return layoutHierarchy(options.nodes, options.edges, {
        anchorId: options.anchorId,
        width,
        height,
      });
    case "community":
      return layoutCommunity(options.nodes, options.edges, { width, height });
    case "force":
    default:
      return layoutForce(options.nodes, options.edges, {
        width,
        height,
        iterations: options.iterations,
      });
  }
}

/** Axis-aligned bounds of laid-out positions (or null when empty). */
export function layoutBounds(
  positions: Map<string, LayoutPoint>,
): { minX: number; minY: number; maxX: number; maxY: number } | null {
  if (positions.size === 0) {
    return null;
  }
  let minX = Infinity;
  let minY = Infinity;
  let maxX = -Infinity;
  let maxY = -Infinity;
  for (const point of positions.values()) {
    minX = Math.min(minX, point.x);
    minY = Math.min(minY, point.y);
    maxX = Math.max(maxX, point.x);
    maxY = Math.max(maxY, point.y);
  }
  return { minX, minY, maxX, maxY };
}
