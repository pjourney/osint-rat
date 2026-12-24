import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import {
  Clock3,
  Focus,
  GitBranch,
  Maximize2,
  Minus,
  Plus,
  RefreshCw,
  Route,
  Search,
  Waves,
} from "lucide-react";
import type { ApiClient } from "../../api/client";
import type {
  BridgesReport,
  CaseEvent,
  CentralityReport,
  CommunityReport,
  CyclesReport,
  EgoDiffReport,
  Entity,
  GraphAsOfView,
  GraphTemporalDiffView,
  GraphWorkbenchView,
  LinkPredictionReport,
  Marking,
  MotifsReport,
  PredictedLink,
  ProvenanceBadgeCode,
  Relationship,
  SearchAroundView,
  ShortestPathsReport,
  TemporalAxisQuery,
} from "../../api/types";
import { entityDisplay, kindOf } from "../../lib/format";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import { communityColor, GRAPH_COLORS, kindColor } from "./colors";
import { GraphCanvas, type CanvasEdge, type CanvasNode } from "./GraphCanvas";
import { GraphInspectorDrawer } from "./GraphInspectorDrawer";
import { GraphMiniMap } from "./GraphMiniMap";
import { subgraphToCsv, subgraphToJson } from "./subgraphExport";
import {
  downloadText,
  workbenchBridges,
  workbenchCentrality,
  workbenchCommunities,
} from "./workbenchState";
import { GraphExportPopover } from "./GraphExportPopover";
import {
  buildPresentationEdges,
  buildPresentationNodes,
} from "./graphExport";
import { computeLayout, type LayoutKind, type LayoutPoint } from "./layout";
import {
  captureGraphLens,
  filterEntitiesByLens,
  formatLensCaption,
  type GraphLensSnapshot,
} from "./lensState";
import { PinnedLensesPopover } from "./PinnedLensesPopover";
import {
  bridgeHighlight,
  centralityRankMap,
  communityMembership,
  egoDiffEdgeRole,
  egoDiffNodeRole,
  egoDiffSummary,
  emptyHighlight,
  motifHighlight,
  oqlMatchHighlight,
  pathHighlight,
  predicateChain,
  suggestedLinkHighlight,
  toggleOverlay,
  type MotifHighlightItem,
  type OverlayFlags,
} from "./state";
import {
  extractTimelineAnchors,
  formatTemporalDeltaPill,
  mergeTemporalGraph,
  type TemporalWorkbenchMode,
} from "./temporalDiff";

const LENS_PROVENANCE: ProvenanceBadgeCode[] = ["COL", "EXT", "ANL", "AI"];
const LENS_MARKINGS: Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];

export type SuggestedLinkAuthorRequest = {
  fromId: string;
  toId: string;
  provenance: "analytical";
};

type TimeTravelPanelMode = "as-of" | "diff";

type Props = {
  client: ApiClient;
  caseId: string;
  caseName?: string;
  caseMarking?: Marking;
  entities: Entity[];
  relationships: Relationship[];
  events?: CaseEvent[];
  selectedEntityId: string | null;
  onSelectEntity: (entityId: string | null) => void;
  pathSourceId: string | null;
  pathTargetId: string | null;
  onPathSource: (entityId: string | null) => void;
  onPathTarget: (entityId: string | null) => void;
  egoDiffRequest: { entityId: string } | null;
  onEgoDiffRequestConsumed: () => void;
  searchAroundRequest: { entityId: string } | null;
  onSearchAroundRequestConsumed: () => void;
  /** Highlight OQL match entity ids and focus the first (from OQL Studio). */
  oqlHighlightRequest?: { entityIds: string[] } | null;
  onOqlHighlightRequestConsumed?: () => void;
  externalOverlayToggle: keyof OverlayFlags | null;
  onExternalOverlayToggleConsumed: () => void;
  fitRequestToken: number;
  /** Prefill Search Around as_of (ISO) from Timeline "Inspect Graph As-Of". */
  initialAsOf?: string | null;
  onInitialAsOfConsumed?: () => void;
  onAddEntity?: () => void;
  onAddRelationship?: () => void;
  /** Human-in-the-loop authoring handoff for a suggested ANL link (never auto-creates). */
  onAuthorSuggestedLink?: (request: SuggestedLinkAuthorRequest) => void;
  onOpenObjectExplorer?: (entityId: string) => void;
  onOpenTimeline?: (entityId: string) => void;
  /** Narrow split-pane mode: collapse the 320px rail and keep the canvas visible. */
  compact?: boolean;
};

type RailTab = "controls" | "centrality" | "motifs" | "ego" | "suggested";

export function GraphWorkbench({
  client,
  caseId,
  caseName = "Investigation",
  caseMarking = "unmarked",
  entities,
  relationships,
  events = [],
  selectedEntityId,
  onSelectEntity,
  pathSourceId,
  pathTargetId,
  onPathSource,
  onPathTarget,
  egoDiffRequest,
  onEgoDiffRequestConsumed,
  searchAroundRequest,
  onSearchAroundRequestConsumed,
  oqlHighlightRequest = null,
  onOqlHighlightRequestConsumed,
  externalOverlayToggle,
  onExternalOverlayToggleConsumed,
  fitRequestToken,
  initialAsOf = null,
  onInitialAsOfConsumed,
  onAddEntity,
  onAddRelationship,
  onAuthorSuggestedLink,
  onOpenObjectExplorer,
  onOpenTimeline,
  compact = false,
}: Props) {
  const [layoutKind, setLayoutKind] = useState<LayoutKind>("force");
  const [overlays, setOverlays] = useState<OverlayFlags>({
    centrality: false,
    communities: false,
    bridges: false,
    motifs: false,
    suggestedLinks: false,
  });
  const [railTab, setRailTab] = useState<RailTab>("controls");
  const [railOpen, setRailOpen] = useState(!compact);
  const [anchorId, setAnchorId] = useState<string | null>(null);
  const [hops, setHops] = useState(2);
  const [asOf, setAsOf] = useState("");
  const [temporalAxisLive, setTemporalAxisLive] = useState<"valid" | "recorded">("valid");
  const [predicateFilter, setPredicateFilter] = useState("");
  const [workbenchView, setWorkbenchView] = useState<GraphWorkbenchView | null>(null);
  const [fitSelectionToken, setFitSelectionToken] = useState(0);
  const [layoutSnapshot, setLayoutSnapshot] = useState<{
    positions: Map<string, LayoutPoint>;
    pan: { x: number; y: number };
    zoom: number;
    width: number;
    height: number;
  } | null>(null);
  const [inspectorOpen, setInspectorOpen] = useState(false);
  const [inspectedNodeId, setInspectedNodeId] = useState<string | null>(null);
  const layoutBeforeCommunities = useRef<LayoutKind>("force");
  const [lensSearch, setLensSearch] = useState("");
  const [lensKinds, setLensKinds] = useState<string[]>([]);
  const [lensProvenances, setLensProvenances] = useState<ProvenanceBadgeCode[]>([]);
  const [lensCeiling, setLensCeiling] = useState<Marking | null>(null);
  const [showLegend, setShowLegend] = useState(true);
  const [showBanner, setShowBanner] = useState(true);
  const [exportOpen, setExportOpen] = useState(false);
  const [lensesOpen, setLensesOpen] = useState(false);
  const [activeLensName, setActiveLensName] = useState<string | null>(null);

  useEffect(() => {
    if (!initialAsOf) {
      return;
    }
    setAsOf(initialAsOf);
    onInitialAsOfConsumed?.();
  }, [initialAsOf, onInitialAsOfConsumed]);

  useEffect(() => {
    setRailOpen(!compact);
    if (compact) {
      setInspectorOpen(false);
    }
  }, [compact]);
  const [neighborhood, setNeighborhood] = useState<SearchAroundView | null>(null);
  const [focusMode, setFocusMode] = useState(false);
  const [pathReport, setPathReport] = useState<ShortestPathsReport | null>(null);
  const [pathError, setPathError] = useState<string | null>(null);
  const [pathBusy, setPathBusy] = useState(false);
  const [searchBusy, setSearchBusy] = useState(false);
  const [searchError, setSearchError] = useState<string | null>(null);
  const [centrality, setCentrality] = useState<CentralityReport | null>(null);
  const [communities, setCommunities] = useState<CommunityReport | null>(null);
  const [bridges, setBridges] = useState<BridgesReport | null>(null);
  const [motifs, setMotifs] = useState<MotifsReport | null>(null);
  const [cycles, setCycles] = useState<CyclesReport | null>(null);
  const [motifBusy, setMotifBusy] = useState(false);
  const [selectedMotif, setSelectedMotif] = useState<MotifHighlightItem | null>(null);
  const [communityFilter, setCommunityFilter] = useState<number | null>(null);
  const [selectedEdgeId, setSelectedEdgeId] = useState<string | null>(null);
  const [hoverNodeId, setHoverNodeId] = useState<string | null>(null);
  const [pinnedPositions, setPinnedPositions] = useState<Map<string, LayoutPoint>>(new Map());
  const [fitToken, setFitToken] = useState(0);
  const [resetToken, setResetToken] = useState(0);
  const [zoomInToken, setZoomInToken] = useState(0);
  const [zoomOutToken, setZoomOutToken] = useState(0);
  const [viewport, setViewport] = useState({ zoom: 1, nodeCount: 0, edgeCount: 0 });
  const [egoAnchorId, setEgoAnchorId] = useState<string | null>(null);
  const [egoFrom, setEgoFrom] = useState("");
  const [egoTo, setEgoTo] = useState("");
  const [egoDepth, setEgoDepth] = useState(2);
  const [egoReport, setEgoReport] = useState<EgoDiffReport | null>(null);
  const [egoBusy, setEgoBusy] = useState(false);
  const [egoError, setEgoError] = useState<string | null>(null);
  const [egoActive, setEgoActive] = useState(false);
  const [predictReport, setPredictReport] = useState<LinkPredictionReport | null>(null);
  const [predictBusy, setPredictBusy] = useState(false);
  const [predictError, setPredictError] = useState<string | null>(null);
  const [selectedSuggestedKey, setSelectedSuggestedKey] = useState<string | null>(null);
  const [timeTravelEnabled, setTimeTravelEnabled] = useState(false);
  const [timeTravelPanel, setTimeTravelPanel] = useState<TimeTravelPanelMode>("as-of");
  const [temporalAxis, setTemporalAxis] = useState<"valid" | "known">("valid");
  const [scrubIndex, setScrubIndex] = useState(0);
  const [asOfStamp, setAsOfStamp] = useState("");
  const [diffFrom, setDiffFrom] = useState("");
  const [diffTo, setDiffTo] = useState("");
  const [asOfSnapshot, setAsOfSnapshot] = useState<GraphAsOfView | null>(null);
  const [temporalDiff, setTemporalDiff] = useState<GraphTemporalDiffView | null>(null);
  const [temporalBusy, setTemporalBusy] = useState(false);
  const [temporalError, setTemporalError] = useState<string | null>(null);

  const timelineAnchors = useMemo(
    () =>
      extractTimelineAnchors({
        entities,
        relationships,
        events,
      }),
    [entities, events, relationships],
  );

  const workbenchMode: TemporalWorkbenchMode = !timeTravelEnabled
    ? "live"
    : timeTravelPanel === "diff"
      ? "diff"
      : "as-of";

  useEffect(() => {
    if (timelineAnchors.length === 0) {
      return;
    }
    const last = timelineAnchors.length - 1;
    setScrubIndex((value) => Math.min(value, last));
    if (!asOfStamp) {
      setAsOfStamp(timelineAnchors[last] ?? "");
    }
    if (!diffFrom) {
      setDiffFrom(timelineAnchors[0] ?? "");
    }
    if (!diffTo) {
      setDiffTo(timelineAnchors[last] ?? "");
    }
  }, [asOfStamp, diffFrom, diffTo, timelineAnchors]);

  useEffect(() => {
    if (!timeTravelEnabled || timeTravelPanel !== "as-of") {
      return;
    }
    const stamp = asOfStamp.trim();
    if (!stamp) {
      setAsOfSnapshot(null);
      return;
    }
    const controller = new AbortController();
    let cancelled = false;
    setTemporalBusy(true);
    setTemporalError(null);
    const knownAt = temporalAxis === "known" ? stamp : undefined;
    const validAt = stamp;
    void client
      .graphAsOf(caseId, {
        validAt,
        knownAt,
        signal: controller.signal,
      })
      .then((snapshot) => {
        if (!cancelled) {
          setAsOfSnapshot(snapshot);
          setFitToken((value) => value + 1);
        }
      })
      .catch((err: unknown) => {
        if (cancelled || controller.signal.aborted) {
          return;
        }
        setAsOfSnapshot(null);
        setTemporalError(err instanceof Error ? err.message : "As-of snapshot failed");
      })
      .finally(() => {
        if (!cancelled) {
          setTemporalBusy(false);
        }
      });
    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [asOfStamp, caseId, client, temporalAxis, timeTravelEnabled, timeTravelPanel]);

  useEffect(() => {
    if (!timeTravelEnabled || timeTravelPanel !== "diff") {
      return;
    }
    const from = diffFrom.trim();
    const to = diffTo.trim();
    if (!from || !to) {
      setTemporalDiff(null);
      return;
    }
    const controller = new AbortController();
    let cancelled = false;
    setTemporalBusy(true);
    setTemporalError(null);
    const axis: TemporalAxisQuery = temporalAxis === "known" ? "known" : "valid";
    void client
      .graphDiff(caseId, from, to, {
        axis,
        signal: controller.signal,
      })
      .then((report) => {
        if (!cancelled) {
          setTemporalDiff(report);
          setFitToken((value) => value + 1);
        }
      })
      .catch((err: unknown) => {
        if (cancelled || controller.signal.aborted) {
          return;
        }
        setTemporalDiff(null);
        setTemporalError(err instanceof Error ? err.message : "As-of diff failed");
      })
      .finally(() => {
        if (!cancelled) {
          setTemporalBusy(false);
        }
      });
    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [caseId, client, diffFrom, diffTo, temporalAxis, timeTravelEnabled, timeTravelPanel]);

  const temporalMerge = useMemo(
    () =>
      mergeTemporalGraph({
        mode: workbenchMode,
        liveEntities: entities,
        liveRelationships: relationships,
        asOf: asOfSnapshot,
        diff: temporalDiff,
      }),
    [asOfSnapshot, entities, relationships, temporalDiff, workbenchMode],
  );

  const resetTimeTravelToLive = useCallback(() => {
    setTimeTravelEnabled(false);
    setAsOfSnapshot(null);
    setTemporalDiff(null);
    setTemporalError(null);
    setFitToken((value) => value + 1);
  }, []);

  const entityById = useMemo(() => {
    const map = new Map<string, Entity>();
    for (const entity of entities) {
      map.set(entity.id, entity);
    }
    return map;
  }, [entities]);

  const seedRef = useCallback(
    (entityId: string | null): string | null => {
      if (!entityId) {
        return null;
      }
      const entity = entityById.get(entityId);
      return entity ? `E-${entity.seq}` : entityId;
    },
    [entityById],
  );

  const communityMap = useMemo(() => communityMembership(communities), [communities]);
  const centralityMap = useMemo(() => centralityRankMap(centrality), [centrality]);
  const pagerankById = useMemo(() => {
    const map = new Map<string, number>();
    for (const [id, row] of centralityMap) {
      map.set(id, row.pagerank);
    }
    return map;
  }, [centralityMap]);
  const maxPagerank = useMemo(() => {
    let max = 0;
    for (const value of pagerankById.values()) {
      max = Math.max(max, value);
    }
    return max;
  }, [pagerankById]);

  const bridgeSets = useMemo(() => bridgeHighlight(bridges), [bridges]);

  const lensSnapshot = useMemo(
    () =>
      captureGraphLens({
        layoutMode: layoutKind,
        searchQuery: lensSearch,
        kindFilters: lensKinds,
        provenanceFilters: lensProvenances,
        tlpCeiling: lensCeiling,
        asOf: timeTravelEnabled && timeTravelPanel === "as-of" ? asOfStamp || asOf : asOf || null,
        diffFrom: timeTravelEnabled && timeTravelPanel === "diff" ? diffFrom : null,
        diffTo: timeTravelEnabled && timeTravelPanel === "diff" ? diffTo : null,
        selectedEntityIds: selectedEntityId ? [selectedEntityId] : [],
        focusedEntityId: focusMode ? anchorId ?? selectedEntityId : selectedEntityId,
        showLegend,
        showBanner,
      }),
    [
      anchorId,
      asOf,
      asOfStamp,
      diffFrom,
      diffTo,
      focusMode,
      layoutKind,
      lensCeiling,
      lensKinds,
      lensProvenances,
      lensSearch,
      selectedEntityId,
      showBanner,
      showLegend,
      timeTravelEnabled,
      timeTravelPanel,
    ],
  );

  const lensFilteredIds = useMemo(() => {
    const filtered = filterEntitiesByLens(entities, lensSnapshot, kindOf);
    return new Set(filtered.map((entity) => entity.id));
  }, [entities, lensSnapshot]);

  const availableKinds = useMemo(() => {
    const kinds = new Set<string>();
    for (const entity of entities) {
      kinds.add(kindOf(entity).toLowerCase());
    }
    return [...kinds].sort();
  }, [entities]);

  const availablePredicates = useMemo(() => {
    const predicates = new Set<string>();
    for (const relationship of relationships) {
      predicates.add(relationship.kind);
    }
    return [...predicates].sort();
  }, [relationships]);

  const handleLayoutSnapshot = useCallback(
    (info: {
      positions: Map<string, LayoutPoint>;
      pan: { x: number; y: number };
      zoom: number;
      width: number;
      height: number;
    }) => {
      setLayoutSnapshot(info);
    },
    [],
  );

  const applyLensSnapshot = useCallback(
    (snapshot: GraphLensSnapshot, name: string) => {
      if (
        snapshot.layoutMode === "force" ||
        snapshot.layoutMode === "radial" ||
        snapshot.layoutMode === "hierarchy" ||
        snapshot.layoutMode === "community"
      ) {
        setLayoutKind(snapshot.layoutMode);
      }
      setLensSearch(snapshot.searchQuery);
      setLensKinds(snapshot.kindFilters);
      setLensProvenances(snapshot.provenanceFilters);
      setLensCeiling(snapshot.tlpCeiling);
      setShowLegend(snapshot.showLegend);
      setShowBanner(snapshot.showBanner);
      setActiveLensName(name);
      if (snapshot.asOf) {
        setTimeTravelEnabled(true);
        setTimeTravelPanel("as-of");
        setAsOfStamp(snapshot.asOf);
        setAsOf(snapshot.asOf);
      }
      if (snapshot.diffFrom || snapshot.diffTo) {
        setTimeTravelEnabled(true);
        setTimeTravelPanel("diff");
        setDiffFrom(snapshot.diffFrom ?? "");
        setDiffTo(snapshot.diffTo ?? "");
      }
      const focusId = snapshot.focusedEntityId ?? snapshot.selectedEntityIds[0] ?? null;
      if (focusId) {
        onSelectEntity(focusId);
        if (snapshot.focusedEntityId) {
          setAnchorId(snapshot.focusedEntityId);
          setFocusMode(true);
        }
      }
    },
    [onSelectEntity],
  );

  const canvasNodes: CanvasNode[] = useMemo(() => {
    const passesLens = (entityId: string): boolean => lensFilteredIds.has(entityId);
    if (timeTravelEnabled) {
      return temporalMerge.nodes
        .filter((node) => {
          if (!passesLens(node.entity.id)) {
            return false;
          }
          if (communityFilter === null) {
            return true;
          }
          return communityMap.get(node.entity.id) === communityFilter;
        })
        .map((node) => ({
          entity: node.entity,
          communityId: communityMap.get(node.entity.id) ?? null,
          temporalStatus: node.status,
        }));
    }
    if (focusMode && neighborhood) {
      const next: CanvasNode[] = [];
      for (const node of neighborhood.nodes) {
        const entity = entityById.get(node.id);
        if (!entity) {
          continue;
        }
        if (!passesLens(entity.id)) {
          continue;
        }
        if (
          communityFilter !== null &&
          communityMap.get(entity.id) !== communityFilter
        ) {
          continue;
        }
        next.push({
          entity,
          hop: node.hop,
          communityId: communityMap.get(entity.id) ?? null,
        });
      }
      return next;
    }
    return entities
      .filter((entity) => {
        if (!passesLens(entity.id)) {
          return false;
        }
        if (communityFilter === null) {
          return true;
        }
        return communityMap.get(entity.id) === communityFilter;
      })
      .map((entity) => ({
        entity,
        communityId: communityMap.get(entity.id) ?? null,
      }));
  }, [
    communityFilter,
    communityMap,
    entities,
    entityById,
    focusMode,
    lensFilteredIds,
    neighborhood,
    temporalMerge.nodes,
    timeTravelEnabled,
  ]);

  const canvasEdges: CanvasEdge[] = useMemo(() => {
    const nodeIds = new Set(canvasNodes.map((node) => node.entity.id));
    if (timeTravelEnabled) {
      return temporalMerge.edges
        .filter((edge) => nodeIds.has(edge.relationship.from_id) && nodeIds.has(edge.relationship.to_id))
        .filter(
          (edge) =>
            !predicateFilter.trim() || edge.relationship.kind === predicateFilter.trim(),
        )
        .map((edge) => ({
          relationship: edge.relationship,
          temporalStatus: edge.status,
        }));
    }
    if (focusMode && neighborhood) {
      const edgeIds = new Set(neighborhood.edges.map((edge) => edge.id));
      return relationships
        .filter((rel) => edgeIds.has(rel.id))
        .filter((rel) => nodeIds.has(rel.from_id) && nodeIds.has(rel.to_id))
        .filter((rel) => !predicateFilter.trim() || rel.kind === predicateFilter.trim())
        .map((relationship) => ({ relationship }));
    }
    return relationships
      .filter((rel) => nodeIds.has(rel.from_id) && nodeIds.has(rel.to_id))
      .filter((rel) => !predicateFilter.trim() || rel.kind === predicateFilter.trim())
      .map((relationship) => ({ relationship }));
  }, [
    canvasNodes,
    focusMode,
    neighborhood,
    predicateFilter,
    relationships,
    temporalMerge.edges,
    timeTravelEnabled,
  ]);

  const selectedSuggestedLead = useMemo((): PredictedLink | null => {
    if (!selectedSuggestedKey || !predictReport) {
      return null;
    }
    return (
      predictReport.predictions.find(
        (lead) => `${lead.from_id}:${lead.to_id}` === selectedSuggestedKey,
      ) ?? null
    );
  }, [predictReport, selectedSuggestedKey]);

  const [oqlHighlightIds, setOqlHighlightIds] = useState<string[] | null>(null);

  const highlight = useMemo(() => {
    if (selectedSuggestedLead) {
      return suggestedLinkHighlight(selectedSuggestedLead);
    }
    if (selectedMotif) {
      return motifHighlight(selectedMotif);
    }
    if (pathReport?.paths.length) {
      return pathHighlight(pathReport.paths, 0);
    }
    if (workbenchView?.shortest_path?.found) {
      return {
        nodeIds: new Set(workbenchView.shortest_path.node_ids),
        edgeIds: new Set(workbenchView.shortest_path.edge_ids),
      };
    }
    if (oqlHighlightIds && oqlHighlightIds.length > 0) {
      return oqlMatchHighlight(oqlHighlightIds);
    }
    return emptyHighlight();
  }, [oqlHighlightIds, pathReport, selectedMotif, selectedSuggestedLead, workbenchView]);

  const suggestedCanvasEdges = useMemo(() => {
    if (!overlays.suggestedLinks || !predictReport) {
      return [];
    }
    const visible = new Set(canvasNodes.map((node) => node.entity.id));
    return predictReport.predictions
      .filter((lead) => visible.has(lead.from_id) && visible.has(lead.to_id))
      .map((lead) => {
        const key = `${lead.from_id}:${lead.to_id}`;
        return {
          key,
          fromId: lead.from_id,
          toId: lead.to_id,
          active: selectedSuggestedKey === key,
        };
      });
  }, [canvasNodes, overlays.suggestedLinks, predictReport, selectedSuggestedKey]);

  const presentationExport = useMemo(() => {
    const layout = computeLayout({
      kind: layoutKind,
      nodes: canvasNodes.map((node) => ({
        id: node.entity.id,
        kind: kindOf(node.entity),
        communityId: node.communityId ?? undefined,
      })),
      edges: canvasEdges.map((edge) => ({
        id: edge.relationship.id,
        from: edge.relationship.from_id,
        to: edge.relationship.to_id,
      })),
      anchorId: anchorId ?? selectedEntityId,
      width: 960,
      height: 640,
      iterations: 40,
    });
    const positions = new Map(layout.positions);
    for (const [id, point] of pinnedPositions) {
      positions.set(id, point);
    }
    const nodes = buildPresentationNodes(
      canvasNodes.map((node) => node.entity),
      positions,
      kindOf,
      entityDisplay,
    );
    const visible = new Set(nodes.map((node) => node.id));
    const edges = buildPresentationEdges(
      canvasEdges.map((edge) => edge.relationship),
      visible,
    );
    return { nodes, edges };
  }, [
    anchorId,
    canvasEdges,
    canvasNodes,
    layoutKind,
    pinnedPositions,
    selectedEntityId,
  ]);

  const runSearchAround = useCallback(
    async (entityId: string | null) => {
      const seed = seedRef(entityId);
      if (!seed || !entityId) {
        setSearchError("Pick an anchor entity");
        return;
      }
      setSearchBusy(true);
      setSearchError(null);
      try {
        const view = await client.searchAround(caseId, seed, hops, {
          asOf: asOf.trim() || undefined,
        });
        setNeighborhood(view);
        setFocusMode(true);
        setAnchorId(entityId);
        setLayoutKind("radial");
        setFitToken((value) => value + 1);
      } catch (err) {
        setSearchError(err instanceof Error ? err.message : "Search Around failed");
      } finally {
        setSearchBusy(false);
      }
    },
    [asOf, caseId, client, hops, seedRef],
  );

  const runPath = useCallback(async () => {
    const from = seedRef(pathSourceId);
    const to = seedRef(pathTargetId);
    if (!from || !to) {
      setPathError("Set path source and target");
      return;
    }
    setPathBusy(true);
    setPathError(null);
    setSelectedMotif(null);
    try {
      const report = await client.graphPath(caseId, from, to, {
        asOf: asOf.trim() || undefined,
      });
      setPathReport(report);
      if (report.paths.length === 0) {
        setPathError("No path — entities are disconnected within max hops");
      }
      setFitToken((value) => value + 1);
    } catch (err) {
      setPathReport(null);
      setPathError(err instanceof Error ? err.message : "Path query failed");
    } finally {
      setPathBusy(false);
    }
  }, [asOf, caseId, client, pathSourceId, pathTargetId, seedRef]);

  const runEgoDiff = useCallback(
    async (anchorOverride?: string | null) => {
      const anchor = anchorOverride ?? egoAnchorId ?? selectedEntityId;
      const seed = seedRef(anchor);
      if (!seed || !egoFrom.trim() || !egoTo.trim()) {
        setEgoError("Anchor, from, and to timestamps are required");
        return;
      }
      setEgoAnchorId(anchor);
      setEgoBusy(true);
      setEgoError(null);
      try {
        const report = await client.graphEgoDiff(caseId, seed, egoFrom.trim(), egoTo.trim(), {
          depth: egoDepth,
        });
        setEgoReport(report);
        setEgoActive(true);
        setRailTab("ego");
        setFitToken((value) => value + 1);
      } catch (err) {
        setEgoReport(null);
        setEgoError(err instanceof Error ? err.message : "Ego diff failed");
      } finally {
        setEgoBusy(false);
      }
    },
    [caseId, client, egoAnchorId, egoDepth, egoFrom, egoTo, seedRef, selectedEntityId],
  );

  useEffect(() => {
    if (typeof client.graphWorkbench !== "function") {
      return;
    }
    const controller = new AbortController();
    let cancelled = false;
    const seed = seedRef(anchorId ?? selectedEntityId);
    void client
      .graphWorkbench(caseId, {
        maxMarking: lensCeiling ?? undefined,
        asOf: asOf.trim() || undefined,
        axis: temporalAxisLive,
        seed: focusMode && seed ? seed : undefined,
        hops: focusMode ? hops : undefined,
        entityKinds: lensKinds,
        predicates: predicateFilter.trim() ? [predicateFilter.trim()] : undefined,
        provenance: lensProvenances,
        pathFrom: seedRef(pathSourceId) ?? undefined,
        pathTo: seedRef(pathTargetId) ?? undefined,
        signal: controller.signal,
      })
      .then((view) => {
        if (!cancelled) {
          setWorkbenchView(view);
        }
      })
      .catch(() => {
        if (!cancelled) {
          setWorkbenchView(null);
        }
      });
    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [
    anchorId,
    asOf,
    caseId,
    client,
    focusMode,
    hops,
    lensCeiling,
    lensKinds,
    lensProvenances,
    pathSourceId,
    pathTargetId,
    predicateFilter,
    seedRef,
    selectedEntityId,
    temporalAxisLive,
  ]);

  useEffect(() => {
    if (!overlays.centrality) {
      return;
    }
    if (workbenchView) {
      setCentrality(workbenchCentrality(workbenchView));
      return;
    }
    let cancelled = false;
    void client
      .graphCentrality(caseId, { top: 50 })
      .then((report) => {
        if (!cancelled) {
          setCentrality(report);
        }
      })
      .catch(() => {
        if (!cancelled) {
          setCentrality(null);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [caseId, client, overlays.centrality, workbenchView]);

  useEffect(() => {
    if (!overlays.communities) {
      setLayoutKind((current) =>
        current === "community" ? layoutBeforeCommunities.current : current,
      );
      return;
    }
    let cancelled = false;
    if (layoutKind !== "community") {
      layoutBeforeCommunities.current = layoutKind;
    }
    if (workbenchView) {
      setCommunities(workbenchCommunities(workbenchView));
      setLayoutKind("community");
      setFitToken((value) => value + 1);
      return;
    }
    void client
      .graphCommunities(caseId, { minSize: 1 })
      .then((report) => {
        if (!cancelled) {
          setCommunities(report);
          setLayoutKind("community");
          setFitToken((value) => value + 1);
        }
      })
      .catch(() => {
        if (!cancelled) {
          setCommunities(null);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [caseId, client, layoutKind, overlays.communities, workbenchView]);

  useEffect(() => {
    if (!overlays.bridges) {
      return;
    }
    let cancelled = false;
    if (workbenchView) {
      setBridges(workbenchBridges(workbenchView));
      return;
    }
    void client
      .graphBridges(caseId)
      .then((report) => {
        if (!cancelled) {
          setBridges(report);
        }
      })
      .catch(() => {
        if (!cancelled) {
          setBridges(null);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [caseId, client, overlays.bridges, workbenchView]);

  useEffect(() => {
    if (!overlays.motifs) {
      return;
    }
    let cancelled = false;
    setMotifBusy(true);
    void Promise.all([client.graphMotifs(caseId, { limit: 25 }), client.graphCycles(caseId, { limit: 25 })])
      .then(([motifReport, cycleReport]) => {
        if (!cancelled) {
          setMotifs(motifReport);
          setCycles(cycleReport);
          setRailTab("motifs");
        }
      })
      .catch(() => {
        if (!cancelled) {
          setMotifs(null);
          setCycles(null);
        }
      })
      .finally(() => {
        if (!cancelled) {
          setMotifBusy(false);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [caseId, client, overlays.motifs]);

  useEffect(() => {
    if (!overlays.suggestedLinks) {
      setPredictReport(null);
      setPredictError(null);
      setSelectedSuggestedKey(null);
      return;
    }
    let cancelled = false;
    setPredictBusy(true);
    setPredictError(null);
    void client
      .graphPredict(caseId, { limit: 20 })
      .then((report) => {
        if (!cancelled) {
          setPredictReport(report);
          setRailTab("suggested");
        }
      })
      .catch((err: unknown) => {
        if (!cancelled) {
          setPredictReport(null);
          setPredictError(err instanceof Error ? err.message : "Link prediction failed");
        }
      })
      .finally(() => {
        if (!cancelled) {
          setPredictBusy(false);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [caseId, client, overlays.suggestedLinks]);

  useEffect(() => {
    if (!searchAroundRequest) {
      return;
    }
    setOqlHighlightIds(null);
    setAnchorId(searchAroundRequest.entityId);
    void runSearchAround(searchAroundRequest.entityId);
    onSearchAroundRequestConsumed();
  }, [onSearchAroundRequestConsumed, runSearchAround, searchAroundRequest]);

  useEffect(() => {
    if (!oqlHighlightRequest || oqlHighlightRequest.entityIds.length === 0) {
      return;
    }
    const ids = [...oqlHighlightRequest.entityIds];
    setOqlHighlightIds(ids);
    setFocusMode(false);
    setNeighborhood(null);
    setSelectedMotif(null);
    setPathReport(null);
    const focusId = ids[0];
    if (focusId) {
      onSelectEntity(focusId);
    }
    setFitToken((value) => value + 1);
    onOqlHighlightRequestConsumed?.();
  }, [oqlHighlightRequest, onOqlHighlightRequestConsumed, onSelectEntity]);

  useEffect(() => {
    if (!egoDiffRequest) {
      return;
    }
    setEgoAnchorId(egoDiffRequest.entityId);
    setRailTab("ego");
    onEgoDiffRequestConsumed();
  }, [egoDiffRequest, onEgoDiffRequestConsumed]);

  useEffect(() => {
    if (!externalOverlayToggle) {
      return;
    }
    setOverlays((flags) => toggleOverlay(flags, externalOverlayToggle));
    if (externalOverlayToggle === "centrality") {
      setRailTab("centrality");
    }
    if (externalOverlayToggle === "motifs") {
      setRailTab("motifs");
    }
    onExternalOverlayToggleConsumed();
  }, [externalOverlayToggle, onExternalOverlayToggleConsumed]);

  useEffect(() => {
    if (fitRequestToken > 0) {
      setFitToken((value) => value + 1);
    }
  }, [fitRequestToken]);

  useEffect(() => {
    if (!selectedEntityId) {
      return;
    }
    setInspectedNodeId(selectedEntityId);
    if (!compact) {
      setInspectorOpen(true);
    }
  }, [compact, selectedEntityId]);

  const pinnedIds = useMemo(() => new Set(pinnedPositions.keys()), [pinnedPositions]);
  const egoSummary = egoDiffSummary(egoReport);
  const pathChain = pathReport ? predicateChain(pathReport.paths, 0) : null;

  return (
    <div className="flex h-full min-h-0" data-testid="graph-workbench">
      <div className="flex min-w-0 flex-1 flex-col">
        <div
          className="flex flex-wrap items-center gap-2 border-b px-3 py-2"
          style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
        >
          <ToolbarButton
            label="Zoom in"
            onClick={() => setFitToken((value) => value + 1)}
            testId="graph-fit"
          >
            <Maximize2 size={13} />
            Fit
          </ToolbarButton>
          <ToolbarButton
            label="Fit to selection"
            onClick={() => setFitSelectionToken((value) => value + 1)}
            testId="graph-fit-selection"
          >
            <Maximize2 size={13} />
            Fit selection
          </ToolbarButton>
          <ToolbarButton
            label={
              selectedEntityId && pinnedPositions.has(selectedEntityId)
                ? "Unpin selected node"
                : "Pin selected node"
            }
            onClick={() => {
              if (!selectedEntityId) {
                return;
              }
              if (pinnedPositions.has(selectedEntityId)) {
                setPinnedPositions((prev) => {
                  const next = new Map(prev);
                  next.delete(selectedEntityId);
                  return next;
                });
                return;
              }
              const point = layoutSnapshot?.positions.get(selectedEntityId);
              if (!point) {
                return;
              }
              setPinnedPositions((prev) => {
                const next = new Map(prev);
                next.set(selectedEntityId, point);
                return next;
              });
            }}
            testId="graph-pin-selected"
          >
            {selectedEntityId && pinnedPositions.has(selectedEntityId) ? "Unpin" : "Pin"}
          </ToolbarButton>
          <ToolbarButton
            label="Reset viewport"
            onClick={() => {
              setResetToken((value) => value + 1);
              setPinnedPositions(new Map());
            }}
            testId="graph-reset"
          >
            <RefreshCw size={13} />
            Reset
          </ToolbarButton>
          <ToolbarButton
            label="Zoom in"
            onClick={() => setZoomInToken((value) => value + 1)}
            testId="graph-zoom-in"
          >
            <Plus size={13} />
          </ToolbarButton>
          <ToolbarButton
            label="Zoom out"
            onClick={() => setZoomOutToken((value) => value + 1)}
            testId="graph-zoom-out"
          >
            <Minus size={13} />
          </ToolbarButton>

          <div className="mx-1 h-4 w-px" style={{ background: "var(--border)" }} />

          <label className="flex items-center gap-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
            Layout
            <select
              className="rounded-[3px] border bg-transparent px-1.5 py-1 text-[11px]"
              style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
              value={layoutKind}
              onChange={(event) => setLayoutKind(event.target.value as LayoutKind)}
              data-testid="graph-layout-select"
            >
              <option value="force">Force</option>
              <option value="radial">Radial / Search Around</option>
              <option value="hierarchy">Hierarchy</option>
              <option value="community">Community cluster</option>
            </select>
          </label>

          {(onAddEntity || onAddRelationship) && (
            <>
              <div className="mx-1 h-4 w-px" style={{ background: "var(--border)" }} />
              {onAddEntity && (
                <ToolbarButton label="Add entity" onClick={onAddEntity} testId="graph-add-entity">
                  <Plus size={13} />
                  Entity
                </ToolbarButton>
              )}
              {onAddRelationship && (
                <ToolbarButton
                  label="Link relationship"
                  onClick={onAddRelationship}
                  testId="graph-add-relationship"
                >
                  <Plus size={13} />
                  Link
                </ToolbarButton>
              )}
            </>
          )}

          <div className="mx-1 h-4 w-px" style={{ background: "var(--border)" }} />

          <button
            type="button"
            className="inline-flex items-center gap-1 rounded-[3px] border px-2 py-1 text-[11px]"
            style={{
              borderColor: timeTravelEnabled ? "var(--accent)" : "var(--border)",
              background: timeTravelEnabled ? "var(--accent-soft)" : "var(--bg-2)",
              color: timeTravelEnabled ? "var(--text)" : "var(--text-muted)",
            }}
            onClick={() => {
              if (timeTravelEnabled) {
                resetTimeTravelToLive();
              } else {
                setTimeTravelEnabled(true);
              }
            }}
            data-testid="time-travel-toggle"
            aria-pressed={timeTravelEnabled}
          >
            <Clock3 size={13} />
            Time Travel
          </button>

          {(
            [
              ["centrality", "Centrality"],
              ["communities", "Communities"],
              ["bridges", "Bridges"],
              ["motifs", "Motifs"],
              ["suggestedLinks", "Suggested Links"],
            ] as const
          ).map(([key, label]) => (
            <button
              key={key}
              type="button"
              className="rounded-[3px] border px-2 py-1 text-[11px]"
              style={{
                borderColor: overlays[key] ? "var(--accent)" : "var(--border)",
                background: overlays[key] ? "var(--accent-soft)" : "var(--bg-2)",
                color: overlays[key] ? "var(--text)" : "var(--text-muted)",
              }}
              onClick={() => {
                setOverlays((flags) => toggleOverlay(flags, key));
                if (key === "suggestedLinks" && !overlays.suggestedLinks) {
                  setRailTab("suggested");
                }
              }}
              aria-pressed={overlays[key]}
              data-testid={`overlay-${key === "suggestedLinks" ? "suggested-links" : key}`}
            >
              {label}
            </button>
          ))}

          <div className="mx-1 h-4 w-px" style={{ background: "var(--border)" }} />

          <PinnedLensesPopover
            client={client}
            caseId={caseId}
            snapshot={lensSnapshot}
            open={lensesOpen}
            onOpenChange={(next) => {
              setLensesOpen(next);
              if (next) {
                setExportOpen(false);
              }
            }}
            onApply={applyLensSnapshot}
          />
          <GraphExportPopover
            caseName={caseName}
            caseMarking={caseMarking}
            lensCaption={formatLensCaption(lensSnapshot)}
            nodes={presentationExport.nodes}
            edges={presentationExport.edges}
            open={exportOpen}
            onOpenChange={(next) => {
              setExportOpen(next);
              if (next) {
                setLensesOpen(false);
              }
            }}
          />

          <div className="ml-auto flex items-center gap-3 mono text-[10px]" style={{ color: "var(--text-faint)" }}>
            {activeLensName && (
              <span data-testid="graph-active-lens" style={{ color: "var(--accent)" }}>
                Lens: {activeLensName}
              </span>
            )}
            <span data-testid="graph-zoom-readout">{viewport.zoom.toFixed(2)}×</span>
            <span data-testid="graph-count-readout">
              {canvasNodes.length}n / {canvasEdges.length}e
            </span>
          </div>
        </div>

        <div
          className="flex flex-wrap items-center gap-2 border-b px-3 py-1.5"
          style={{ borderColor: "var(--border)", background: "var(--bg-0)" }}
          data-testid="graph-lens-filters"
        >
          <input
            value={lensSearch}
            onChange={(event) => {
              setLensSearch(event.target.value);
              setActiveLensName(null);
            }}
            placeholder="Search labels…"
            className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", width: 140 }}
            data-testid="graph-lens-search"
          />
          <select
            className="rounded-[3px] border bg-transparent px-1.5 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
            value=""
            onChange={(event) => {
              const kind = event.target.value;
              if (!kind) {
                return;
              }
              setLensKinds((current) =>
                current.includes(kind)
                  ? current.filter((item) => item !== kind)
                  : [...current, kind].sort(),
              );
              setActiveLensName(null);
            }}
            data-testid="graph-lens-kind-add"
          >
            <option value="">Kind filter…</option>
            {availableKinds.map((kind) => (
              <option key={kind} value={kind}>
                {kind}
              </option>
            ))}
          </select>
          {lensKinds.map((kind) => (
            <button
              key={kind}
              type="button"
              className="rounded-[2px] border px-1.5 py-0.5 text-[10px] mono"
              style={{ borderColor: "var(--accent)", color: "var(--accent)" }}
              onClick={() => {
                setLensKinds((current) => current.filter((item) => item !== kind));
                setActiveLensName(null);
              }}
              data-testid={`graph-lens-kind-${kind}`}
            >
              {kind} ×
            </button>
          ))}
          {LENS_PROVENANCE.map((code) => {
            const active = lensProvenances.includes(code);
            return (
              <button
                key={code}
                type="button"
                className="rounded-[2px] border px-1.5 py-0.5 text-[10px] mono"
                style={{
                  borderColor: active ? "var(--accent)" : "var(--border)",
                  color: active ? "var(--accent)" : "var(--text-muted)",
                }}
                onClick={() => {
                  setLensProvenances((current) =>
                    active
                      ? current.filter((item) => item !== code)
                      : [...current, code].sort() as ProvenanceBadgeCode[],
                  );
                  setActiveLensName(null);
                }}
                data-testid={`graph-lens-prov-${code}`}
              >
                {code}
              </button>
            );
          })}
          <select
            className="rounded-[3px] border bg-transparent px-1.5 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
            value={lensCeiling ?? ""}
            onChange={(event) => {
              const value = event.target.value;
              setLensCeiling(value ? (value as Marking) : null);
              setActiveLensName(null);
            }}
            data-testid="graph-lens-ceiling"
          >
            <option value="">TLP ceiling…</option>
            {LENS_MARKINGS.map((marking) => (
              <option key={marking} value={marking}>
                {marking}
              </option>
            ))}
          </select>
          <label className="flex items-center gap-1 text-[10px]" style={{ color: "var(--text-muted)" }}>
            <input
              type="checkbox"
              checked={showBanner}
              onChange={() => {
                setShowBanner((value) => !value);
                setActiveLensName(null);
              }}
              data-testid="graph-lens-banner"
            />
            Banner
          </label>
          <label className="flex items-center gap-1 text-[10px]" style={{ color: "var(--text-muted)" }}>
            <input
              type="checkbox"
              checked={showLegend}
              onChange={() => {
                setShowLegend((value) => !value);
                setActiveLensName(null);
              }}
              data-testid="graph-lens-legend"
            />
            Legend
          </label>
        </div>

        <div
          className="flex flex-wrap items-center gap-2 border-b px-3 py-1.5"
          style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
          data-testid="graph-search-around-toolbar"
        >
          <span className="text-[10px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
            Search Around
          </span>
          <select
            className="rounded-[3px] border bg-transparent px-1.5 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
            value={anchorId ?? selectedEntityId ?? ""}
            onChange={(event) => {
              const id = event.target.value || null;
              setAnchorId(id);
              if (id) {
                onSelectEntity(id);
              }
            }}
            data-testid="graph-toolbar-seed"
          >
            <option value="">Seed…</option>
            {entities.map((entity) => (
              <option key={entity.id} value={entity.id}>
                E-{entity.seq} · {entityDisplay(entity)}
              </option>
            ))}
          </select>
          <select
            className="rounded-[3px] border bg-transparent px-1.5 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
            value={hops}
            onChange={(event) => setHops(Number(event.target.value))}
            data-testid="graph-toolbar-hops"
          >
            <option value={1}>1 hop</option>
            <option value={2}>2 hops</option>
            <option value={3}>3 hops</option>
          </select>
          <select
            className="rounded-[3px] border bg-transparent px-1.5 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
            value={predicateFilter}
            onChange={(event) => setPredicateFilter(event.target.value)}
            data-testid="graph-predicate-filter"
          >
            <option value="">Predicate…</option>
            {availablePredicates.map((predicate) => (
              <option key={predicate} value={predicate}>
                {predicate}
              </option>
            ))}
          </select>
          <select
            className="rounded-[3px] border bg-transparent px-1.5 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
            value={temporalAxisLive}
            onChange={(event) =>
              setTemporalAxisLive(event.target.value === "recorded" ? "recorded" : "valid")
            }
            data-testid="graph-temporal-axis"
          >
            <option value="valid">Valid time</option>
            <option value="recorded">Recorded time</option>
          </select>
          <input
            className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px] mono"
            style={{ borderColor: "var(--border)", background: "var(--bg-2)", width: 168 }}
            value={asOf}
            onChange={(event) => setAsOf(event.target.value)}
            placeholder="as_of ISO"
            data-testid="graph-toolbar-asof"
          />
          <button
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--accent)", background: "var(--accent-soft)" }}
            onClick={() => void runSearchAround(anchorId ?? selectedEntityId)}
            data-testid="graph-toolbar-search-around"
          >
            Expand
          </button>
          <button
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
            onClick={() => void runSearchAround(selectedEntityId)}
            data-testid="graph-expand-selected"
          >
            Expand selected
          </button>
          <button
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
            onClick={() => {
              setFocusMode(false);
              setNeighborhood(null);
              setPredicateFilter("");
              setLayoutKind("force");
            }}
            data-testid="graph-toolbar-reset"
          >
            Reset
          </button>
          <button
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
            onClick={() =>
              downloadText(
                "graph-subgraph.json",
                subgraphToJson(
                  canvasNodes.map((node) => node.entity),
                  canvasEdges.map((edge) => edge.relationship),
                ),
                "application/json",
              )
            }
            data-testid="graph-export-json"
          >
            JSON
          </button>
          <button
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
            onClick={() =>
              downloadText(
                "graph-subgraph.csv",
                subgraphToCsv(
                  canvasNodes.map((node) => node.entity),
                  canvasEdges.map((edge) => edge.relationship),
                ),
                "text/csv",
              )
            }
            data-testid="graph-export-csv"
          >
            CSV
          </button>
          <span className="mono text-[10px]" style={{ color: "var(--text-faint)" }} data-testid="graph-tlp-banner">
            TLP {lensCeiling ?? caseMarking}
            {asOf.trim() ? ` · as_of ${asOf.trim()} · ${temporalAxisLive}` : ""}
            {workbenchView ? ` · redacted ${workbenchView.redaction.total_redacted}` : ""}
            {" · passive · zero writeback"}
          </span>
        </div>

        {timeTravelEnabled && (
          <div
            className="border-b px-3 py-2"
            style={{
              borderColor: "var(--border)",
              background:
                "linear-gradient(90deg, color-mix(in srgb, var(--bg-1) 88%, #0b1220), color-mix(in srgb, var(--bg-2) 82%, #132033))",
            }}
            data-testid="time-travel-strip"
          >
            <div className="flex flex-wrap items-center gap-2">
              <span
                className="mono text-[10px] uppercase tracking-[0.16em]"
                style={{ color: "var(--text-faint)" }}
              >
                Temporal
              </span>
              {(
                [
                  ["as-of", "As-Of Snapshot"],
                  ["diff", "As-Of Diff"],
                ] as const
              ).map(([mode, label]) => (
                <button
                  key={mode}
                  type="button"
                  className="rounded-[3px] border px-2 py-1 text-[11px]"
                  style={{
                    borderColor: timeTravelPanel === mode ? "var(--accent)" : "var(--border)",
                    background: timeTravelPanel === mode ? "var(--accent-soft)" : "var(--bg-2)",
                    color: timeTravelPanel === mode ? "var(--text)" : "var(--text-muted)",
                  }}
                  onClick={() => setTimeTravelPanel(mode)}
                  data-testid={`time-travel-mode-${mode}`}
                >
                  {label}
                </button>
              ))}
              <label
                className="flex items-center gap-1 text-[11px]"
                style={{ color: "var(--text-muted)" }}
              >
                Axis
                <select
                  className="rounded-[3px] border bg-transparent px-1.5 py-1 text-[11px]"
                  style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                  value={temporalAxis}
                  onChange={(event) =>
                    setTemporalAxis(event.target.value === "known" ? "known" : "valid")
                  }
                  data-testid="time-travel-axis"
                >
                  <option value="valid">Valid time</option>
                  <option value="known">Known time</option>
                </select>
              </label>
              {timeTravelPanel === "diff" && temporalDiff && (
                <span
                  className="rounded-[3px] border px-2 py-1 mono text-[10px]"
                  style={{
                    borderColor: "var(--border)",
                    background: "var(--bg-2)",
                    color: "var(--text-muted)",
                  }}
                  data-testid="time-travel-delta-pill"
                >
                  {formatTemporalDeltaPill(temporalMerge.summary)}
                </span>
              )}
              <button
                type="button"
                className="ml-auto rounded-[3px] border px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
                onClick={resetTimeTravelToLive}
                data-testid="time-travel-reset"
              >
                Reset to Live
              </button>
            </div>

            {timeTravelPanel === "as-of" && (
              <div className="mt-2 flex flex-wrap items-center gap-3">
                {timelineAnchors.length > 0 && (
                  <label className="flex min-w-[220px] flex-1 items-center gap-2 text-[11px]" style={{ color: "var(--text-muted)" }}>
                    Scrub
                    <input
                      type="range"
                      min={0}
                      max={Math.max(timelineAnchors.length - 1, 0)}
                      value={Math.min(scrubIndex, Math.max(timelineAnchors.length - 1, 0))}
                      onChange={(event) => {
                        const index = Number(event.target.value);
                        setScrubIndex(index);
                        const stamp = timelineAnchors[index];
                        if (stamp) {
                          setAsOfStamp(stamp);
                        }
                      }}
                      className="w-full"
                      data-testid="time-travel-scrubber"
                    />
                  </label>
                )}
                <label className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                  ISO
                  <input
                    className="ml-2 w-[220px] rounded-[3px] border bg-transparent px-2 py-1 text-[11px] mono"
                    style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                    value={asOfStamp}
                    onChange={(event) => setAsOfStamp(event.target.value)}
                    placeholder="2024-06-01T00:00:00Z"
                    data-testid="time-travel-asof-input"
                  />
                </label>
              </div>
            )}

            {timeTravelPanel === "diff" && (
              <div className="mt-2 flex flex-wrap items-center gap-3">
                <label className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                  T1
                  <input
                    className="ml-2 w-[200px] rounded-[3px] border bg-transparent px-2 py-1 text-[11px] mono"
                    style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                    value={diffFrom}
                    onChange={(event) => setDiffFrom(event.target.value)}
                    placeholder="2024-01-01T00:00:00Z"
                    data-testid="time-travel-diff-from"
                  />
                </label>
                <label className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                  T2
                  <input
                    className="ml-2 w-[200px] rounded-[3px] border bg-transparent px-2 py-1 text-[11px] mono"
                    style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                    value={diffTo}
                    onChange={(event) => setDiffTo(event.target.value)}
                    placeholder="2024-12-01T00:00:00Z"
                    data-testid="time-travel-diff-to"
                  />
                </label>
                <div
                  className="flex items-center gap-3 text-[10px]"
                  style={{ color: "var(--text-faint)" }}
                  data-testid="time-travel-legend"
                >
                  <span style={{ color: GRAPH_COLORS.added }}>+ added</span>
                  <span style={{ color: GRAPH_COLORS.removed }}>− removed</span>
                  <span style={{ color: GRAPH_COLORS.retained }}>= unchanged</span>
                </div>
              </div>
            )}

            {(temporalBusy || temporalError) && (
              <div
                className="mt-2 text-[11px]"
                style={{ color: temporalError ? "var(--danger)" : "var(--text-faint)" }}
                data-testid="time-travel-status"
              >
                {temporalBusy ? "Loading temporal graph…" : temporalError}
              </div>
            )}
          </div>
        )}

        {(pathError || searchError) && (
          <div
            className="border-b px-3 py-2 text-[12px]"
            style={{
              borderColor: "var(--border)",
              color: pathReport && pathReport.paths.length === 0 ? "var(--warn)" : "var(--danger)",
              background: "var(--bg-1)",
            }}
            data-testid="graph-banner"
          >
            {pathError || searchError}
          </div>
        )}

        {pathReport && pathReport.paths.length > 0 && pathChain && (
          <div
            className="border-b px-3 py-2 text-[11px]"
            style={{ borderColor: "var(--border)", background: "var(--bg-1)", color: "var(--text-muted)" }}
            data-testid="path-banner"
          >
            <span className="mono" style={{ color: GRAPH_COLORS.path }}>
              PATH {pathReport.paths[0]?.hops ?? 0} hops
            </span>
            <span className="mx-2">·</span>
            <span className="mono">{pathChain}</span>
          </div>
        )}

        {!pathReport && workbenchView?.shortest_path?.found && (
          <div
            className="border-b px-3 py-2 text-[11px]"
            style={{ borderColor: "var(--border)", background: "var(--bg-1)", color: "var(--text-muted)" }}
            data-testid="workbench-path-banner"
          >
            <span className="mono" style={{ color: GRAPH_COLORS.path }}>
              PATH {workbenchView.shortest_path.hops} hops
            </span>
            <span className="mx-2">·</span>
            <span className="mono">{workbenchView.shortest_path.node_ids.join(" → ")}</span>
          </div>
        )}

        <div className="relative min-h-0 flex-1">
          <GraphCanvas
            nodes={canvasNodes}
            edges={canvasEdges}
            suggestedEdges={suggestedCanvasEdges}
            layoutKind={layoutKind}
            anchorId={anchorId}
            selectedNodeId={selectedEntityId}
            selectedEdgeId={selectedEdgeId}
            hoverNodeId={hoverNodeId}
            highlight={highlight}
            showCentrality={overlays.centrality}
            pagerankById={pagerankById}
            maxPagerank={maxPagerank}
            showCommunities={overlays.communities}
            showBridges={overlays.bridges}
            bridgeNodeIds={bridgeSets.nodeIds}
            bridgeEdgeIds={bridgeSets.edgeIds}
            egoDiffActive={egoActive && !timeTravelEnabled}
            nodeEgoRole={(id) => egoDiffNodeRole(id, egoReport)}
            edgeEgoRole={(id) => egoDiffEdgeRole(id, egoReport)}
            temporalActive={timeTravelEnabled && workbenchMode !== "live"}
            pinnedIds={pinnedIds}
            pinnedPositions={pinnedPositions}
            onSelectNode={(id) => {
              onSelectEntity(id);
              setInspectedNodeId(id);
              setInspectorOpen(!compact && Boolean(id));
              if (id) {
                setSelectedEdgeId(null);
              }
            }}
            onSelectEdge={(id) => {
              setSelectedEdgeId(id);
              setInspectorOpen(Boolean(id));
            }}
            onSelectSuggestedEdge={(key) => {
              setSelectedSuggestedKey(key);
              setSelectedMotif(null);
              if (key) {
                setRailTab("suggested");
              }
            }}
            onHoverNode={setHoverNodeId}
            onPinNode={(id, point) => {
              setPinnedPositions((prev) => {
                const next = new Map(prev);
                next.set(id, point);
                return next;
              });
            }}
            onUnpinNode={(id) => {
              setPinnedPositions((prev) => {
                const next = new Map(prev);
                next.delete(id);
                return next;
              });
            }}
            fitToken={fitToken}
            fitSelectionToken={fitSelectionToken}
            resetToken={resetToken}
            zoomInToken={zoomInToken}
            zoomOutToken={zoomOutToken}
            onViewportChange={setViewport}
            onLayoutSnapshot={handleLayoutSnapshot}
          />
          {layoutSnapshot && (
            <GraphMiniMap
              positions={layoutSnapshot.positions}
              pan={layoutSnapshot.pan}
              zoom={layoutSnapshot.zoom}
              width={layoutSnapshot.width}
              height={layoutSnapshot.height}
              selectedNodeId={selectedEntityId}
              onSelectNode={(id) => {
                onSelectEntity(id);
                setInspectedNodeId(id);
                setInspectorOpen(!compact);
              }}
            />
          )}
          {(inspectorOpen ||
            (!compact && Boolean(selectedEntityId)) ||
            Boolean(selectedEdgeId)) && (
            <GraphInspectorDrawer
              client={client}
              caseId={caseId}
              entity={
                (inspectedNodeId ?? selectedEntityId)
                  ? (entityById.get(inspectedNodeId ?? selectedEntityId ?? "") ?? null)
                  : null
              }
              relationship={
                selectedEdgeId
                  ? (relationships.find((item) => item.id === selectedEdgeId) ?? null)
                  : null
              }
              entities={entities}
              admiralty={
                workbenchView?.nodes.find(
                  (node) => node.id === (inspectedNodeId ?? selectedEntityId),
                )?.admiralty ?? null
              }
              marking={
                workbenchView?.nodes.find(
                  (node) => node.id === (inspectedNodeId ?? selectedEntityId),
                )?.marking ?? null
              }
              onClose={() => {
                setInspectorOpen(false);
                setInspectedNodeId(null);
                setSelectedEdgeId(null);
                onSelectEntity(null);
              }}
              onSearchAround={(entityId) => {
                setAnchorId(entityId);
                void runSearchAround(entityId);
              }}
              onOpenObjectExplorer={onOpenObjectExplorer}
              onOpenBiTemporal={() => setTimeTravelEnabled(true)}
              onOpenTimeline={onOpenTimeline}
            />
          )}
        </div>
      </div>

      {compact && (
        <button
          type="button"
          className="h-full w-7 shrink-0 border-l text-[10px] uppercase tracking-wider"
          style={{
            borderColor: "var(--border)",
            background: "var(--bg-1)",
            color: "var(--text-muted)",
            writingMode: "vertical-rl",
          }}
          onClick={() => setRailOpen((open) => !open)}
          data-testid="graph-rail-toggle"
          title={railOpen ? "Hide graph controls" : "Show graph controls"}
        >
          {railOpen ? "Hide" : "Controls"}
        </button>
      )}
      {railOpen && (
      <aside
        className="flex h-full w-[320px] flex-col border-l"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
        data-testid="graph-rail"
      >
        <div className="flex border-b text-[11px]" style={{ borderColor: "var(--border)" }}>
          {(
            [
              ["controls", "Controls"],
              ["centrality", "Rank"],
              ["motifs", "Motifs"],
              ["ego", "Ego Diff"],
              ["suggested", "Suggested"],
            ] as const
          ).map(([id, label]) => (
            <button
              key={id}
              type="button"
              className="flex-1 px-2 py-2"
              style={{
                background: railTab === id ? "var(--bg-2)" : "transparent",
                color: railTab === id ? "var(--text)" : "var(--text-muted)",
                boxShadow: railTab === id ? "inset 0 -2px 0 var(--accent)" : "none",
              }}
              onClick={() => setRailTab(id)}
              data-testid={`rail-tab-${id}`}
            >
              {label}
            </button>
          ))}
        </div>

        <div className="scroll-thin flex-1 overflow-auto p-3">
          {railTab === "controls" && (
            <div className="space-y-4">
              <section>
                <RailHeading icon={<Search size={12} />} title="Search Around" />
                <label className="mt-2 block text-[10px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
                  Anchor
                </label>
                <EntitySelect
                  entities={entities}
                  value={anchorId ?? selectedEntityId}
                  onChange={(id) => {
                    setAnchorId(id);
                    if (id) {
                      onSelectEntity(id);
                    }
                  }}
                  testId="search-around-anchor"
                />
                <div className="mt-2 flex gap-2">
                  <label className="flex-1 text-[10px]" style={{ color: "var(--text-faint)" }}>
                    Hops
                    <select
                      className="mt-1 w-full rounded-[3px] border bg-transparent px-2 py-1.5 text-[11px]"
                      style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                      value={hops}
                      onChange={(event) => setHops(Number(event.target.value))}
                      data-testid="search-around-hops"
                    >
                      <option value={1}>1</option>
                      <option value={2}>2</option>
                      <option value={3}>3</option>
                    </select>
                  </label>
                  <label className="flex-[2] text-[10px]" style={{ color: "var(--text-faint)" }}>
                    as_of (ISO)
                    <input
                      className="mt-1 w-full rounded-[3px] border bg-transparent px-2 py-1.5 text-[11px] mono"
                      style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                      value={asOf}
                      onChange={(event) => setAsOf(event.target.value)}
                      placeholder="2024-06-01T00:00:00Z"
                      data-testid="search-around-asof"
                    />
                  </label>
                </div>
                <div className="mt-2 flex gap-2">
                  <button
                    type="button"
                    className="flex flex-1 items-center justify-center gap-1 rounded-[3px] border px-2 py-1.5 text-[11px]"
                    style={{ borderColor: "var(--accent)", background: "var(--accent-soft)" }}
                    disabled={searchBusy}
                    onClick={() => void runSearchAround(anchorId ?? selectedEntityId)}
                    data-testid="search-around-run"
                  >
                    <Focus size={12} />
                    {searchBusy ? "Running…" : "Search Around"}
                  </button>
                  {focusMode && (
                    <button
                      type="button"
                      className="rounded-[3px] border px-2 py-1.5 text-[11px]"
                      style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
                      onClick={() => {
                        setFocusMode(false);
                        setNeighborhood(null);
                        setLayoutKind("force");
                      }}
                      data-testid="search-around-clear"
                    >
                      Clear
                    </button>
                  )}
                </div>
              </section>

              <section>
                <RailHeading icon={<Route size={12} />} title="Shortest Path" />
                <label className="mt-2 block text-[10px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
                  Source
                </label>
                <EntitySelect
                  entities={entities}
                  value={pathSourceId}
                  onChange={onPathSource}
                  testId="path-source"
                />
                <label className="mt-2 block text-[10px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
                  Target
                </label>
                <EntitySelect
                  entities={entities}
                  value={pathTargetId}
                  onChange={onPathTarget}
                  testId="path-target"
                />
                <button
                  type="button"
                  className="mt-2 flex w-full items-center justify-center gap-1 rounded-[3px] border px-2 py-1.5 text-[11px]"
                  style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                  disabled={pathBusy}
                  onClick={() => void runPath()}
                  data-testid="path-run"
                >
                  <GitBranch size={12} />
                  {pathBusy ? "Finding…" : "Find Path"}
                </button>
              </section>

              {overlays.communities && communities && (
                <section>
                  <RailHeading icon={<Waves size={12} />} title="Community Legend" />
                  <ul className="mt-2 space-y-1">
                    <li>
                      <button
                        type="button"
                        className="flex w-full items-center gap-2 rounded-[3px] px-1.5 py-1 text-left text-[11px]"
                        style={{
                          background: communityFilter === null ? "var(--accent-soft)" : "transparent",
                        }}
                        onClick={() => setCommunityFilter(null)}
                      >
                        All communities
                      </button>
                    </li>
                    {communities.communities.map((community) => (
                      <li key={community.id}>
                        <button
                          type="button"
                          className="flex w-full items-center gap-2 rounded-[3px] px-1.5 py-1 text-left text-[11px]"
                          style={{
                            background:
                              communityFilter === community.id ? "var(--accent-soft)" : "transparent",
                          }}
                          onClick={() =>
                            setCommunityFilter((value) =>
                              value === community.id ? null : community.id,
                            )
                          }
                          data-testid={`community-filter-${community.id}`}
                        >
                          <span
                            className="inline-block h-2.5 w-2.5 rounded-full"
                            style={{ background: communityColor(community.id) }}
                          />
                          <span className="mono">C{community.id}</span>
                          <span style={{ color: "var(--text-faint)" }}>
                            {community.members.length} · Q≈{community.conductance.toFixed(2)}
                          </span>
                        </button>
                      </li>
                    ))}
                  </ul>
                </section>
              )}
            </div>
          )}

          {railTab === "centrality" && (
            <div>
              <RailHeading icon={<Waves size={12} />} title="Centrality" />
              {!overlays.centrality && (
                <p className="mt-2 text-[11px]" style={{ color: "var(--text-faint)" }}>
                  Enable the Centrality overlay to load PageRank ranks.
                </p>
              )}
              {overlays.centrality && !centrality && (
                <p className="mt-2 text-[11px]" style={{ color: "var(--text-faint)" }}>
                  Loading…
                </p>
              )}
              {centrality && (
                <table className="mt-2 w-full text-left text-[11px]" data-testid="centrality-table">
                  <thead>
                    <tr style={{ color: "var(--text-faint)" }}>
                      <th className="pb-1 font-medium">#</th>
                      <th className="pb-1 font-medium">Entity</th>
                      <th className="pb-1 font-medium">PR</th>
                      <th className="pb-1 font-medium">Btw</th>
                      <th className="pb-1 font-medium">k</th>
                    </tr>
                  </thead>
                  <tbody>
                    {centrality.entities.slice(0, 40).map((row, index) => (
                      <tr
                        key={row.entity_id}
                        className="border-t cursor-pointer"
                        style={{ borderColor: "var(--border)" }}
                        onClick={() => onSelectEntity(row.entity_id)}
                      >
                        <td className="mono py-1 pr-1 align-top" style={{ color: "var(--text-faint)" }}>
                          {index + 1}
                        </td>
                        <td className="py-1 pr-1 align-top">
                          <div className="truncate">{row.label || row.value}</div>
                          <div className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                            {row.reference}
                          </div>
                        </td>
                        <td className="mono py-1 pr-1 align-top">{row.pagerank.toFixed(4)}</td>
                        <td className="mono py-1 pr-1 align-top">{row.betweenness.toFixed(3)}</td>
                        <td className="mono py-1 align-top">{row.core_number}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}
            </div>
          )}

          {railTab === "motifs" && (
            <div className="space-y-3" data-testid="motifs-rail">
              <RailHeading icon={<GitBranch size={12} />} title="Motifs & Cycles" />
              {motifBusy && (
                <p className="text-[11px]" style={{ color: "var(--text-faint)" }}>
                  Detecting…
                </p>
              )}
              {!overlays.motifs && (
                <p className="text-[11px]" style={{ color: "var(--text-faint)" }}>
                  Enable the Motifs overlay to load triangles, stars, pivots, and cycles.
                </p>
              )}
              {motifs && (
                <>
                  <MotifGroup title={`Triangles (${motifs.triangles.length})`}>
                    {motifs.triangles.map((item, index) => (
                      <button
                        key={`t-${index}`}
                        type="button"
                        className="block w-full rounded-[3px] border px-2 py-1.5 text-left text-[11px]"
                        style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                        onClick={() => setSelectedMotif({ kind: "triangle", item })}
                      >
                        {item.entities.map((entity) => entity.reference || entity.label).join(" · ")}
                      </button>
                    ))}
                  </MotifGroup>
                  <MotifGroup title={`Stars (${motifs.stars.length})`}>
                    {motifs.stars.map((item, index) => (
                      <button
                        key={`s-${index}`}
                        type="button"
                        className="block w-full rounded-[3px] border px-2 py-1.5 text-left text-[11px]"
                        style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                        onClick={() => setSelectedMotif({ kind: "star", item })}
                      >
                        Hub {item.hub.reference || item.hub.label} · deg {item.degree}
                      </button>
                    ))}
                  </MotifGroup>
                  <MotifGroup title={`Shared pivots (${motifs.shared_pivots.length})`}>
                    {motifs.shared_pivots.map((item, index) => (
                      <button
                        key={`p-${index}`}
                        type="button"
                        className="block w-full rounded-[3px] border px-2 py-1.5 text-left text-[11px]"
                        style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                        onClick={() => setSelectedMotif({ kind: "shared_pivot", item })}
                      >
                        {item.left.reference} ↔ {item.right.reference} · {item.shared_pivot_count} pivots
                      </button>
                    ))}
                  </MotifGroup>
                </>
              )}
              {cycles && (
                <MotifGroup title={`Cycles (${cycles.cycles.length})`}>
                  {cycles.cycles.map((item, index) => (
                    <button
                      key={`c-${index}`}
                      type="button"
                      className="block w-full rounded-[3px] border px-2 py-1.5 text-left text-[11px]"
                      style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                      onClick={() => setSelectedMotif({ kind: "cycle", item })}
                    >
                      len {item.length} · {item.entities.map((entity) => entity.reference).join(" → ")}
                    </button>
                  ))}
                </MotifGroup>
              )}
              {selectedMotif && (
                <button
                  type="button"
                  className="text-[11px]"
                  style={{ color: "var(--text-muted)" }}
                  onClick={() => setSelectedMotif(null)}
                >
                  Clear motif highlight
                </button>
              )}
            </div>
          )}

          {railTab === "ego" && (
            <div className="space-y-3" data-testid="ego-diff-panel">
              <RailHeading icon={<Waves size={12} />} title="Ego Diff" />
              <label className="block text-[10px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
                Anchor
              </label>
              <EntitySelect
                entities={entities}
                value={egoAnchorId ?? selectedEntityId}
                onChange={(id) => setEgoAnchorId(id)}
                testId="ego-anchor"
              />
              <label className="block text-[10px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
                From
              </label>
              <input
                className="w-full rounded-[3px] border bg-transparent px-2 py-1.5 text-[11px] mono"
                style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                value={egoFrom}
                onChange={(event) => setEgoFrom(event.target.value)}
                placeholder="2024-01-01T00:00:00Z"
                data-testid="ego-from"
              />
              <label className="block text-[10px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
                To
              </label>
              <input
                className="w-full rounded-[3px] border bg-transparent px-2 py-1.5 text-[11px] mono"
                style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                value={egoTo}
                onChange={(event) => setEgoTo(event.target.value)}
                placeholder="2024-12-01T00:00:00Z"
                data-testid="ego-to"
              />
              <label className="block text-[10px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
                Depth
              </label>
              <select
                className="w-full rounded-[3px] border bg-transparent px-2 py-1.5 text-[11px]"
                style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                value={egoDepth}
                onChange={(event) => setEgoDepth(Number(event.target.value))}
                data-testid="ego-depth"
              >
                {[1, 2, 3, 4, 5, 6].map((value) => (
                  <option key={value} value={value}>
                    {value}
                  </option>
                ))}
              </select>
              <button
                type="button"
                className="flex w-full items-center justify-center gap-1 rounded-[3px] border px-2 py-1.5 text-[11px]"
                style={{ borderColor: "var(--accent)", background: "var(--accent-soft)" }}
                disabled={egoBusy}
                onClick={() => void runEgoDiff()}
                data-testid="ego-run"
              >
                {egoBusy ? "Diffing…" : "Run Ego Diff"}
              </button>
              {egoError && (
                <p className="text-[11px]" style={{ color: "var(--danger)" }}>
                  {egoError}
                </p>
              )}
              {egoReport && (
                <div className="rounded-[3px] border p-2 text-[11px]" style={{ borderColor: "var(--border)" }}>
                  <div className="mono" data-testid="ego-counts">
                    <span style={{ color: GRAPH_COLORS.added }}>+{egoSummary.added}</span>
                    <span className="mx-2" style={{ color: GRAPH_COLORS.removed }}>
                      −{egoSummary.removed}
                    </span>
                    <span style={{ color: GRAPH_COLORS.retained }}>= {egoSummary.unchanged}</span>
                  </div>
                  <div className="mt-2" style={{ color: "var(--text-faint)" }}>
                    Entities +{egoReport.counts.added_entities} / −{egoReport.counts.removed_entities} / ={" "}
                    {egoReport.counts.retained_entities}
                  </div>
                  <div style={{ color: "var(--text-faint)" }}>
                    Edges +{egoReport.counts.added_relationships} / −{egoReport.counts.removed_relationships} / ={" "}
                    {egoReport.counts.retained_relationships}
                  </div>
                  <button
                    type="button"
                    className="mt-2 text-[11px]"
                    style={{ color: "var(--text-muted)" }}
                    onClick={() => {
                      setEgoActive(false);
                      setEgoReport(null);
                    }}
                  >
                    Clear overlay
                  </button>
                </div>
              )}
            </div>
          )}

          {railTab === "suggested" && (
            <div className="space-y-3" data-testid="suggested-links-panel">
              <RailHeading icon={<GitBranch size={12} />} title="Suggested Links" />
              <p className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                ANL analytical leads from shared-neighbor link prediction. Never auto-creates
                relationships — use Author Link to open the audited authoring flow.
              </p>
              {predictBusy && (
                <p className="text-[11px]" style={{ color: "var(--text-faint)" }}>
                  Loading predictions…
                </p>
              )}
              {predictError && (
                <p className="text-[11px]" style={{ color: "var(--danger)" }}>
                  {predictError}
                </p>
              )}
              {!overlays.suggestedLinks && (
                <p className="text-[11px]" style={{ color: "var(--text-faint)" }}>
                  Toggle Suggested Links in the toolbar to fetch leads.
                </p>
              )}
              {predictReport && (
                <div className="space-y-2" data-testid="suggested-links-list">
                  {predictReport.predictions.length === 0 && (
                    <p className="text-[11px]" style={{ color: "var(--text-faint)" }}>
                      No missing-edge leads above the common-neighbor floor.
                    </p>
                  )}
                  {predictReport.predictions.map((lead) => {
                    const key = `${lead.from_id}:${lead.to_id}`;
                    const active = selectedSuggestedKey === key;
                    return (
                      <div
                        key={key}
                        className="rounded-[3px] border p-2"
                        style={{
                          borderColor: active ? "var(--accent)" : "var(--border)",
                          background: active ? "var(--accent-soft)" : "var(--bg-2)",
                        }}
                        data-testid={`suggested-lead-${key}`}
                      >
                        <button
                          type="button"
                          className="w-full text-left"
                          onClick={() => {
                            setSelectedSuggestedKey(key);
                            setSelectedMotif(null);
                            onSelectEntity(lead.from_id);
                          }}
                        >
                          <div className="flex items-center gap-1 text-[11px]">
                            <span className="truncate font-medium">
                              {lead.from_label} ↔ {lead.to_label}
                            </span>
                            <ProvenanceBadge provenance="analytical" />
                          </div>
                          <div className="mt-1 mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                            aa={lead.adamic_adar.toFixed(4)} · jaccard={lead.jaccard.toFixed(4)} ·
                            common={lead.common_neighbors} · pa=
                            {lead.preferential_attachment.toFixed(1)}
                          </div>
                          <div className="mt-1 text-[10px]" style={{ color: "var(--text-muted)" }}>
                            {lead.rationale}
                          </div>
                        </button>
                        {onAuthorSuggestedLink && (
                          <button
                            type="button"
                            className="mt-2 w-full rounded-[3px] border px-2 py-1 text-[11px]"
                            style={{ borderColor: "var(--accent)", background: "var(--bg-1)" }}
                            onClick={() =>
                              onAuthorSuggestedLink({
                                fromId: lead.from_id,
                                toId: lead.to_id,
                                provenance: "analytical",
                              })
                            }
                            data-testid={`author-suggested-${key}`}
                          >
                            Author Link…
                          </button>
                        )}
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          )}
        </div>

        {selectedEntityId && entityById.get(selectedEntityId) && (
          <div className="border-t p-3" style={{ borderColor: "var(--border)" }}>
            <div className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
              Selected
            </div>
            <div className="mt-1 flex items-center gap-2">
              <span
                className="inline-block h-2.5 w-2.5 rounded-full"
                style={{ background: kindColor(kindOf(entityById.get(selectedEntityId)!)) }}
              />
              <span className="truncate text-[12px]">
                {entityDisplay(entityById.get(selectedEntityId)!)}
              </span>
              <ProvenanceBadge provenance={entityById.get(selectedEntityId)!.provenance} />
            </div>
          </div>
        )}
      </aside>
      )}
    </div>
  );
}

function ToolbarButton({
  children,
  onClick,
  label,
  testId,
}: {
  children: ReactNode;
  onClick: () => void;
  label: string;
  testId: string;
}) {
  return (
    <button
      type="button"
      aria-label={label}
      className="inline-flex items-center gap-1 rounded-[3px] border px-2 py-1 text-[11px]"
      style={{ borderColor: "var(--border)", background: "var(--bg-2)", color: "var(--text-muted)" }}
      onClick={onClick}
      data-testid={testId}
    >
      {children}
    </button>
  );
}

function RailHeading({ icon, title }: { icon: ReactNode; title: string }) {
  return (
    <h3
      className="flex items-center gap-1.5 text-[10px] font-semibold uppercase tracking-[0.14em]"
      style={{ color: "var(--text-faint)" }}
    >
      {icon}
      {title}
    </h3>
  );
}

function EntitySelect({
  entities,
  value,
  onChange,
  testId,
}: {
  entities: Entity[];
  value: string | null;
  onChange: (id: string | null) => void;
  testId: string;
}) {
  return (
    <select
      className="mt-1 w-full rounded-[3px] border bg-transparent px-2 py-1.5 text-[11px]"
      style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
      value={value ?? ""}
      onChange={(event) => onChange(event.target.value || null)}
      data-testid={testId}
    >
      <option value="">—</option>
      {entities.map((entity) => (
        <option key={entity.id} value={entity.id}>
          E-{entity.seq} · {entityDisplay(entity)}
        </option>
      ))}
    </select>
  );
}

function MotifGroup({ title, children }: { title: string; children: ReactNode }) {
  return (
    <details open className="rounded-[3px] border" style={{ borderColor: "var(--border)" }}>
      <summary
        className="cursor-pointer px-2 py-1.5 text-[11px] font-medium"
        style={{ background: "var(--bg-2)" }}
      >
        {title}
      </summary>
      <div className="space-y-1 p-2">{children}</div>
    </details>
  );
}
