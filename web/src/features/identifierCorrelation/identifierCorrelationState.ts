/** Pure helpers for Entity Alias, Identifier & Handle Correlation Studio. No network or storage. */

import { triggerBlobDownload } from "../../api/client";
import type {
  EntityCollisionPair,
  IdentifierCluster,
  IdentifierCollisionRisk,
  IdentifierCorrelationQuery,
  IdentifierCorrelationView,
  IdentifierKind,
  IdentifierProvenanceMix,
  Marking,
} from "../../api/types";

export const DEFAULT_IDENTIFIER_LIMIT = 200;
export const IDENTIFIER_KINDS: readonly IdentifierKind[] = [
  "email",
  "domain",
  "ip",
  "handle",
  "phone",
  "hash",
  "uri",
  "alias",
];
export const IDENTIFIER_RISKS: readonly IdentifierCollisionRisk[] = [
  "critical",
  "high",
  "medium",
  "low",
];

export type IdentifierStudioTab = "directory" | "pairs";

export type IdentifierCorrelationUiState = {
  tab: IdentifierStudioTab;
  query: string;
  sharedOnly: boolean;
  kindFilter: IdentifierKind | "all";
  riskFilter: IdentifierCollisionRisk | "all";
  provenanceFilter: "all" | "COL" | "EXT" | "ANL" | "AI";
  entityKindFilter: string;
  markingCeiling: Marking | "";
  selectedClusterId: string | null;
  selectedPairId: string | null;
};

export function createInitialIdentifierCorrelationState(
  markingCeiling: Marking | "" = "",
): IdentifierCorrelationUiState {
  return {
    tab: "directory",
    query: "",
    sharedOnly: false,
    kindFilter: "all",
    riskFilter: "all",
    provenanceFilter: "all",
    entityKindFilter: "",
    markingCeiling,
    selectedClusterId: null,
    selectedPairId: null,
  };
}

export function patchIdentifierCorrelationState(
  current: IdentifierCorrelationUiState,
  partial: Partial<IdentifierCorrelationUiState>,
): IdentifierCorrelationUiState {
  return { ...current, ...partial };
}

export function toIdentifierCorrelationQuery(
  state: IdentifierCorrelationUiState,
  extras: { asOf?: string; knownAt?: string; markingCeiling?: Marking } = {},
): IdentifierCorrelationQuery {
  const query: IdentifierCorrelationQuery = {
    shared_only: state.sharedOnly,
    limit: DEFAULT_IDENTIFIER_LIMIT,
  };
  if (state.kindFilter !== "all") {
    query.kinds = state.kindFilter;
  }
  if (state.entityKindFilter) {
    query.entity_kinds = state.entityKindFilter;
  }
  if (state.provenanceFilter === "COL") {
    query.provenance = "COL";
  } else if (state.provenanceFilter === "EXT") {
    query.provenance = "EXT";
  } else if (state.provenanceFilter === "ANL") {
    query.provenance = "ANL";
  } else if (state.provenanceFilter === "AI") {
    query.provenance = "AI";
  }
  if (state.query.trim()) {
    query.q = state.query.trim();
  }
  if (extras.asOf) {
    query.as_of = extras.asOf;
  }
  if (extras.knownAt) {
    query.known_at = extras.knownAt;
  }
  const ceiling = state.markingCeiling || extras.markingCeiling;
  if (ceiling) {
    query.marking_ceiling = ceiling;
  }
  return query;
}

export function riskRank(risk: IdentifierCollisionRisk): number {
  switch (risk) {
    case "critical":
      return 0;
    case "high":
      return 1;
    case "medium":
      return 2;
    case "low":
      return 3;
  }
}

export function provenanceBadges(mix: IdentifierProvenanceMix): string[] {
  const badges: string[] = [];
  if (mix.collected > 0) {
    badges.push("COL");
  }
  if (mix.external > 0) {
    badges.push("EXT");
  }
  if (mix.analyst > 0 || mix.analytical > 0) {
    badges.push("ANL");
  }
  if (mix.agent > 0) {
    badges.push("AI");
  }
  return badges;
}

export function sortClusters(clusters: IdentifierCluster[]): IdentifierCluster[] {
  return [...clusters].sort((left, right) => {
    const riskDelta = riskRank(left.collision_risk) - riskRank(right.collision_risk);
    if (riskDelta !== 0) {
      return riskDelta;
    }
    if (right.entity_count !== left.entity_count) {
      return right.entity_count - left.entity_count;
    }
    const kindDelta = left.kind.localeCompare(right.kind);
    if (kindDelta !== 0) {
      return kindDelta;
    }
    return left.normalized_value.localeCompare(right.normalized_value);
  });
}

export function sortPairs(pairs: EntityCollisionPair[]): EntityCollisionPair[] {
  return [...pairs].sort((left, right) => {
    if (right.collision_score !== left.collision_score) {
      return right.collision_score - left.collision_score;
    }
    return left.pair_id.localeCompare(right.pair_id);
  });
}

export function filterClusters(
  clusters: IdentifierCluster[],
  state: Pick<IdentifierCorrelationUiState, "kindFilter" | "riskFilter" | "provenanceFilter" | "query">,
): IdentifierCluster[] {
  const needle = state.query.trim().toLowerCase();
  return sortClusters(clusters).filter((cluster) => {
    if (state.kindFilter !== "all" && cluster.kind !== state.kindFilter) {
      return false;
    }
    if (state.riskFilter !== "all" && cluster.collision_risk !== state.riskFilter) {
      return false;
    }
    if (
      state.provenanceFilter !== "all" &&
      !provenanceBadges(cluster.provenance_mix).includes(state.provenanceFilter)
    ) {
      return false;
    }
    if (!needle) {
      return true;
    }
    if (cluster.normalized_value.toLowerCase().includes(needle)) {
      return true;
    }
    if (cluster.raw_variants.some((raw) => raw.toLowerCase().includes(needle))) {
      return true;
    }
    return cluster.sightings.some((sighting) => sighting.entity_name.toLowerCase().includes(needle));
  });
}

export function filterPairs(
  pairs: EntityCollisionPair[],
  state: Pick<IdentifierCorrelationUiState, "kindFilter" | "query">,
): EntityCollisionPair[] {
  const needle = state.query.trim().toLowerCase();
  return sortPairs(pairs).filter((pair) => {
    if (
      state.kindFilter !== "all" &&
      !pair.shared_identifiers.some((item) => item.kind === state.kindFilter)
    ) {
      return false;
    }
    if (!needle) {
      return true;
    }
    if (pair.left_entity_name.toLowerCase().includes(needle)) {
      return true;
    }
    if (pair.right_entity_name.toLowerCase().includes(needle)) {
      return true;
    }
    return pair.shared_identifiers.some((item) =>
      item.normalized_value.toLowerCase().includes(needle),
    );
  });
}

export function formatIdentifierCorrelationJson(view: IdentifierCorrelationView): string {
  return `${JSON.stringify(view, null, 2)}\n`;
}

export function formatIdentifierCorrelationCsv(view: IdentifierCorrelationView): string {
  const header = [
    "cluster_id",
    "kind",
    "normalized_value",
    "entity_count",
    "sighting_count",
    "collision_risk",
    "raw_variants",
    "source_fields",
  ];
  const rows = sortClusters(view.clusters).map((cluster) =>
    [
      cluster.cluster_id,
      cluster.kind,
      cluster.normalized_value,
      String(cluster.entity_count),
      String(cluster.sighting_count),
      cluster.collision_risk,
      cluster.raw_variants.join("|"),
      cluster.source_fields.join("|"),
    ]
      .map(csvEscape)
      .join(","),
  );
  return `${header.join(",")}\n${rows.join("\n")}\n`;
}

export function formatIdentifierCollisionCsv(view: IdentifierCorrelationView): string {
  const header = [
    "pair_id",
    "left_entity_name",
    "right_entity_name",
    "left_entity_kind",
    "right_entity_kind",
    "collision_score",
    "link_kind",
    "shared_identifiers",
  ];
  const rows = sortPairs(view.collision_pairs).map((pair) =>
    [
      pair.pair_id,
      pair.left_entity_name,
      pair.right_entity_name,
      pair.left_entity_kind,
      pair.right_entity_kind,
      String(pair.collision_score),
      pair.link_kind,
      pair.shared_identifiers.map((item) => `${item.kind}:${item.normalized_value}`).join("|"),
    ]
      .map(csvEscape)
      .join(","),
  );
  return `${header.join(",")}\n${rows.join("\n")}\n`;
}

export function formatIdentifierCorrelationMarkdown(view: IdentifierCorrelationView): string {
  const lines = [
    `# Identifier Correlation Briefing — ${view.case_name}`,
    "",
    `- Unique identifiers: ${view.summary.total_unique_identifiers}`,
    `- Shared identifiers: ${view.summary.shared_identifier_count}`,
    `- Collision pairs: ${view.summary.collision_pair_count}`,
    `- High/critical collisions: ${view.summary.high_critical_collision_count}`,
    "",
    "| Risk | Kind | Normalized | Entities | Sightings |",
    "| --- | --- | --- | --- | --- |",
  ];
  for (const cluster of sortClusters(view.clusters)) {
    lines.push(
      `| ${cluster.collision_risk} | ${cluster.kind} | ${cluster.normalized_value} | ${cluster.entity_count} | ${cluster.sighting_count} |`,
    );
  }
  lines.push("", "## Collision pairs", "");
  lines.push("| Score | Left | Right | Link | Shared |");
  lines.push("| --- | --- | --- | --- | --- |");
  for (const pair of sortPairs(view.collision_pairs)) {
    const shared = pair.shared_identifiers
      .map((item) => `${item.kind}:${item.normalized_value}`)
      .join(", ");
    lines.push(
      `| ${pair.collision_score} | ${pair.left_entity_name} | ${pair.right_entity_name} | ${pair.link_kind} | ${shared} |`,
    );
  }
  lines.push("");
  return `${lines.join("\n")}\n`;
}

export function identifierCorrelationExportFilename(
  caseId: string,
  format: "json" | "csv" | "md",
): string {
  const safe = caseId.replace(/[^a-zA-Z0-9._-]+/g, "_");
  return `identifier-correlation-${safe}.${format}`;
}

export function downloadIdentifierCorrelationExport(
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

function csvEscape(value: string): string {
  if (/[",\n]/.test(value)) {
    return `"${value.replace(/"/g, '""')}"`;
  }
  return value;
}
