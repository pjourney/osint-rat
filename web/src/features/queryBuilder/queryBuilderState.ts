/** Pure helpers for Visual Ontology Query Builder & Facet Explorer Studio. */

import { triggerBlobDownload } from "../../api/client";
import type {
  FacetBucket,
  Marking,
  VisualQueryResultView,
  VisualQueryRow,
  VisualQuerySpec,
  VisualQueryTarget,
} from "../../api/types";

export type QueryBuilderProvenance = "collected" | "extracted" | "analyst" | "ai";

export type QueryBuilderSortKey =
  | "label"
  | "kind"
  | "provenance"
  | "marking"
  | "confidence"
  | "degree"
  | "created_at";

export type QueryBuilderUiState = {
  target: VisualQueryTarget;
  kinds: string[];
  provenances: QueryBuilderProvenance[];
  markings: Marking[];
  minConfidence: number;
  valueContains: string;
  predicate: string;
  limit: number;
  sortKey: QueryBuilderSortKey;
  sortDir: "asc" | "desc";
  confirmSave: boolean;
  saveName: string;
};

export type QueryBuilderRecipe = {
  id: string;
  label: string;
  spec: Partial<QueryBuilderUiState>;
};

export const QUERY_BUILDER_TARGETS: ReadonlyArray<{ id: VisualQueryTarget; label: string }> = [
  { id: "entities", label: "Entities" },
  { id: "links", label: "Links" },
  { id: "evidence", label: "Evidence" },
];

export const QUERY_BUILDER_ENTITY_KINDS: readonly string[] = [
  "person",
  "organization",
  "domain",
  "hostname",
  "ip",
  "email",
  "username",
  "url",
  "repository",
  "file",
  "location",
  "phone",
  "asn",
  "certificate",
  "unknown",
];

export const QUERY_BUILDER_EVIDENCE_KINDS: readonly string[] = [
  "finding",
  "dns",
  "rdap",
  "http",
  "tls",
  "ct",
  "ip_intel",
  "repository",
  "file",
  "command",
  "web",
  "document",
  "manual",
  "stix",
  "misp",
];

export const QUERY_BUILDER_PROVENANCES: ReadonlyArray<{
  id: QueryBuilderProvenance;
  badge: "COL" | "EXT" | "ANL" | "AI";
}> = [
  { id: "collected", badge: "COL" },
  { id: "extracted", badge: "EXT" },
  { id: "analyst", badge: "ANL" },
  { id: "ai", badge: "AI" },
];

export const QUERY_BUILDER_MARKINGS: readonly Marking[] = [
  "unmarked",
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];

export const QUERY_BUILDER_RECIPES: readonly QueryBuilderRecipe[] = [
  {
    id: "high-confidence-collected",
    label: "High-Confidence Collected Entities",
    spec: {
      target: "entities",
      kinds: [],
      provenances: ["collected"],
      markings: [],
      minConfidence: 0.8,
      valueContains: "",
      predicate: "",
    },
  },
  {
    id: "ai-claims",
    label: "AI-Inferred Claims to Review",
    spec: {
      target: "evidence",
      kinds: ["finding"],
      provenances: ["ai"],
      markings: [],
      minConfidence: 0,
      valueContains: "",
      predicate: "",
    },
  },
  {
    id: "infra-domains",
    label: "All Infrastructure & Domains",
    spec: {
      target: "entities",
      kinds: ["domain", "hostname", "ip", "asn", "certificate"],
      provenances: [],
      markings: [],
      minConfidence: 0,
      valueContains: "",
      predicate: "",
    },
  },
  {
    id: "analyst-links",
    label: "Analyst Links",
    spec: {
      target: "links",
      kinds: [],
      provenances: ["analyst"],
      markings: [],
      minConfidence: 0,
      valueContains: "",
      predicate: "",
    },
  },
];

const QUERY_BUILDER_SESSION = new Map<string, QueryBuilderUiState>();

export function createInitialQueryBuilderState(): QueryBuilderUiState {
  return {
    target: "entities",
    kinds: [],
    provenances: [],
    markings: [],
    minConfidence: 0,
    valueContains: "",
    predicate: "",
    limit: 100,
    sortKey: "label",
    sortDir: "asc",
    confirmSave: false,
    saveName: "",
  };
}

export function loadQueryBuilderSession(caseId: string): QueryBuilderUiState {
  const cached = QUERY_BUILDER_SESSION.get(caseId);
  if (!cached) {
    return createInitialQueryBuilderState();
  }
  return {
    ...cached,
    kinds: [...cached.kinds],
    provenances: [...cached.provenances],
    markings: [...cached.markings],
  };
}

export function saveQueryBuilderSession(caseId: string, state: QueryBuilderUiState): void {
  QUERY_BUILDER_SESSION.set(caseId, {
    ...state,
    kinds: [...state.kinds],
    provenances: [...state.provenances],
    markings: [...state.markings],
  });
}

export function clearQueryBuilderSession(caseId?: string): void {
  if (caseId) {
    QUERY_BUILDER_SESSION.delete(caseId);
    return;
  }
  QUERY_BUILDER_SESSION.clear();
}

export function patchQueryBuilderState(
  current: QueryBuilderUiState,
  partial: Partial<QueryBuilderUiState>,
): QueryBuilderUiState {
  return { ...current, ...partial };
}

export function toggleListValue<T extends string>(values: readonly T[], value: T): T[] {
  return values.includes(value) ? values.filter((item) => item !== value) : [...values, value];
}

export function resetQueryBuilderFilters(current: QueryBuilderUiState): QueryBuilderUiState {
  return {
    ...createInitialQueryBuilderState(),
    sortKey: current.sortKey,
    sortDir: current.sortDir,
  };
}

export function applyQueryBuilderRecipe(
  current: QueryBuilderUiState,
  recipeId: string,
): QueryBuilderUiState {
  const recipe = QUERY_BUILDER_RECIPES.find((item) => item.id === recipeId);
  if (!recipe) {
    return current;
  }
  return {
    ...current,
    ...recipe.spec,
    confirmSave: false,
  };
}

export function kindsForTarget(target: VisualQueryTarget): readonly string[] {
  if (target === "evidence") {
    return QUERY_BUILDER_EVIDENCE_KINDS;
  }
  return QUERY_BUILDER_ENTITY_KINDS;
}

export function toVisualQuerySpec(
  state: QueryBuilderUiState,
  options: { maxMarking?: Marking; asOf?: string; knownAt?: string } = {},
): VisualQuerySpec {
  const spec: VisualQuerySpec = {
    target: state.target,
    kinds: [...state.kinds].sort(),
    provenances: [...state.provenances].sort(),
    markings: [...state.markings].sort(),
    limit: state.limit,
  };
  if (state.minConfidence > 0) {
    spec.min_confidence = state.minConfidence;
  }
  const valueContains = state.valueContains.trim();
  if (valueContains) {
    spec.value_contains = valueContains;
  }
  const predicate = state.predicate.trim();
  if (predicate) {
    spec.predicate = predicate;
  }
  if (options.maxMarking) {
    spec.max_marking = options.maxMarking;
  }
  if (options.asOf?.trim()) {
    spec.as_of = options.asOf.trim();
    if (options.knownAt?.trim()) {
      spec.known_at = options.knownAt.trim();
    }
  }
  return spec;
}

export function toggleFacetFilter(
  state: QueryBuilderUiState,
  facet: "kind" | "provenance" | "marking" | "predicate",
  key: string,
): QueryBuilderUiState {
  if (facet === "kind") {
    return { ...state, kinds: toggleListValue(state.kinds, key) };
  }
  if (facet === "provenance") {
    const mapped = provenanceFromBadge(key);
    if (!mapped) {
      return state;
    }
    return { ...state, provenances: toggleListValue(state.provenances, mapped) };
  }
  if (facet === "marking") {
    const marking = QUERY_BUILDER_MARKINGS.find((item) => item === key);
    if (!marking) {
      return state;
    }
    return { ...state, markings: toggleListValue(state.markings, marking) };
  }
  return { ...state, predicate: state.predicate === key ? "" : key };
}

export function provenanceFromBadge(key: string): QueryBuilderProvenance | null {
  switch (key) {
    case "COL":
    case "collected":
      return "collected";
    case "EXT":
    case "extracted":
    case "external":
      return "extracted";
    case "ANL":
    case "analyst":
      return "analyst";
    case "AI":
    case "ai":
    case "agent":
      return "ai";
    default:
      return null;
  }
}

export function sortQueryBuilderRows(
  rows: readonly VisualQueryRow[],
  sortKey: QueryBuilderSortKey,
  sortDir: "asc" | "desc",
): VisualQueryRow[] {
  const direction = sortDir === "asc" ? 1 : -1;
  return [...rows].sort((left, right) => {
    const compared = compareRows(left, right, sortKey);
    if (compared !== 0) {
      return compared * direction;
    }
    return left.id.localeCompare(right.id);
  });
}

function compareRows(
  left: VisualQueryRow,
  right: VisualQueryRow,
  sortKey: QueryBuilderSortKey,
): number {
  switch (sortKey) {
    case "kind":
      return left.kind.localeCompare(right.kind);
    case "provenance":
      return left.provenance.localeCompare(right.provenance);
    case "marking":
      return left.marking.localeCompare(right.marking);
    case "confidence":
      return (left.confidence ?? -1) - (right.confidence ?? -1);
    case "degree":
      return left.degree - right.degree;
    case "created_at":
      return left.created_at.localeCompare(right.created_at);
    case "label":
    default:
      return left.label.localeCompare(right.label);
  }
}

export function nextQueryBuilderSort(
  currentKey: QueryBuilderSortKey,
  currentDir: "asc" | "desc",
  nextKey: QueryBuilderSortKey,
): { sortKey: QueryBuilderSortKey; sortDir: "asc" | "desc" } {
  if (currentKey === nextKey) {
    return { sortKey: currentKey, sortDir: currentDir === "asc" ? "desc" : "asc" };
  }
  return { sortKey: nextKey, sortDir: "asc" };
}

export function facetBarWidth(count: number, buckets: readonly FacetBucket[]): number {
  const max = buckets.reduce((current, bucket) => Math.max(current, bucket.count), 0);
  if (max <= 0) {
    return 0;
  }
  return Math.round((count / max) * 100);
}

export function formatQueryBuilderJson(view: VisualQueryResultView): string {
  return `${JSON.stringify(view, null, 2)}\n`;
}

export function formatQueryBuilderCsv(view: VisualQueryResultView): string {
  const header = [
    "id",
    "target",
    "kind",
    "label",
    "sublabel",
    "provenance",
    "marking",
    "confidence",
    "degree",
    "created_at",
  ];
  const lines = [header.join(",")];
  for (const row of view.rows) {
    lines.push(
      [
        csvCell(row.id),
        csvCell(row.target),
        csvCell(row.kind),
        csvCell(row.label),
        csvCell(row.sublabel),
        csvCell(row.provenance),
        csvCell(row.marking),
        csvCell(row.confidence === null || row.confidence === undefined ? "" : String(row.confidence)),
        csvCell(String(row.degree)),
        csvCell(row.created_at),
      ].join(","),
    );
  }
  return `${lines.join("\n")}\n`;
}

function csvCell(value: string): string {
  if (/[",\n]/.test(value)) {
    return `"${value.replaceAll('"', '""')}"`;
  }
  return value;
}

export function queryBuilderExportFilename(
  caseId: string,
  format: "json" | "csv",
): string {
  return `query-builder-${caseId.slice(0, 8)}.${format}`;
}

export function downloadQueryBuilderExport(
  view: VisualQueryResultView,
  format: "json" | "csv",
): void {
  const body = format === "json" ? formatQueryBuilderJson(view) : formatQueryBuilderCsv(view);
  const contentType = format === "json" ? "application/json" : "text/csv";
  const blob = new Blob([body], { type: contentType });
  triggerBlobDownload({
    blob,
    filename: queryBuilderExportFilename(view.case_id, format),
    contentType,
  });
}

export function canSaveCompiledView(name: string, compiledOql: string, confirmed: boolean): boolean {
  return confirmed && name.trim().length > 0 && compiledOql.trim().length > 0;
}
