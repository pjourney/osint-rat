/** Deterministic SVG / GraphML presentation export (passive; XSS-safe). */

import { provenanceBadge, triggerBlobDownload } from "../../api/client";
import type { Entity, Marking, ProvenanceBadgeCode, Relationship } from "../../api/types";
import { kindColor } from "./colors";
import { entityMarkingOf, tlpBannerLabel } from "./lensState";

/** SVG namespace URI (named constant; not an egress URL). */
export const SVG_NAMESPACE_URI = "http://www.w3.org/2000/svg";

/** GraphML namespace URI (named constant; not an egress URL). */
export const GRAPHML_NAMESPACE_URI = "http://graphml.graphdrawing.org/xmlns";

export type PresentationNode = {
  id: string;
  label: string;
  kind: string;
  provenance: ProvenanceBadgeCode;
  marking: Marking | string;
  x: number;
  y: number;
};

export type PresentationEdge = {
  id: string;
  fromId: string;
  toId: string;
  kind: string;
};

export type PresentationOptions = {
  includeTlpBanner: boolean;
  includeLegend: boolean;
  includeLensCaption: boolean;
};

export type PresentationInput = {
  caseName: string;
  caseMarking: Marking;
  lensCaption: string;
  nodes: PresentationNode[];
  edges: PresentationEdge[];
  options: PresentationOptions;
  width?: number;
  height?: number;
};

export type PresentationPreview = {
  nodeCount: number;
  edgeCount: number;
  tlpBannerText: string;
  estimatedSvgBytes: number;
};

const THEME = {
  background: "#0b0f14",
  panel: "#121821",
  text: "#e2e8f0",
  muted: "#8b98a8",
  faint: "#5f6b7a",
  edge: "#314053",
  edgeLabel: "#8b98a8",
  border: "#1e2a38",
} as const;

const TLP_BANNER_COLORS: Record<string, { bg: string; fg: string }> = {
  unmarked: { bg: "#334155", fg: "#e2e8f0" },
  "tlp:clear": { bg: "#475569", fg: "#f8fafc" },
  "tlp:green": { bg: "#166534", fg: "#ecfdf5" },
  "tlp:amber": { bg: "#92400e", fg: "#fffbeb" },
  "tlp:amber+strict": { bg: "#78350f", fg: "#fef3c7" },
  "tlp:red": { bg: "#7f1d1d", fg: "#fee2e2" },
};

const DEFAULT_OPTIONS: PresentationOptions = {
  includeTlpBanner: true,
  includeLegend: true,
  includeLensCaption: true,
};

const DECIMAL_PLACES = 2;
const NODE_RADIUS = 14;
const PAD_X = 48;
const PAD_Y = 36;
const HEADER_HEIGHT = 64;
const BANNER_HEIGHT = 22;
const LEGEND_HEIGHT = 56;
const MIN_WIDTH = 720;
const MIN_HEIGHT = 420;

/** Escape text for XML 1.0 element/attribute content; strip illegal controls. */
export function escapeXml(input: string): string {
  let out = "";
  for (const ch of input) {
    const code = ch.codePointAt(0) ?? 0;
    if (
      (code >= 0x00 && code <= 0x08) ||
      code === 0x0b ||
      code === 0x0c ||
      (code >= 0x0e && code <= 0x1f)
    ) {
      continue;
    }
    switch (ch) {
      case "&":
        out += "&amp;";
        break;
      case "<":
        out += "&lt;";
        break;
      case ">":
        out += "&gt;";
        break;
      case '"':
        out += "&quot;";
        break;
      case "'":
        out += "&apos;";
        break;
      default:
        out += ch;
    }
  }
  return out;
}

export function defaultPresentationOptions(): PresentationOptions {
  return { ...DEFAULT_OPTIONS };
}

export function buildPresentationNodes(
  entities: Entity[],
  positions: Map<string, { x: number; y: number }>,
  entityKind: (entity: Entity) => string,
  entityLabel: (entity: Entity) => string,
): PresentationNode[] {
  const nodes: PresentationNode[] = [];
  for (const entity of entities) {
    const point = positions.get(entity.id);
    if (!point) {
      continue;
    }
    nodes.push({
      id: entity.id,
      label: entityLabel(entity),
      kind: entityKind(entity),
      provenance: provenanceBadge(entity.provenance),
      marking: entityMarkingOf(entity),
      x: point.x,
      y: point.y,
    });
  }
  nodes.sort((left, right) => left.id.localeCompare(right.id));
  return nodes;
}

export function buildPresentationEdges(
  relationships: Relationship[],
  visibleNodeIds: Set<string>,
): PresentationEdge[] {
  const edges: PresentationEdge[] = [];
  for (const relationship of relationships) {
    if (
      !visibleNodeIds.has(relationship.from_id) ||
      !visibleNodeIds.has(relationship.to_id)
    ) {
      continue;
    }
    edges.push({
      id: relationship.id,
      fromId: relationship.from_id,
      toId: relationship.to_id,
      kind: relationship.kind,
    });
  }
  edges.sort((left, right) => left.id.localeCompare(right.id));
  return edges;
}

/** Live preview summary for the export popover. */
export function summarizePresentation(input: PresentationInput): PresentationPreview {
  const svg = renderGraphPresentationSvg(input);
  return {
    nodeCount: input.nodes.length,
    edgeCount: input.edges.length,
    tlpBannerText: tlpBannerLabel(input.caseMarking),
    estimatedSvgBytes: utf8ByteLength(svg),
  };
}

/**
 * Pure deterministic SVG presentation renderer.
 * Fixed decimal precision, sorted nodes/edges, strict XML escaping, no external URLs.
 */
export function renderGraphPresentationSvg(input: PresentationInput): string {
  const options = {
    ...DEFAULT_OPTIONS,
    ...input.options,
  };
  const nodes = [...input.nodes].sort((left, right) => left.id.localeCompare(right.id));
  const edges = [...input.edges].sort((left, right) => left.id.localeCompare(right.id));
  const bounds = computeContentBounds(nodes);
  const topBanner = options.includeTlpBanner ? BANNER_HEIGHT : 0;
  const bottomBanner = options.includeTlpBanner ? BANNER_HEIGHT : 0;
  const legend = options.includeLegend ? LEGEND_HEIGHT : 0;
  const contentWidth = Math.max(bounds.width + PAD_X * 2, MIN_WIDTH - PAD_X);
  const contentHeight = Math.max(bounds.height + PAD_Y * 2, 240);
  const width = Math.max(input.width ?? contentWidth + PAD_X, MIN_WIDTH);
  const height = Math.max(
    input.height ?? topBanner + HEADER_HEIGHT + contentHeight + legend + bottomBanner + PAD_Y,
    MIN_HEIGHT,
  );
  const originX = PAD_X - bounds.minX;
  const originY = topBanner + HEADER_HEIGHT + PAD_Y - bounds.minY;
  const banner = TLP_BANNER_COLORS[input.caseMarking] ?? TLP_BANNER_COLORS.unmarked!;
  const bannerText = tlpBannerLabel(input.caseMarking);
  const title = escapeXml(input.caseName || "Investigation");
  const caption = escapeXml(input.lensCaption || "");
  const parts: string[] = [];
  parts.push(`<?xml version="1.0" encoding="UTF-8"?>`);
  parts.push(
    `<svg xmlns="${SVG_NAMESPACE_URI}" width="${fmt(width)}" height="${fmt(height)}" viewBox="0 0 ${fmt(width)} ${fmt(height)}">`,
  );
  parts.push(`<rect fill="${THEME.background}" height="${fmt(height)}" width="${fmt(width)}" x="0" y="0"/>`);
  if (options.includeTlpBanner) {
    parts.push(
      `<rect fill="${banner.bg}" height="${fmt(BANNER_HEIGHT)}" width="${fmt(width)}" x="0" y="0"/>`,
    );
    parts.push(
      `<text fill="${banner.fg}" font-family="ui-monospace, SFMono-Regular, Menlo, monospace" font-size="11" font-weight="700" letter-spacing="0.12em" text-anchor="middle" x="${fmt(width / 2)}" y="${fmt(BANNER_HEIGHT - 7)}">${escapeXml(bannerText)}</text>`,
    );
  }
  parts.push(
    `<rect fill="${THEME.panel}" height="${fmt(HEADER_HEIGHT)}" width="${fmt(width)}" x="0" y="${fmt(topBanner)}"/>`,
  );
  parts.push(
    `<text fill="${THEME.text}" font-family="IBM Plex Sans, Segoe UI, sans-serif" font-size="16" font-weight="600" x="${fmt(PAD_X)}" y="${fmt(topBanner + 26)}">${title}</text>`,
  );
  if (options.includeLensCaption && caption) {
    parts.push(
      `<text fill="${THEME.muted}" font-family="ui-monospace, SFMono-Regular, Menlo, monospace" font-size="11" x="${fmt(PAD_X)}" y="${fmt(topBanner + 48)}">${caption}</text>`,
    );
  } else {
    parts.push(
      `<text fill="${THEME.muted}" font-family="ui-monospace, SFMono-Regular, Menlo, monospace" font-size="11" x="${fmt(PAD_X)}" y="${fmt(topBanner + 48)}">${escapeXml(`${nodes.length} nodes · ${edges.length} edges`)}</text>`,
    );
  }
  parts.push(`<defs>`);
  parts.push(
    `<marker id="pres-arrow" markerHeight="6" markerWidth="6" orient="auto-start-reverse" refX="9" refY="5" viewBox="0 0 10 10"><path d="M 0 0 L 10 5 L 0 10 z" fill="${THEME.edgeLabel}"/></marker>`,
  );
  parts.push(`</defs>`);
  for (const edge of edges) {
    const from = nodes.find((node) => node.id === edge.fromId);
    const to = nodes.find((node) => node.id === edge.toId);
    if (!from || !to) {
      continue;
    }
    const x1 = originX + from.x;
    const y1 = originY + from.y;
    const x2 = originX + to.x;
    const y2 = originY + to.y;
    const trimmed = trimEdgeEndpoints(x1, y1, x2, y2, NODE_RADIUS + 2);
    parts.push(
      `<line marker-end="url(#pres-arrow)" stroke="${THEME.edge}" stroke-width="1.25" x1="${fmt(trimmed.x1)}" x2="${fmt(trimmed.x2)}" y1="${fmt(trimmed.y1)}" y2="${fmt(trimmed.y2)}"/>`,
    );
    const mx = (trimmed.x1 + trimmed.x2) / 2;
    const my = (trimmed.y1 + trimmed.y2) / 2;
    parts.push(
      `<text fill="${THEME.edgeLabel}" font-family="ui-monospace, SFMono-Regular, Menlo, monospace" font-size="9" text-anchor="middle" x="${fmt(mx)}" y="${fmt(my - 4)}">${escapeXml(edge.kind)}</text>`,
    );
  }
  for (const node of nodes) {
    const cx = originX + node.x;
    const cy = originY + node.y;
    const fill = kindColor(node.kind);
    parts.push(
      `<circle cx="${fmt(cx)}" cy="${fmt(cy)}" fill="${fill}" r="${fmt(NODE_RADIUS)}" stroke="#0b0f14" stroke-width="1.5"/>`,
    );
    parts.push(
      `<text fill="${THEME.text}" font-family="IBM Plex Sans, Segoe UI, sans-serif" font-size="10" text-anchor="middle" x="${fmt(cx)}" y="${fmt(cy + NODE_RADIUS + 14)}">${escapeXml(truncateLabel(node.label, 28))}</text>`,
    );
    parts.push(
      `<text fill="${THEME.background}" font-family="ui-monospace, SFMono-Regular, Menlo, monospace" font-size="8" font-weight="700" text-anchor="middle" x="${fmt(cx)}" y="${fmt(cy + 3)}">${escapeXml(node.provenance)}</text>`,
    );
  }
  if (options.includeLegend) {
    const legendY = height - bottomBanner - LEGEND_HEIGHT;
    parts.push(
      `<rect fill="${THEME.panel}" height="${fmt(LEGEND_HEIGHT)}" width="${fmt(width)}" x="0" y="${fmt(legendY)}"/>`,
    );
    parts.push(
      `<text fill="${THEME.muted}" font-family="ui-monospace, SFMono-Regular, Menlo, monospace" font-size="10" x="${fmt(PAD_X)}" y="${fmt(legendY + 20)}">Legend · COL collected · EXT external · ANL analytical · AI agent · node fill = EntityKind</text>`,
    );
    parts.push(
      `<text fill="${THEME.faint}" font-family="ui-monospace, SFMono-Regular, Menlo, monospace" font-size="10" x="${fmt(PAD_X)}" y="${fmt(legendY + 38)}">${escapeXml(`${nodes.length} nodes · ${edges.length} edges · passive presentation export`)}</text>`,
    );
  }
  if (options.includeTlpBanner) {
    const y = height - BANNER_HEIGHT;
    parts.push(
      `<rect fill="${banner.bg}" height="${fmt(BANNER_HEIGHT)}" width="${fmt(width)}" x="0" y="${fmt(y)}"/>`,
    );
    parts.push(
      `<text fill="${banner.fg}" font-family="ui-monospace, SFMono-Regular, Menlo, monospace" font-size="11" font-weight="700" letter-spacing="0.12em" text-anchor="middle" x="${fmt(width / 2)}" y="${fmt(y + BANNER_HEIGHT - 7)}">${escapeXml(bannerText)}</text>`,
    );
  }
  parts.push(`</svg>`);
  return parts.join("\n");
}

/**
 * Pure deterministic GraphML of the visible/filtered subgraph.
 * Preserves entity ids, kinds, labels, provenance, markings, and edge types.
 */
export function renderGraphSubgraphGraphMl(input: {
  nodes: PresentationNode[];
  edges: PresentationEdge[];
}): string {
  const nodes = [...input.nodes].sort((left, right) => left.id.localeCompare(right.id));
  const edges = [...input.edges].sort((left, right) => left.id.localeCompare(right.id));
  const parts: string[] = [];
  parts.push(`<?xml version="1.0" encoding="UTF-8"?>`);
  parts.push(`<graphml xmlns="${GRAPHML_NAMESPACE_URI}">`);
  parts.push(`  <key attr.name="kind" attr.type="string" for="node" id="n_kind"/>`);
  parts.push(`  <key attr.name="label" attr.type="string" for="node" id="n_label"/>`);
  parts.push(`  <key attr.name="provenance" attr.type="string" for="node" id="n_provenance"/>`);
  parts.push(`  <key attr.name="marking" attr.type="string" for="node" id="n_marking"/>`);
  parts.push(`  <key attr.name="kind" attr.type="string" for="edge" id="e_kind"/>`);
  parts.push(`  <graph edgedefault="directed" id="G">`);
  for (const node of nodes) {
    parts.push(`    <node id="${escapeXml(node.id)}">`);
    parts.push(`      <data key="n_kind">${escapeXml(node.kind)}</data>`);
    parts.push(`      <data key="n_label">${escapeXml(node.label)}</data>`);
    parts.push(`      <data key="n_provenance">${escapeXml(node.provenance)}</data>`);
    parts.push(`      <data key="n_marking">${escapeXml(String(node.marking))}</data>`);
    parts.push(`    </node>`);
  }
  for (const edge of edges) {
    parts.push(
      `    <edge id="${escapeXml(edge.id)}" source="${escapeXml(edge.fromId)}" target="${escapeXml(edge.toId)}">`,
    );
    parts.push(`      <data key="e_kind">${escapeXml(edge.kind)}</data>`);
    parts.push(`    </edge>`);
  }
  parts.push(`  </graph>`);
  parts.push(`</graphml>`);
  return parts.join("\n");
}

export function presentationFilename(
  caseName: string,
  extension: "svg" | "png" | "graphml",
): string {
  const base = safeFilenamePart(caseName || "graph");
  return `${base}-presentation.${extension}`;
}

/** Download SVG markup as a file (revokes object URL). */
export function downloadSvgPresentation(svg: string, caseName: string): void {
  const blob = new Blob([svg], { type: "image/svg+xml;charset=utf-8" });
  triggerBlobDownload({
    blob,
    filename: presentationFilename(caseName, "svg"),
    contentType: "image/svg+xml",
  });
}

/** Download GraphML markup as a file. */
export function downloadGraphMlSubgraph(graphml: string, caseName: string): void {
  const blob = new Blob([graphml], { type: "application/graphml+xml;charset=utf-8" });
  triggerBlobDownload({
    blob,
    filename: presentationFilename(caseName, "graphml"),
    contentType: "application/graphml+xml",
  });
}

/**
 * Client-side SVG → canvas → PNG Blob download.
 * Returns an error message when canvas/Image is unavailable (headless fallback).
 */
export async function downloadPngFromSvg(
  svg: string,
  caseName: string,
  width: number,
  height: number,
): Promise<string | null> {
  if (typeof document === "undefined" || typeof Image === "undefined") {
    return "PNG export requires a browser canvas environment.";
  }
  let canvas: HTMLCanvasElement;
  try {
    canvas = document.createElement("canvas");
  } catch {
    return "PNG export unavailable: canvas could not be created.";
  }
  canvas.width = Math.max(1, Math.round(width));
  canvas.height = Math.max(1, Math.round(height));
  const context = canvas.getContext("2d");
  if (!context) {
    return "PNG export unavailable: 2D canvas context missing.";
  }
  const blob = new Blob([svg], { type: "image/svg+xml;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  try {
    const image = await loadImage(url);
    context.fillStyle = THEME.background;
    context.fillRect(0, 0, canvas.width, canvas.height);
    context.drawImage(image, 0, 0, canvas.width, canvas.height);
    const pngBlob = await canvasToPngBlob(canvas);
    if (!pngBlob) {
      return "PNG export unavailable: canvas export failed in this environment.";
    }
    triggerBlobDownload({
      blob: pngBlob,
      filename: presentationFilename(caseName, "png"),
      contentType: "image/png",
    });
    return null;
  } catch (error) {
    const message = error instanceof Error ? error.message : "PNG export failed.";
    return message;
  } finally {
    URL.revokeObjectURL(url);
  }
}

/** Copy SVG markup to the clipboard; returns error message on failure. */
export async function copySvgMarkup(svg: string): Promise<string | null> {
  if (typeof navigator === "undefined" || !navigator.clipboard?.writeText) {
    return "Clipboard API unavailable in this environment.";
  }
  try {
    await navigator.clipboard.writeText(svg);
    return null;
  } catch (error) {
    return error instanceof Error ? error.message : "Failed to copy SVG markup.";
  }
}

function computeContentBounds(nodes: PresentationNode[]): {
  minX: number;
  minY: number;
  width: number;
  height: number;
} {
  if (nodes.length === 0) {
    return { minX: 0, minY: 0, width: 400, height: 240 };
  }
  let minX = nodes[0]!.x;
  let maxX = nodes[0]!.x;
  let minY = nodes[0]!.y;
  let maxY = nodes[0]!.y;
  for (const node of nodes) {
    minX = Math.min(minX, node.x);
    maxX = Math.max(maxX, node.x);
    minY = Math.min(minY, node.y);
    maxY = Math.max(maxY, node.y);
  }
  return {
    minX,
    minY,
    width: Math.max(maxX - minX, 1),
    height: Math.max(maxY - minY, 1),
  };
}

function trimEdgeEndpoints(
  x1: number,
  y1: number,
  x2: number,
  y2: number,
  inset: number,
): { x1: number; y1: number; x2: number; y2: number } {
  const dx = x2 - x1;
  const dy = y2 - y1;
  const length = Math.hypot(dx, dy);
  if (length <= inset * 2 || length === 0) {
    return { x1, y1, x2, y2 };
  }
  const ux = dx / length;
  const uy = dy / length;
  return {
    x1: x1 + ux * inset,
    y1: y1 + uy * inset,
    x2: x2 - ux * inset,
    y2: y2 - uy * inset,
  };
}

function fmt(value: number): string {
  return value.toFixed(DECIMAL_PLACES);
}

function truncateLabel(label: string, max: number): string {
  const trimmed = label.trim();
  if (trimmed.length <= max) {
    return trimmed;
  }
  return `${trimmed.slice(0, Math.max(0, max - 1))}…`;
}

function safeFilenamePart(value: string): string {
  const trimmed = value.trim().replace(/[^a-zA-Z0-9._-]+/g, "-");
  return trimmed.slice(0, 64) || "graph";
}

function utf8ByteLength(text: string): number {
  if (typeof TextEncoder !== "undefined") {
    return new TextEncoder().encode(text).length;
  }
  return unescape(encodeURIComponent(text)).length;
}

function loadImage(url: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const image = new Image();
    image.onload = () => resolve(image);
    image.onerror = () => reject(new Error("PNG export unavailable: SVG image failed to load."));
    image.src = url;
  });
}

function canvasToPngBlob(canvas: HTMLCanvasElement): Promise<Blob | null> {
  return new Promise((resolve) => {
    try {
      canvas.toBlob((blob) => resolve(blob), "image/png");
    } catch {
      resolve(null);
    }
  });
}
