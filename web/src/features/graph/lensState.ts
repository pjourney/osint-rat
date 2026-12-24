/** Deterministic analytical lens snapshots pinned via SavedView envelopes. */

import { provenanceBadge } from "../../api/client";
import type { Entity, Marking, ProvenanceBadgeCode, SavedView } from "../../api/types";
import type { LayoutKind } from "./layout";

/** Envelope marker stored in SavedView.description (backward-compatible). */
export const GRAPH_LENS_ENVELOPE_PREFIX = "os-int:graph-lens-v1:";

/** Valid OQL tautology so save_view accepts the row without a schema bump. */
export const GRAPH_LENS_OQL_PLACEHOLDER = "degree >= 0";

export const GRAPH_LENS_VERSION = 1 as const;

export type GraphLayoutMode =
  | LayoutKind
  | "triad"
  | "graph-map"
  | "graph-timeline"
  | "map-timeline";

export type GraphLensSnapshot = {
  version: typeof GRAPH_LENS_VERSION;
  layoutMode: GraphLayoutMode;
  searchQuery: string;
  kindFilters: string[];
  provenanceFilters: ProvenanceBadgeCode[];
  tlpCeiling: Marking | null;
  asOf: string | null;
  diffFrom: string | null;
  diffTo: string | null;
  selectedEntityIds: string[];
  focusedEntityId: string | null;
  showLegend: boolean;
  showBanner: boolean;
};

export type GraphLensCaptureInput = {
  layoutMode: GraphLayoutMode;
  searchQuery?: string;
  kindFilters?: Iterable<string>;
  provenanceFilters?: Iterable<ProvenanceBadgeCode>;
  tlpCeiling?: Marking | null;
  asOf?: string | null;
  diffFrom?: string | null;
  diffTo?: string | null;
  selectedEntityIds?: Iterable<string>;
  focusedEntityId?: string | null;
  showLegend?: boolean;
  showBanner?: boolean;
};

export type PinnedLensRecord = {
  name: string;
  view: SavedView;
  snapshot: GraphLensSnapshot;
};

const LAYOUT_MODES: ReadonlySet<string> = new Set([
  "force",
  "radial",
  "hierarchy",
  "community",
  "triad",
  "graph-map",
  "graph-timeline",
  "map-timeline",
]);

const PROVENANCE_CODES: ReadonlySet<string> = new Set(["COL", "EXT", "ANL", "AI"]);

const MARKINGS: ReadonlySet<string> = new Set([
  "unmarked",
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
]);

const MARKING_RANK: Record<Marking, number> = {
  unmarked: 0,
  "tlp:clear": 1,
  "tlp:green": 2,
  "tlp:amber": 3,
  "tlp:amber+strict": 4,
  "tlp:red": 5,
};

/** Empty deterministic lens (legend + banner on). */
export function createEmptyGraphLensSnapshot(): GraphLensSnapshot {
  return {
    version: GRAPH_LENS_VERSION,
    layoutMode: "force",
    searchQuery: "",
    kindFilters: [],
    provenanceFilters: [],
    tlpCeiling: null,
    asOf: null,
    diffFrom: null,
    diffTo: null,
    selectedEntityIds: [],
    focusedEntityId: null,
    showLegend: true,
    showBanner: true,
  };
}

/** Capture + normalize a lens snapshot (sorted arrays, trimmed strings). */
export function captureGraphLens(input: GraphLensCaptureInput): GraphLensSnapshot {
  const layoutMode = LAYOUT_MODES.has(input.layoutMode)
    ? input.layoutMode
    : ("force" as GraphLayoutMode);
  const kindFilters = uniqueSorted(
    [...(input.kindFilters ?? [])]
      .map((kind) => kind.trim().toLowerCase())
      .filter(Boolean),
  );
  const provenanceFilters = uniqueSorted(
    [...(input.provenanceFilters ?? [])].filter((code): code is ProvenanceBadgeCode =>
      PROVENANCE_CODES.has(code),
    ),
  ) as ProvenanceBadgeCode[];
  const selectedEntityIds = uniqueSorted(
    [...(input.selectedEntityIds ?? [])].map((id) => id.trim()).filter(Boolean),
  );
  const focusedRaw = input.focusedEntityId?.trim() || null;
  const focusedEntityId =
    focusedRaw && selectedEntityIds.includes(focusedRaw)
      ? focusedRaw
      : focusedRaw;
  return {
    version: GRAPH_LENS_VERSION,
    layoutMode,
    searchQuery: (input.searchQuery ?? "").trim(),
    kindFilters,
    provenanceFilters,
    tlpCeiling: parseMarking(input.tlpCeiling ?? null),
    asOf: emptyToNull(input.asOf),
    diffFrom: emptyToNull(input.diffFrom),
    diffTo: emptyToNull(input.diffTo),
    selectedEntityIds,
    focusedEntityId,
    showLegend: input.showLegend !== false,
    showBanner: input.showBanner !== false,
  };
}

/** Encode snapshot into a SavedView description envelope. */
export function encodeLensDescription(snapshot: GraphLensSnapshot): string {
  const normalized = captureGraphLens(snapshot);
  return `${GRAPH_LENS_ENVELOPE_PREFIX}${stableStringify(normalized)}`;
}

/** Decode a SavedView description; returns null when not a lens envelope. */
export function decodeLensDescription(description: string | undefined | null): GraphLensSnapshot | null {
  if (!description || !description.startsWith(GRAPH_LENS_ENVELOPE_PREFIX)) {
    return null;
  }
  const raw = description.slice(GRAPH_LENS_ENVELOPE_PREFIX.length);
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw) as unknown;
  } catch {
    return null;
  }
  return parseLensSnapshot(parsed);
}

export function isPinnedLensView(view: SavedView): boolean {
  return decodeLensDescription(view.description) !== null;
}

/** Filter SavedViews that carry a valid graph-lens envelope. */
export function listPinnedLenses(views: SavedView[]): PinnedLensRecord[] {
  const out: PinnedLensRecord[] = [];
  for (const view of views) {
    const snapshot = decodeLensDescription(view.description);
    if (!snapshot) {
      continue;
    }
    out.push({ name: view.name, view, snapshot });
  }
  out.sort((left, right) => left.name.localeCompare(right.name));
  return out;
}

/** Body for ApiClient.saveView when pinning a lens. */
export function savedViewBodyFromLens(
  name: string,
  snapshot: GraphLensSnapshot,
  defaultMaxMarking?: Marking | null,
): {
  name: string;
  query: string;
  description: string;
  default_max_marking?: Marking;
} {
  const trimmed = name.trim();
  const body: {
    name: string;
    query: string;
    description: string;
    default_max_marking?: Marking;
  } = {
    name: trimmed,
    query: GRAPH_LENS_OQL_PLACEHOLDER,
    description: encodeLensDescription(snapshot),
  };
  const ceiling = snapshot.tlpCeiling ?? defaultMaxMarking ?? null;
  if (ceiling) {
    body.default_max_marking = ceiling;
  }
  return body;
}

/** Human caption for presentation exports (deterministic). */
export function formatLensCaption(snapshot: GraphLensSnapshot): string {
  const parts: string[] = [];
  if (snapshot.asOf) {
    parts.push(`As-Of: ${snapshot.asOf}`);
  }
  if (snapshot.diffFrom || snapshot.diffTo) {
    parts.push(`Diff: ${snapshot.diffFrom ?? "—"} → ${snapshot.diffTo ?? "—"}`);
  }
  if (snapshot.searchQuery) {
    parts.push(`Search: ${snapshot.searchQuery}`);
  }
  if (snapshot.kindFilters.length > 0) {
    parts.push(`Kinds: ${snapshot.kindFilters.join(",")}`);
  }
  if (snapshot.provenanceFilters.length > 0) {
    parts.push(`Prov: ${snapshot.provenanceFilters.join(",")}`);
  }
  if (snapshot.tlpCeiling) {
    parts.push(`Ceiling: ${tlpBannerLabel(snapshot.tlpCeiling)}`);
  }
  if (snapshot.focusedEntityId) {
    parts.push(`Focus: ${snapshot.focusedEntityId}`);
  }
  if (parts.length === 0) {
    return `Layout: ${snapshot.layoutMode}`;
  }
  return parts.join(" · ");
}

/** Apply search / kind / provenance / TLP filters to entities. */
export function filterEntitiesByLens(
  entities: Entity[],
  snapshot: GraphLensSnapshot,
  entityKind: (entity: Entity) => string,
): Entity[] {
  const search = snapshot.searchQuery.toLowerCase();
  const kinds = new Set(snapshot.kindFilters);
  const provenances = new Set(snapshot.provenanceFilters);
  return entities.filter((entity) => {
    if (kinds.size > 0 && !kinds.has(entityKind(entity).toLowerCase())) {
      return false;
    }
    if (provenances.size > 0 && !provenances.has(provenanceBadge(entity.provenance))) {
      return false;
    }
    if (snapshot.tlpCeiling) {
      const entityMarking = entityMarkingOf(entity);
      if (markingRank(entityMarking) > markingRank(snapshot.tlpCeiling)) {
        return false;
      }
    }
    if (search) {
      const haystack = `${entity.label} ${entity.value} ${entity.notes}`.toLowerCase();
      if (!haystack.includes(search)) {
        return false;
      }
    }
    return true;
  });
}

export function tlpBannerLabel(marking: Marking | string): string {
  switch (marking) {
    case "tlp:clear":
      return "TLP:CLEAR";
    case "tlp:green":
      return "TLP:GREEN";
    case "tlp:amber":
      return "TLP:AMBER";
    case "tlp:amber+strict":
      return "TLP:AMBER+STRICT";
    case "tlp:red":
      return "TLP:RED";
    case "unmarked":
      return "UNMARKED";
    default:
      return String(marking).toUpperCase();
  }
}

export function entityMarkingOf(entity: Entity): Marking {
  const fields = entity.fields;
  let raw: string | undefined;
  if (Array.isArray(fields)) {
    for (const entry of fields) {
      if (Array.isArray(entry) && entry[0] === "marking") {
        raw = String(entry[1]);
        break;
      }
    }
  } else if (fields && typeof fields === "object") {
    raw = (fields as Record<string, string>).marking;
  }
  return parseMarking(raw ?? null) ?? "unmarked";
}

function parseLensSnapshot(value: unknown): GraphLensSnapshot | null {
  if (!value || typeof value !== "object") {
    return null;
  }
  const record = value as Record<string, unknown>;
  if (record.version !== GRAPH_LENS_VERSION) {
    return null;
  }
  if (typeof record.layoutMode !== "string" || !LAYOUT_MODES.has(record.layoutMode)) {
    return null;
  }
  return captureGraphLens({
    layoutMode: record.layoutMode as GraphLayoutMode,
    searchQuery: typeof record.searchQuery === "string" ? record.searchQuery : "",
    kindFilters: asStringArray(record.kindFilters),
    provenanceFilters: asStringArray(record.provenanceFilters).filter(
      (code): code is ProvenanceBadgeCode => PROVENANCE_CODES.has(code),
    ),
    tlpCeiling: parseMarking(
      typeof record.tlpCeiling === "string" || record.tlpCeiling === null
        ? (record.tlpCeiling as string | null)
        : null,
    ),
    asOf: typeof record.asOf === "string" ? record.asOf : null,
    diffFrom: typeof record.diffFrom === "string" ? record.diffFrom : null,
    diffTo: typeof record.diffTo === "string" ? record.diffTo : null,
    selectedEntityIds: asStringArray(record.selectedEntityIds),
    focusedEntityId:
      typeof record.focusedEntityId === "string" ? record.focusedEntityId : null,
    showLegend: record.showLegend !== false,
    showBanner: record.showBanner !== false,
  });
}

function parseMarking(value: Marking | string | null | undefined): Marking | null {
  if (value === null || value === undefined || value === "") {
    return null;
  }
  return MARKINGS.has(value) ? (value as Marking) : null;
}

function markingRank(marking: Marking): number {
  return MARKING_RANK[marking] ?? 0;
}

function asStringArray(value: unknown): string[] {
  if (!Array.isArray(value)) {
    return [];
  }
  return value.filter((item): item is string => typeof item === "string");
}

function uniqueSorted(values: string[]): string[] {
  return [...new Set(values)].sort((left, right) => left.localeCompare(right));
}

function emptyToNull(value: string | null | undefined): string | null {
  if (value === null || value === undefined) {
    return null;
  }
  const trimmed = value.trim();
  return trimmed.length === 0 ? null : trimmed;
}

/** Deterministic JSON with sorted object keys (snapshot reproducibility). */
function stableStringify(value: unknown): string {
  return JSON.stringify(sortKeys(value));
}

function sortKeys(value: unknown): unknown {
  if (Array.isArray(value)) {
    return value.map(sortKeys);
  }
  if (value && typeof value === "object") {
    const record = value as Record<string, unknown>;
    const out: Record<string, unknown> = {};
    for (const key of Object.keys(record).sort()) {
      out[key] = sortKeys(record[key]);
    }
    return out;
  }
  return value;
}
