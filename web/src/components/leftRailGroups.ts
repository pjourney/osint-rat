import type { AppView } from "../api/types";

export const LEFT_RAIL_GROUP_IDS = [
  "command",
  "ontology",
  "graph",
  "temporal",
  "analysis",
  "governance",
] as const;

export type LeftRailGroupId = (typeof LEFT_RAIL_GROUP_IDS)[number];

export type LeftRailGroupDef = {
  id: LeftRailGroupId;
  label: string;
  viewIds: readonly AppView[];
};

export type FilteredLeftRailGroup = {
  id: LeftRailGroupId;
  label: string;
  viewIds: readonly AppView[];
  matchCount: number;
};

/** Compile-time exhaustive map: every AppView belongs to exactly one domain. */
export const LEFT_RAIL_VIEW_GROUP: { readonly [K in AppView]: LeftRailGroupId } = {
  workspace: "command",
  mission: "command",
  portfolio: "command",
  cases: "command",
  views: "command",
  ontology: "ontology",
  triad: "ontology",
  dossier360: "ontology",
  dossier: "ontology",
  compare: "ontology",
  identifierCorrelation: "ontology",
  resolution: "ontology",
  bulkTriage: "ontology",
  assertionConflicts: "ontology",
  graph: "graph",
  map: "graph",
  pathfinding: "graph",
  egoNetwork: "graph",
  relationships: "graph",
  intel: "graph",
  timeline: "temporal",
  temporalReplay: "temporal",
  temporalAnomalies: "temporal",
  snapshots: "temporal",
  ach: "analysis",
  achSensitivity: "analysis",
  oql: "analysis",
  queryBuilder: "analysis",
  briefing: "analysis",
  notebook: "analysis",
  lineage: "analysis",
  releaseReadiness: "governance",
  blindspotAnalysis: "governance",
  health: "governance",
  evidenceVault: "governance",
  audit: "governance",
  auditChain: "governance",
  governance: "governance",
  caseCompare: "governance",
  blueprints: "governance",
  playbooks: "governance",
  collectors: "governance",
  proposals: "governance",
  stix: "governance",
};

export const LEFT_RAIL_STUDIO_LABELS: { readonly [K in AppView]: string } = {
  workspace: "Workspace",
  mission: "Mission Control",
  portfolio: "Portfolio",
  cases: "Cases & Archives",
  views: "Saved Views",
  ontology: "Ontology",
  triad: "Triad",
  dossier360: "Dossier 360",
  dossier: "Dossier",
  compare: "Compare",
  identifierCorrelation: "Identifiers",
  resolution: "Resolution",
  bulkTriage: "Bulk Triage",
  assertionConflicts: "Assertions",
  graph: "Graph",
  map: "Geo Map",
  pathfinding: "Pathfinder",
  egoNetwork: "Ego Net",
  relationships: "Relationships",
  intel: "Intel",
  timeline: "Timeline",
  temporalReplay: "Replay",
  temporalAnomalies: "Anomalies",
  snapshots: "Snapshot Δ",
  ach: "ACH Studio",
  achSensitivity: "ACH Sim",
  oql: "OQL Studio",
  queryBuilder: "Query Builder",
  briefing: "Briefing",
  notebook: "Notebook",
  lineage: "Lineage",
  releaseReadiness: "Release Gate",
  blindspotAnalysis: "Blind Spots",
  health: "Health",
  evidenceVault: "Evidence Vault",
  audit: "Audit",
  auditChain: "Audit Chain",
  governance: "Governance",
  caseCompare: "Case Diff",
  blueprints: "Blueprints",
  playbooks: "Playbooks",
  collectors: "Collectors",
  proposals: "AI Review",
  stix: "STIX Studio",
};

export const LEFT_RAIL_GROUPS: readonly LeftRailGroupDef[] = [
  {
    id: "command",
    label: "Command",
    viewIds: ["workspace", "mission", "portfolio", "cases", "views"],
  },
  {
    id: "ontology",
    label: "Ontology & Identity",
    viewIds: [
      "ontology",
      "triad",
      "dossier360",
      "dossier",
      "compare",
      "identifierCorrelation",
      "resolution",
      "bulkTriage",
      "assertionConflicts",
    ],
  },
  {
    id: "graph",
    label: "Graph & Spatial",
    viewIds: ["graph", "map", "pathfinding", "egoNetwork", "relationships", "intel"],
  },
  {
    id: "temporal",
    label: "Temporal & Detection",
    viewIds: ["timeline", "temporalReplay", "temporalAnomalies", "snapshots"],
  },
  {
    id: "analysis",
    label: "Analysis & Reporting",
    viewIds: ["ach", "achSensitivity", "oql", "queryBuilder", "briefing", "notebook", "lineage"],
  },
  {
    id: "governance",
    label: "Governance & Collection",
    viewIds: [
      "releaseReadiness",
      "blindspotAnalysis",
      "health",
      "evidenceVault",
      "audit",
      "auditChain",
      "governance",
      "caseCompare",
      "blueprints",
      "playbooks",
      "collectors",
      "proposals",
      "stix",
    ],
  },
];

type GroupedViewId = (typeof LEFT_RAIL_GROUPS)[number]["viewIds"][number];
type MissingGroupedView = Exclude<AppView, GroupedViewId>;
type ExtraGroupedView = Exclude<GroupedViewId, AppView>;
type LeftRailCoverageOk = MissingGroupedView extends never
  ? ExtraGroupedView extends never
    ? true
    : ExtraGroupedView
  : MissingGroupedView;
const leftRailCoverageOk: LeftRailCoverageOk = true;

export function groupedViewIds(): AppView[] {
  return LEFT_RAIL_GROUPS.flatMap((group) => [...group.viewIds]);
}

export function groupIdForView(view: AppView): LeftRailGroupId {
  return LEFT_RAIL_VIEW_GROUP[view];
}

export function studioMatchesFilter(
  query: string,
  studioLabel: string,
  groupLabel: string,
): boolean {
  const needle = query.trim().toLowerCase();
  if (needle.length === 0) {
    return true;
  }
  return (
    studioLabel.toLowerCase().includes(needle) || groupLabel.toLowerCase().includes(needle)
  );
}

export function filterLeftRailGroups(query: string): FilteredLeftRailGroup[] {
  return LEFT_RAIL_GROUPS.flatMap((group) => {
    const viewIds = group.viewIds.filter((viewId) =>
      studioMatchesFilter(query, LEFT_RAIL_STUDIO_LABELS[viewId], group.label),
    );
    if (viewIds.length === 0) {
      return [];
    }
    return [
      {
        id: group.id,
        label: group.label,
        viewIds,
        matchCount: viewIds.length,
      },
    ];
  });
}

export function leftRailCoverageIsComplete(): boolean {
  return leftRailCoverageOk;
}
