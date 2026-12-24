/** Pure helpers for Interactive OQL Query & Live Graph-Highlight Studio. */

import { triggerBlobDownload } from "../../api/client";
import type { Entity, Marking, OqlMatch, SavedView } from "../../api/types";
import { isPinnedLensView } from "../graph/lensState";

export type OqlSortKey = "label" | "kind" | "degree" | "created_at" | "provenance";

export type OqlSortState = {
  key: OqlSortKey;
  ascending: boolean;
};

export type OqlTemplate = {
  id: string;
  label: string;
  description: string;
  query: string;
};

export type OqlTokenChip = {
  id: string;
  label: string;
  insert: string;
  kind: "field" | "operator";
};

export type OqlExportRow = {
  entity_id: string;
  kind: string;
  label: string;
  value: string;
  degree: number;
  created_at: string;
  provenance: string;
  marking: string;
  admiralty: string;
};

export const OQL_CEILING_OPTIONS: Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];

export const OQL_DEFAULT_QUERY = "kind = domain LIMIT 25";

export const MAX_RECENT_QUERIES = 12;

/** Curated starters that match the exact grammar in `src/model/oql.rs`. */
export const OQL_TEMPLATES: ReadonlyArray<OqlTemplate> = [
  {
    id: "high-confidence",
    label: "High-confidence",
    description: "Entities corroborated at Admiralty B2 or better",
    query: "admiralty >= B2 ORDER BY degree DESC LIMIT 25",
  },
  {
    id: "domains",
    label: "Domains",
    description: "Domain entities",
    query: "kind = domain LIMIT 25",
  },
  {
    id: "ips",
    label: "IPs",
    description: "IP entities ranked by degree",
    query: "kind = ip ORDER BY degree DESC LIMIT 25",
  },
  {
    id: "domains-ips",
    label: "Domains & IPs",
    description: "Network infrastructure kinds",
    query: "kind in (domain, ip) ORDER BY degree DESC LIMIT 40",
  },
  {
    id: "tlp-green",
    label: "TLP ≤ green",
    description: "Entities at or below TLP:GREEN",
    query: "marking <= tlp:green LIMIT 50",
  },
  {
    id: "uncorroborated",
    label: "Uncorroborated",
    description: "Low-connectivity leads without strong Admiralty",
    query: "degree <= 1 AND NOT admiralty >= B2 ORDER BY created_at DESC LIMIT 50",
  },
  {
    id: "recent",
    label: "Recently observed",
    description: "Newest entities first",
    query: "degree >= 0 ORDER BY created_at DESC LIMIT 25",
  },
  {
    id: "collected",
    label: "Collected",
    description: "COL provenance only",
    query: "provenance = collected LIMIT 50",
  },
];

/** Clickable field / operator chips for the composer. */
export const OQL_TOKEN_CHIPS: ReadonlyArray<OqlTokenChip> = [
  { id: "field-kind", label: "kind", insert: "kind = ", kind: "field" },
  { id: "field-label", label: "label", insert: 'label ~ "', kind: "field" },
  { id: "field-provenance", label: "provenance", insert: "provenance = ", kind: "field" },
  { id: "field-marking", label: "marking", insert: "marking <= ", kind: "field" },
  { id: "field-tag", label: "tag", insert: "tag = ", kind: "field" },
  { id: "field-prop", label: "prop", insert: "has prop.", kind: "field" },
  { id: "field-admiralty", label: "admiralty", insert: "admiralty >= ", kind: "field" },
  { id: "field-degree", label: "degree", insert: "degree >= ", kind: "field" },
  { id: "field-rel", label: "has rel", insert: "has rel ", kind: "field" },
  { id: "field-within", label: "within", insert: 'within 2 hops of "', kind: "field" },
  { id: "op-eq", label: "=", insert: " = ", kind: "operator" },
  { id: "op-contains", label: "~", insert: " ~ ", kind: "operator" },
  { id: "op-in", label: "IN", insert: " in (", kind: "operator" },
  { id: "op-le", label: "<=", insert: " <= ", kind: "operator" },
  { id: "op-ge", label: ">=", insert: " >= ", kind: "operator" },
  { id: "op-and", label: "AND", insert: " AND ", kind: "operator" },
  { id: "op-or", label: "OR", insert: " OR ", kind: "operator" },
  { id: "op-not", label: "NOT", insert: "NOT ", kind: "operator" },
  { id: "op-order", label: "ORDER BY", insert: " ORDER BY degree DESC", kind: "operator" },
  { id: "op-limit", label: "LIMIT", insert: " LIMIT 25", kind: "operator" },
];

/** Back-compat alias for older example chips. */
export const OQL_EXAMPLES: Array<{ label: string; query: string }> = OQL_TEMPLATES.map(
  (template) => ({
    label: template.label,
    query: template.query,
  }),
);

export function createInitialSortState(): OqlSortState {
  return { key: "degree", ascending: false };
}

export function nextSortState(current: OqlSortState, key: OqlSortKey): OqlSortState {
  if (current.key === key) {
    return { key, ascending: !current.ascending };
  }
  const ascending = key === "label" || key === "kind" || key === "provenance";
  return { key, ascending };
}

export function insertTokenAtCursor(
  source: string,
  token: string,
  cursorStart: number,
  cursorEnd: number = cursorStart,
): { query: string; cursor: number } {
  const start = Math.max(0, Math.min(cursorStart, source.length));
  const end = Math.max(start, Math.min(cursorEnd, source.length));
  const query = `${source.slice(0, start)}${token}${source.slice(end)}`;
  return { query, cursor: start + token.length };
}

export function pushRecentQuery(
  history: readonly string[],
  query: string,
  maxEntries: number = MAX_RECENT_QUERIES,
): string[] {
  const trimmed = query.trim();
  if (!trimmed) {
    return [...history];
  }
  const withoutDupes = history.filter((item) => item !== trimmed);
  return [trimmed, ...withoutDupes].slice(0, Math.max(1, maxEntries));
}

/** Analyst OQL views only — graph-lens envelopes stay in Graph Workbench. */
export function listAnalystSavedViews(views: readonly SavedView[]): SavedView[] {
  return views
    .filter((view) => !isPinnedLensView(view))
    .slice()
    .sort((left, right) => left.name.localeCompare(right.name));
}

export function entityFieldsMap(
  fields: Entity["fields"] | undefined,
): Record<string, string> {
  if (!fields) {
    return {};
  }
  if (Array.isArray(fields)) {
    const out: Record<string, string> = {};
    for (const pair of fields) {
      if (Array.isArray(pair) && pair.length >= 2) {
        out[String(pair[0])] = String(pair[1]);
      }
    }
    return out;
  }
  return { ...fields };
}

export function entityMarking(entity: Entity | undefined): Marking | undefined {
  if (!entity) {
    return undefined;
  }
  const marking = entityFieldsMap(entity.fields).marking;
  if (!marking) {
    return undefined;
  }
  return marking as Marking;
}

export function entityAdmiralty(entity: Entity | undefined): string | null {
  if (!entity) {
    return null;
  }
  const fields = entityFieldsMap(entity.fields);
  const grade = fields.admiralty ?? fields.admiralty_grade ?? fields.grade;
  if (!grade) {
    return null;
  }
  const trimmed = grade.trim();
  return trimmed.length > 0 ? trimmed : null;
}

export function matchProvenance(
  match: OqlMatch,
  entityById: ReadonlyMap<string, Entity>,
): string {
  const entity = entityById.get(match.entity_id);
  return entity?.provenance ?? "";
}

export function sortOqlMatches(
  matches: readonly OqlMatch[],
  sort: OqlSortState,
  entityById: ReadonlyMap<string, Entity> = new Map(),
): OqlMatch[] {
  const copy = [...matches];
  copy.sort((left, right) => {
    let cmp = 0;
    if (sort.key === "degree") {
      cmp = left.degree - right.degree;
    } else if (sort.key === "created_at") {
      cmp = left.created_at.localeCompare(right.created_at);
    } else if (sort.key === "kind") {
      cmp = left.kind.localeCompare(right.kind);
    } else if (sort.key === "provenance") {
      cmp = matchProvenance(left, entityById).localeCompare(
        matchProvenance(right, entityById),
      );
    } else {
      const leftLabel = left.label || left.value;
      const rightLabel = right.label || right.value;
      cmp = leftLabel.localeCompare(rightLabel);
    }
    return sort.ascending ? cmp : -cmp;
  });
  return copy;
}

export function buildOqlExportRows(
  matches: readonly OqlMatch[],
  entityById: ReadonlyMap<string, Entity>,
): OqlExportRow[] {
  return matches.map((match) => {
    const entity = entityById.get(match.entity_id);
    return {
      entity_id: match.entity_id,
      kind: match.kind,
      label: match.label,
      value: match.value,
      degree: match.degree,
      created_at: match.created_at,
      provenance: entity?.provenance ?? "",
      marking: entityMarking(entity) ?? "",
      admiralty: entityAdmiralty(entity) ?? "",
    };
  });
}

/** RFC 4180 CSV field escaping (quotes, commas, CR/LF). */
export function escapeCsvField(value: string | number): string {
  const text = String(value);
  if (/[",\r\n]/.test(text)) {
    return `"${text.replace(/"/g, '""')}"`;
  }
  return text;
}

export function formatOqlMatchesCsv(rows: readonly OqlExportRow[]): string {
  const headers = [
    "entity_id",
    "kind",
    "label",
    "value",
    "degree",
    "created_at",
    "provenance",
    "marking",
    "admiralty",
  ];
  const lines = [headers.join(",")];
  for (const row of rows) {
    lines.push(
      [
        row.entity_id,
        row.kind,
        row.label,
        row.value,
        row.degree,
        row.created_at,
        row.provenance,
        row.marking,
        row.admiralty,
      ]
        .map(escapeCsvField)
        .join(","),
    );
  }
  return `${lines.join("\r\n")}\r\n`;
}

export function formatOqlMatchesJson(rows: readonly OqlExportRow[]): string {
  return `${JSON.stringify(rows, null, 2)}\n`;
}

export function downloadOqlExport(
  content: string,
  filename: string,
  contentType: string,
): void {
  triggerBlobDownload({
    blob: new Blob([content], { type: contentType }),
    filename,
    contentType,
  });
}

export function oqlExportFilename(caseId: string, format: "csv" | "json"): string {
  const safe =
    caseId
      .trim()
      .replace(/[^a-zA-Z0-9._-]+/g, "-")
      .replace(/^-+|-+$/g, "")
      .slice(0, 48) || "case";
  return `oql-results-${safe}.${format}`;
}

export function collectMatchEntityIds(matches: readonly OqlMatch[]): string[] {
  const ids: string[] = [];
  const seen = new Set<string>();
  for (const match of matches) {
    if (seen.has(match.entity_id)) {
      continue;
    }
    seen.add(match.entity_id);
    ids.push(match.entity_id);
  }
  return ids;
}

export function formatElapsedMs(startedAt: number, finishedAt: number): string {
  const elapsed = Math.max(0, finishedAt - startedAt);
  if (elapsed < 1000) {
    return `${elapsed} ms`;
  }
  return `${(elapsed / 1000).toFixed(2)} s`;
}

export function canSaveView(options: {
  name: string;
  query: string;
  busy: boolean;
}): boolean {
  if (options.busy) {
    return false;
  }
  return options.name.trim().length > 0 && options.query.trim().length > 0;
}
