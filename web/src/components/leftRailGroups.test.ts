import { describe, expect, it } from "vitest";
import type { AppView } from "../api/types";
import {
  LEFT_RAIL_GROUPS,
  LEFT_RAIL_STUDIO_LABELS,
  filterLeftRailGroups,
  groupedViewIds,
  groupIdForView,
  studioMatchesFilter,
} from "./leftRailGroups";

const ALL_APP_VIEWS = [
  "workspace",
  "mission",
  "ontology",
  "timeline",
  "graph",
  "map",
  "triad",
  "ach",
  "oql",
  "intel",
  "dossier",
  "briefing",
  "snapshots",
  "playbooks",
  "governance",
  "proposals",
  "resolution",
  "audit",
  "stix",
  "cases",
  "views",
  "collectors",
  "portfolio",
  "notebook",
  "lineage",
  "queryBuilder",
  "dossier360",
  "pathfinding",
  "compare",
  "temporalReplay",
  "health",
  "bulkTriage",
  "relationships",
  "evidenceVault",
  "assertionConflicts",
  "releaseReadiness",
  "caseCompare",
  "achSensitivity",
  "egoNetwork",
  "temporalAnomalies",
  "identifierCorrelation",
  "blindspotAnalysis",
  "blueprints",
  "auditChain",
] as const satisfies readonly AppView[];

type ListedAppView = (typeof ALL_APP_VIEWS)[number];
type MissingListedAppView = Exclude<AppView, ListedAppView>;
const listedAppViewsAreExhaustive: MissingListedAppView extends never ? true : never = true;

describe("leftRailGroups coverage", () => {
  it("lists every AppView in the independent catalog", () => {
    expect(listedAppViewsAreExhaustive).toBe(true);
    expect(ALL_APP_VIEWS).toHaveLength(44);
  });

  it("covers every AppView exactly once with no duplicates or missing studios", () => {
    const grouped = groupedViewIds();
    const unique = new Set(grouped);
    expect(unique.size).toBe(grouped.length);
    expect([...unique].sort()).toEqual([...ALL_APP_VIEWS].sort());
    expect(grouped).toHaveLength(ALL_APP_VIEWS.length);
  });

  it("partitions studios into the six named domain groups", () => {
    expect(LEFT_RAIL_GROUPS.map((group) => group.label)).toEqual([
      "Command",
      "Ontology & Identity",
      "Graph & Spatial",
      "Temporal & Detection",
      "Analysis & Reporting",
      "Governance & Collection",
    ]);
    expect(LEFT_RAIL_GROUPS).toHaveLength(6);
  });

  it("places each studio in the expected domain", () => {
    expect(groupIdForView("workspace")).toBe("command");
    expect(groupIdForView("identifierCorrelation")).toBe("ontology");
    expect(groupIdForView("egoNetwork")).toBe("graph");
    expect(groupIdForView("temporalAnomalies")).toBe("temporal");
    expect(groupIdForView("achSensitivity")).toBe("analysis");
    expect(groupIdForView("blindspotAnalysis")).toBe("governance");
    expect(groupIdForView("auditChain")).toBe("governance");
  });

  it("labels every grouped studio", () => {
    for (const viewId of groupedViewIds()) {
      expect(LEFT_RAIL_STUDIO_LABELS[viewId].length).toBeGreaterThan(0);
    }
  });
});

describe("leftRailGroups filter matching", () => {
  it("matches studio labels case-insensitively", () => {
    expect(studioMatchesFilter("GRAPH", "Graph", "Graph & Spatial")).toBe(true);
    expect(studioMatchesFilter("dossier 360", "Dossier 360", "Ontology & Identity")).toBe(true);
    expect(studioMatchesFilter("path", "Pathfinder", "Graph & Spatial")).toBe(true);
  });

  it("matches group names case-insensitively", () => {
    expect(studioMatchesFilter("temporal", "Replay", "Temporal & Detection")).toBe(true);
    expect(studioMatchesFilter("GOVERNANCE", "Audit", "Governance & Collection")).toBe(true);
  });

  it("returns false when neither label nor group matches", () => {
    expect(studioMatchesFilter("zzzz", "Workspace", "Command")).toBe(false);
  });

  it("treats blank queries as a full match", () => {
    expect(studioMatchesFilter("   ", "Workspace", "Command")).toBe(true);
    expect(filterLeftRailGroups("")).toHaveLength(6);
    expect(filterLeftRailGroups("   ").flatMap((group) => group.viewIds)).toHaveLength(44);
  });

  it("filters studios by label and keeps matching groups", () => {
    const filtered = filterLeftRailGroups("path");
    expect(filtered.map((group) => group.id)).toEqual(["graph"]);
    expect(filtered[0]?.viewIds).toEqual(["pathfinding"]);
    expect(filtered[0]?.matchCount).toBe(1);
  });

  it("expands every studio in a group when the group name matches", () => {
    const filtered = filterLeftRailGroups("temporal");
    expect(filtered).toHaveLength(1);
    expect(filtered[0]?.id).toBe("temporal");
    expect(filtered[0]?.viewIds).toEqual([
      "timeline",
      "temporalReplay",
      "temporalAnomalies",
      "snapshots",
    ]);
    expect(filtered[0]?.matchCount).toBe(4);
  });

  it("returns no groups when nothing matches", () => {
    expect(filterLeftRailGroups("no-such-studio")).toEqual([]);
  });
});
