import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ApiClient, loadBootstrap } from "./api/client";
import type {
  AppView,
  AuditEntry,
  AuditVerifyReport,
  CaseEvent,
  Entity,
  Finding,
  GovernanceTab,
  InvestigationSummary,
  Marking,
  ObjectExplorerView,
  Proposal,
  Relationship,
  SearchAroundView,
  Source,
} from "./api/types";
import type { PaletteItem } from "./components/CommandPalette";
import { CommandPalette, resolveGlobalHitNavigation } from "./components/CommandPalette";
import { EntityInspector } from "./components/EntityInspector";
import { LeftRail } from "./components/LeftRail";
import { ShortcutHelpModal } from "./components/ShortcutHelpModal";
import { TokenGate } from "./components/TokenGate";
import { TopBar } from "./components/TopBar";
import {
  CHORD_TIMEOUT_MS,
  createChordState,
  isEditableTarget,
  pendingChordLabel,
  reduceChord,
  type ChordState,
} from "./lib/shortcuts";
import {
  AuthoringModals,
  type AuthoringKind,
  type RelationshipPrefill,
} from "./features/authoring";
import type { OverlayFlags } from "./features/graph";
import { pendingCount } from "./features/proposals";
import { resolvePreferredCaseId } from "./lib/caseSelection";
import { type MissionControlDeepLink } from "./features/operations";
import {
  FALLBACK_LAYOUT_PRESETS,
  StudioCanvas,
  WorkbenchSplitLayout,
  WorkbenchToolbar,
  activeSelectedEntityId,
  applyLayoutPreset,
  applyParsedWorkbenchSearch,
  closeSplit,
  createInitialSplitState,
  navigateFocusedPane,
  parseWorkbenchSearch,
  recommendedPreset,
  selectEntityInPane,
  selectedEntityForPane,
  setPrimaryView,
  setSecondaryView,
  setSyncSelection,
  swapPanes,
  toggleSplit,
  writeWorkbenchSearch,
  type SplitPaneId,
  type SplitWorkbenchState,
  type WorkbenchLayoutPreset,
} from "./features/workbench";

type CaseBundle = {
  entities: Entity[];
  relationships: Relationship[];
  sources: Source[];
  findings: Finding[];
  events: CaseEvent[];
  audit: AuditEntry[];
  hypothesesCount: number;
  proposals: Proposal[];
};

const EMPTY_BUNDLE: CaseBundle = {
  entities: [],
  relationships: [],
  sources: [],
  findings: [],
  events: [],
  audit: [],
  hypothesesCount: 0,
  proposals: [],
};

const INSPECTOR_VIEWS: ReadonlySet<AppView> = new Set([
  "ontology",
  "workspace",
  "timeline",
  "graph",
  "map",
  "triad",
  "ach",
  "oql",
  "queryBuilder",
  "intel",
  "dossier",
  "briefing",
  "notebook",
  "lineage",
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
  "snapshots",
  "playbooks",
  "proposals",
  "resolution",
  "governance",
]);

function ceilingFromCase(marking: Marking | undefined): Marking {
  if (!marking || marking === "unmarked") {
    return "tlp:clear";
  }
  return marking;
}

export default function App() {
  const [client, setClient] = useState<ApiClient | null>(null);
  const [bootError, setBootError] = useState<string | null>(null);
  const [needsToken, setNeedsToken] = useState(false);
  const [bindLabel, setBindLabel] = useState("127.0.0.1");
  const [defaultCase, setDefaultCase] = useState<string | null>(null);
  const [cases, setCases] = useState<InvestigationSummary[]>([]);
  const [activeCaseId, setActiveCaseId] = useState<string | null>(null);
  const [split, setSplit] = useState<SplitWorkbenchState>(() =>
    applyParsedWorkbenchSearch(
      createInitialSplitState("workspace"),
      parseWorkbenchSearch(typeof window === "undefined" ? "" : window.location.search),
    ),
  );
  const [bundle, setBundle] = useState<CaseBundle>(EMPTY_BUNDLE);
  const [verify, setVerify] = useState<AuditVerifyReport | null>(null);
  const [apiOk, setApiOk] = useState<boolean | null>(null);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const closePalette = useCallback(() => {
    setPaletteOpen(false);
  }, []);
  const [explorer, setExplorer] = useState<ObjectExplorerView | null>(null);
  const [neighborhood, setNeighborhood] = useState<SearchAroundView | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [pathSourceId, setPathSourceId] = useState<string | null>(null);
  const [pathTargetId, setPathTargetId] = useState<string | null>(null);
  const [compareSeedIds, setCompareSeedIds] = useState<string[]>([]);
  const [compareSeedToken, setCompareSeedToken] = useState(0);
  const [compareEntityIds, setCompareEntityIds] = useState<string[]>([]);
  const persistCompareEntityIds = useCallback((entityIds: string[]) => {
    setCompareEntityIds((current) =>
      current.length === entityIds.length && current.every((id, index) => id === entityIds[index])
        ? current
        : entityIds,
    );
  }, []);
  const seedCompareEntity = useCallback((entityId: string) => {
    setSelectedEntityId(entityId);
    setCompareSeedIds([entityId]);
    setCompareSeedToken((value) => value + 1);
    setCompareEntityIds((current) => {
      if (current.includes(entityId) || current.length >= 4) {
        return current;
      }
      return [...current, entityId];
    });
  }, []);
  const [searchAroundRequest, setSearchAroundRequest] = useState<{ entityId: string } | null>(null);
  const [oqlHighlightRequest, setOqlHighlightRequest] = useState<{
    entityIds: string[];
  } | null>(null);
  const [oqlPrefillQuery, setOqlPrefillQuery] = useState<string | null>(null);
  const [oqlPrefillToken, setOqlPrefillToken] = useState(0);
  const [egoDiffRequest, setEgoDiffRequest] = useState<{ entityId: string } | null>(null);
  const [externalOverlayToggle, setExternalOverlayToggle] = useState<keyof OverlayFlags | null>(null);
  const [fitRequestToken, setFitRequestToken] = useState(0);
  const [governanceTab, setGovernanceTab] = useState<GovernanceTab>("watchlists");
  const [governanceTabToken, setGovernanceTabToken] = useState(0);
  const [authoringKind, setAuthoringKind] = useState<AuthoringKind>(null);
  const [relationshipPrefill, setRelationshipPrefill] = useState<RelationshipPrefill | null>(
    null,
  );
  const [graphAsOf, setGraphAsOf] = useState<string | null>(null);
  const [caseReloadToken, setCaseReloadToken] = useState(0);
  const [proposalReloadToken, setProposalReloadToken] = useState(0);
  const [shortcutHelpOpen, setShortcutHelpOpen] = useState(false);
  const [chordState, setChordState] = useState<ChordState>(() => createChordState());
  const [chordNow, setChordNow] = useState(() => Date.now());
  const [maxMarking, setMaxMarking] = useState<Marking>("tlp:clear");
  const [asOf, setAsOf] = useState("");
  const [knownAt, setKnownAt] = useState("");
  const [layoutPresets, setLayoutPresets] = useState<WorkbenchLayoutPreset[]>(FALLBACK_LAYOUT_PRESETS);
  const chordStateRef = useRef(chordState);
  const shortcutHelpOpenRef = useRef(shortcutHelpOpen);
  const paletteOpenRef = useRef(paletteOpen);
  const splitRef = useRef(split);
  const layoutPresetsRef = useRef(layoutPresets);
  chordStateRef.current = chordState;
  shortcutHelpOpenRef.current = shortcutHelpOpen;
  paletteOpenRef.current = paletteOpen;
  splitRef.current = split;
  layoutPresetsRef.current = layoutPresets;

  const view = split.primaryView;
  const selectedEntityId = activeSelectedEntityId(split);

  const setView = useCallback((next: AppView) => {
    setSplit((current) => navigateFocusedPane(current, next));
  }, []);

  const setSelectedEntityId = useCallback((entityId: string | null) => {
    setSplit((current) => selectEntityInPane(current, current.activePane, entityId));
  }, []);

  const connectWithToken = useCallback(async (token: string, preferredCase: string | null) => {
    const next = new ApiClient({ token });
    setClient(next);
    setNeedsToken(false);
    const health = await next.health();
    setApiOk(health.status === "ok");
    const listed = await next.listInvestigations();
    setCases(listed.investigations);
    const params = new URLSearchParams(window.location.search);
    const fromQuery = params.get("case");
    const preferred = fromQuery || preferredCase;
    setActiveCaseId(resolvePreferredCaseId(listed.investigations, preferred));
  }, []);

  useEffect(() => {
    let cancelled = false;
    void (async () => {
      try {
        const bootstrap = await loadBootstrap();
        if (cancelled) {
          return;
        }
        setBindLabel(bootstrap.bind);
        setDefaultCase(bootstrap.default_case);
        if (!bootstrap.token) {
          setNeedsToken(true);
          return;
        }
        await connectWithToken(bootstrap.token, bootstrap.default_case);
      } catch (err) {
        if (!cancelled) {
          setBootError(err instanceof Error ? err.message : "bootstrap failed");
          setApiOk(false);
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [connectWithToken]);

  const reloadCases = useCallback(async () => {
    if (!client) {
      return;
    }
    const listed = await client.listInvestigations();
    setCases(listed.investigations);
  }, [client]);

  useEffect(() => {
    setCompareEntityIds([]);
    setCompareSeedIds([]);
  }, [activeCaseId]);

  useEffect(() => {
    if (!client || !activeCaseId) {
      setBundle(EMPTY_BUNDLE);
      setVerify(null);
      return;
    }
    let cancelled = false;
    void (async () => {
      setLoadError(null);
      try {
        const [
          entities,
          relationships,
          sources,
          findings,
          events,
          audit,
          hypotheses,
          verifyReport,
          proposals,
        ] = await Promise.all([
          client.listEntities(activeCaseId),
          client.listRelationships(activeCaseId),
          client.listSources(activeCaseId),
          client.listFindings(activeCaseId),
          client.listEvents(activeCaseId),
          client.listAudit(activeCaseId),
          client.listHypotheses(activeCaseId),
          client.verifyAudit(activeCaseId),
          client.listProposals(activeCaseId),
        ]);
        if (cancelled) {
          return;
        }
        setBundle({
          entities: entities.entities,
          relationships: relationships.relationships,
          sources: sources.sources,
          findings: findings.findings,
          events: events.events,
          audit: audit.audit,
          hypothesesCount: hypotheses.hypotheses.length,
          proposals,
        });
        setVerify(verifyReport);
      } catch (err) {
        if (!cancelled) {
          setLoadError(err instanceof Error ? err.message : "failed to load case");
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [activeCaseId, caseReloadToken, client]);

  useEffect(() => {
    if (!client || !activeCaseId || !selectedEntityId) {
      setExplorer(null);
      setNeighborhood(null);
      return;
    }
    const controller = new AbortController();
    let cancelled = false;
    void (async () => {
      try {
        const entity = bundle.entities.find((item) => item.id === selectedEntityId);
        const seed = entity ? `E-${entity.seq}` : selectedEntityId;
        const [objectExplorer, around] = await Promise.all([
          client.getObjectExplorer(activeCaseId, seed, controller.signal),
          client.searchAround(activeCaseId, seed, 1),
        ]);
        if (cancelled || controller.signal.aborted) {
          return;
        }
        setExplorer(objectExplorer);
        setNeighborhood(around);
      } catch {
        if (!cancelled && !controller.signal.aborted) {
          setExplorer(null);
          setNeighborhood(null);
        }
      }
    })();
    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [activeCaseId, bundle.entities, client, selectedEntityId]);

  const activeInvestigation = useMemo(
    () => cases.find((item) => item.investigation.id === activeCaseId)?.investigation ?? null,
    [activeCaseId, cases],
  );

  useEffect(() => {
    if (!activeInvestigation) {
      return;
    }
    setMaxMarking(ceilingFromCase(activeInvestigation.marking));
  }, [activeInvestigation]);

  useEffect(() => {
    if (!client || !activeCaseId) {
      setLayoutPresets(FALLBACK_LAYOUT_PRESETS);
      return;
    }
    let cancelled = false;
    void client
      .getWorkbenchLayouts(activeCaseId, {
        maxMarking,
        asOf: asOf.trim() || undefined,
        knownAt: knownAt.trim() || undefined,
      })
      .then((payload) => {
        if (!cancelled) {
          setLayoutPresets(payload.presets);
        }
      })
      .catch(() => {
        if (!cancelled) {
          setLayoutPresets(FALLBACK_LAYOUT_PRESETS);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [activeCaseId, asOf, client, knownAt, maxMarking]);

  useEffect(() => {
    writeWorkbenchSearch(split, { caseId: activeCaseId });
  }, [activeCaseId, split]);

  const applyRecommendedPreset = useCallback(() => {
    const preset = recommendedPreset(layoutPresetsRef.current);
    if (!preset) {
      setSplit((current) => toggleSplit(current));
      return;
    }
    setSplit((current) => applyLayoutPreset(current, preset));
  }, []);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "k") {
        event.preventDefault();
        setPaletteOpen(true);
        const cleared = createChordState();
        chordStateRef.current = cleared;
        setChordState(cleared);
        return;
      }
      if (paletteOpenRef.current) {
        return;
      }
      const now = Date.now();
      setChordNow(now);
      const result = reduceChord(
        chordStateRef.current,
        {
          key: event.key,
          metaKey: event.metaKey,
          ctrlKey: event.ctrlKey,
          altKey: event.altKey,
          shiftKey: event.shiftKey,
        },
        {
          editable: isEditableTarget(event.target),
          helpOpen: shortcutHelpOpenRef.current,
          now,
          timeoutMs: CHORD_TIMEOUT_MS,
        },
      );
      chordStateRef.current = result.state;
      setChordState(result.state);
      if (result.consumed) {
        event.preventDefault();
      }
      if (result.action.type === "navigate") {
        const nextView = result.action.view;
        setSplit((current) => navigateFocusedPane(current, nextView));
      } else if (result.action.type === "toggleSplit") {
        setSplit((current) => toggleSplit(current));
      } else if (result.action.type === "openSplitPreset") {
        if (splitRef.current.splitEnabled) {
          setSplit((current) => toggleSplit(current));
        } else {
          applyRecommendedPreset();
        }
      } else if (result.action.type === "toggleHelp") {
        setShortcutHelpOpen((open) => !open);
      } else if (result.action.type === "closeHelp") {
        setShortcutHelpOpen(false);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [applyRecommendedPreset]);

  useEffect(() => {
    if (chordState.prefix === null || chordState.startedAt === null) {
      return;
    }
    const remaining = CHORD_TIMEOUT_MS - (Date.now() - chordState.startedAt);
    if (remaining <= 0) {
      setChordState(createChordState());
      return;
    }
    const timer = window.setTimeout(() => {
      setChordState(createChordState());
      setChordNow(Date.now());
    }, remaining);
    return () => window.clearTimeout(timer);
  }, [chordState]);

  const pendingChord = pendingChordLabel(chordState, chordNow);

  const selectedEntity = useMemo(
    () => bundle.entities.find((entity) => entity.id === selectedEntityId) ?? null,
    [bundle.entities, selectedEntityId],
  );

  const pendingProposals = pendingCount(bundle.proposals);

  const inspectorOpen =
    !split.splitEnabled &&
    selectedEntityId !== null &&
    INSPECTOR_VIEWS.has(split.primaryView);

  const openGovernanceTab = useCallback((tab: GovernanceTab) => {
    setGovernanceTab(tab);
    setGovernanceTabToken((value) => value + 1);
    setSplit((current) => navigateFocusedPane(current, "governance"));
  }, []);

  const openMissionCase = useCallback(
    (investigationId: string, link: MissionControlDeepLink) => {
      setActiveCaseId(investigationId);
      if (link.kind === "governance") {
        openGovernanceTab(link.tab);
        return;
      }
      setSplit((current) => setPrimaryView(current, link.view));
    },
    [openGovernanceTab],
  );

  const refreshActiveCase = useCallback(() => {
    setCaseReloadToken((value) => value + 1);
    setProposalReloadToken((value) => value + 1);
    void reloadCases();
  }, [reloadCases]);

  const graphPaletteActions = useMemo<PaletteItem[]>(
    () => [
      {
        id: "graph:fit",
        label: "Fit Graph Viewport",
        hint: "graph",
        group: "Graph",
        run: () => {
          setView("graph");
          setFitRequestToken((value) => value + 1);
        },
      },
      {
        id: "graph:bridges",
        label: "Toggle Bridges Overlay",
        hint: "graph",
        group: "Graph",
        run: () => {
          setView("graph");
          setExternalOverlayToggle("bridges");
        },
      },
      {
        id: "graph:communities",
        label: "Toggle Communities Overlay",
        hint: "graph",
        group: "Graph",
        run: () => {
          setView("graph");
          setExternalOverlayToggle("communities");
        },
      },
      {
        id: "graph:centrality",
        label: "Toggle Centrality Overlay",
        hint: "graph",
        group: "Graph",
        run: () => {
          setView("graph");
          setExternalOverlayToggle("centrality");
        },
      },
    ],
    [setView],
  );

  const governancePaletteActions = useMemo<PaletteItem[]>(
    () => [
      {
        id: "gov:watchlists",
        label: "Open Watchlists & Alerts",
        hint: "governance",
        group: "Governance",
        run: () => openGovernanceTab("watchlists"),
      },
      {
        id: "gov:merges",
        label: "Open Merge Ledger & Safe Unmerge Studio",
        hint: "governance · reversible entity merges",
        group: "Governance",
        run: () => openGovernanceTab("merges"),
      },
      {
        id: "gov:schema",
        label: "Open Schema & Conformance Studio",
        hint: "governance · ontology schema",
        group: "Governance",
        run: () => openGovernanceTab("schema"),
      },
      {
        id: "gov:ingest",
        label: "Open Ingest Studio",
        hint: "governance · structured CSV / JSON / STIX import",
        group: "Governance",
        run: () => openGovernanceTab("ingest"),
      },
      {
        id: "gov:release",
        label: "Open Release Studio",
        hint: "governance",
        group: "Governance",
        run: () => openGovernanceTab("release"),
      },
    ],
    [openGovernanceTab],
  );

  const workbenchPaletteActions = useMemo<PaletteItem[]>(() => {
    const presets = layoutPresets.length > 0 ? layoutPresets : FALLBACK_LAYOUT_PRESETS;
    return [
      {
        id: "workbench:toggle-split",
        label: "Toggle Split Pane",
        hint: "\\",
        group: "Workbench",
        run: () => setSplit((current) => toggleSplit(current)),
      },
      {
        id: "workbench:swap-panes",
        label: "Swap Split Panes",
        hint: "split",
        group: "Workbench",
        run: () => setSplit((current) => swapPanes(current)),
      },
      ...presets.map((preset) => ({
        id: `workbench:preset:${preset.id}`,
        label: `Split: ${preset.label}`,
        hint: preset.recommended ? "recommended" : preset.reason,
        group: "Workbench",
        run: () => setSplit((current) => applyLayoutPreset(current, preset)),
      })),
    ];
  }, [layoutPresets]);

  const onPaletteSearchAll = useCallback(
    (query: string, signal: AbortSignal) => {
      if (!client) {
        return Promise.resolve({ hits: [] });
      }
      return client.searchAll(query, { limit: 15, signal });
    },
    [client],
  );

  const paneCanvas = (pane: SplitPaneId) => {
    if (!client) {
      return null;
    }
    const paneView = pane === "primary" ? split.primaryView : split.secondaryView;
    return (
      <StudioCanvas
        view={paneView}
        client={client}
        cases={cases}
        activeCaseId={activeCaseId}
        investigation={activeInvestigation}
        bundle={bundle}
        verify={verify}
        selectedEntityId={selectedEntityForPane(split, pane)}
        caseMarking={maxMarking}
        compact={split.splitEnabled}
        graphAsOf={asOf.trim() || graphAsOf}
        asOf={asOf}
        knownAt={knownAt}
        pathSourceId={pathSourceId}
        pathTargetId={pathTargetId}
        compareSeedIds={compareSeedIds}
        compareSeedToken={compareSeedToken}
        compareEntityIds={compareEntityIds}
        onPersistCompareEntityIds={persistCompareEntityIds}
        egoDiffRequest={egoDiffRequest}
        searchAroundRequest={searchAroundRequest}
        oqlHighlightRequest={oqlHighlightRequest}
        oqlPrefillQuery={oqlPrefillQuery}
        oqlPrefillToken={oqlPrefillToken}
        externalOverlayToggle={externalOverlayToggle}
        fitRequestToken={fitRequestToken}
        governanceTab={governanceTab}
        governanceTabToken={governanceTabToken}
        proposalReloadToken={proposalReloadToken}
        loadError={pane === "primary" ? loadError : null}
        onSelectEntity={(entityId) => {
          setSplit((current) => selectEntityInPane({ ...current, activePane: pane }, pane, entityId));
        }}
        onChangeView={(next) => {
          setSplit((current) =>
            pane === "secondary" ? setSecondaryView(current, next) : setPrimaryView(current, next),
          );
        }}
        onVerified={setVerify}
        onActivateCase={(id) => {
          setActiveCaseId(id);
          setSplit((current) => selectEntityInPane(current, current.activePane, null));
        }}
        onCasesChanged={reloadCases}
        onOpenMissionCase={openMissionCase}
        onOpenGovernanceTab={openGovernanceTab}
        onNewCase={() => setAuthoringKind("case")}
        onPathSource={setPathSourceId}
        onPathTarget={setPathTargetId}
        onEgoDiffConsumed={() => setEgoDiffRequest(null)}
        onSearchAroundConsumed={() => setSearchAroundRequest(null)}
        onOqlHighlightConsumed={() => setOqlHighlightRequest(null)}
        onExternalOverlayConsumed={() => setExternalOverlayToggle(null)}
        onGraphAsOfConsumed={() => setGraphAsOf(null)}
        onSearchAround={(entityId) => {
          setSearchAroundRequest({ entityId });
        }}
        onHighlightInGraph={(entityIds) => {
          if (entityIds.length === 0) {
            return;
          }
          setSplit((current) =>
            selectEntityInPane({ ...current, activePane: pane }, pane, entityIds[0] ?? null),
          );
          setSplit((current) =>
            pane === "secondary" ? setSecondaryView(current, "graph") : setPrimaryView(current, "graph"),
          );
          setOqlHighlightRequest({ entityIds });
          setFitRequestToken((value) => value + 1);
        }}
        onInspectGraphAsOf={(iso) => {
          setGraphAsOf(iso);
          setAsOf(iso);
          setSplit((current) =>
            pane === "secondary" ? setSecondaryView(current, "graph") : setPrimaryView(current, "graph"),
          );
        }}
        onFitGraph={() => setFitRequestToken((value) => value + 1)}
        onAuthoring={(kind, prefill) => {
          setRelationshipPrefill(prefill ?? null);
          setAuthoringKind(kind);
        }}
        onOqlPrefill={(query) => {
          setOqlPrefillQuery(query);
          setOqlPrefillToken((value) => value + 1);
        }}
        onRefreshCase={refreshActiveCase}
        onEgoDiff={(entityId) => {
          setEgoDiffRequest({ entityId });
        }}
        onFindPaths={(entityId) => {
          setPathSourceId(entityId);
          setSelectedEntityId(entityId);
          setSplit((current) =>
            pane === "secondary" ? setSecondaryView(current, "pathfinding") : setPrimaryView(current, "pathfinding"),
          );
        }}
        onOpenDossier360={(entityId) => {
          setSelectedEntityId(entityId);
          setSplit((current) =>
            pane === "secondary" ? setSecondaryView(current, "dossier360") : setPrimaryView(current, "dossier360"),
          );
        }}
        onOpenCompare={(entityId) => {
          seedCompareEntity(entityId);
          setSplit((current) =>
            pane === "secondary" ? setSecondaryView(current, "compare") : setPrimaryView(current, "compare"),
          );
        }}
        onRunPathfinderPair={(leftId, rightId) => {
          setPathSourceId(leftId);
          setPathTargetId(rightId);
          setSelectedEntityId(leftId);
          setSplit((current) =>
            pane === "secondary" ? setSecondaryView(current, "pathfinding") : setPrimaryView(current, "pathfinding"),
          );
        }}
      />
    );
  };

  if (bootError) {
    return (
      <div className="flex h-full items-center justify-center p-8">
        <div className="max-w-md text-center">
          <h1 className="text-[18px] font-semibold">UI bootstrap failed</h1>
          <p className="mt-2 text-[12px]" style={{ color: "var(--text-muted)" }}>
            {bootError}
          </p>
        </div>
      </div>
    );
  }

  if (needsToken) {
    return (
      <TokenGate
        bind={bindLabel}
        onSubmit={(token) => {
          void connectWithToken(token, defaultCase).catch((err: unknown) => {
            setBootError(err instanceof Error ? err.message : "authentication failed");
            setNeedsToken(true);
            setClient(null);
          });
        }}
      />
    );
  }

  if (!client) {
    return (
      <div className="flex h-full items-center justify-center text-[12px]" style={{ color: "var(--text-muted)" }}>
        Loading workbench…
      </div>
    );
  }

  return (
    <div className="flex h-full min-h-0">
      <LeftRail
        active={split.activePane === "secondary" ? split.secondaryView : split.primaryView}
        secondaryActive={split.splitEnabled ? split.secondaryView : null}
        onSelect={setView}
        pendingProposalCount={pendingProposals}
      />
      <div className="flex min-w-0 flex-1 flex-col">
        <TopBar
          cases={cases}
          activeCaseId={activeCaseId}
          onCaseChange={(id) => {
            setActiveCaseId(id);
            setSplit((current) => selectEntityInPane(current, current.activePane, null));
          }}
          audit={verify}
          apiOk={apiOk}
          onOpenPalette={() => setPaletteOpen(true)}
          pendingProposalCount={pendingProposals}
          onOpenProposals={() => setView("proposals")}
          onNewCase={() => setAuthoringKind("case")}
          onAddEntity={() => setAuthoringKind("entity")}
          onAddFinding={() => setAuthoringKind("finding")}
          pendingChord={pendingChord}
          onOpenShortcutHelp={() => setShortcutHelpOpen(true)}
        />
        <WorkbenchToolbar
          state={split}
          presets={layoutPresets}
          maxMarking={maxMarking}
          asOf={asOf}
          knownAt={knownAt}
          onToggleSplit={() => setSplit((current) => toggleSplit(current))}
          onApplyPreset={(preset) => setSplit((current) => applyLayoutPreset(current, preset))}
          onSecondaryView={(next) => setSplit((current) => setSecondaryView(current, next))}
          onToggleSync={() => setSplit((current) => setSyncSelection(current, !current.syncSelection))}
          onSwap={() => setSplit((current) => swapPanes(current))}
          onClose={() => setSplit((current) => closeSplit(current))}
          onMaxMarking={setMaxMarking}
          onAsOf={setAsOf}
          onKnownAt={setKnownAt}
          selectedEntityId={selectedEntityId}
          onOpenDossier360={(entityId) => {
            setSelectedEntityId(entityId);
            setView("dossier360");
          }}
        />
        <div className="flex min-h-0 flex-1">
          <main className="flex min-w-0 flex-1 flex-col" style={{ background: "transparent" }}>
            <WorkbenchSplitLayout
              state={split}
              onStateChange={setSplit}
              onSwap={() => setSplit((current) => swapPanes(current))}
              onClose={() => setSplit((current) => closeSplit(current))}
              primary={paneCanvas("primary")}
              secondary={paneCanvas("secondary")}
            />
          </main>
          <EntityInspector
            open={inspectorOpen}
            client={client}
            caseId={activeCaseId}
            entity={selectedEntity}
            explorer={explorer}
            neighborhood={neighborhood}
            findings={bundle.findings}
            sources={bundle.sources}
            events={bundle.events}
            onClose={() => setSelectedEntityId(null)}
            onSelectNeighbor={(entityId) => {
              setSelectedEntityId(entityId);
              if (view !== "graph" && view !== "triad" && view !== "map") {
                setView("ontology");
              }
            }}
            onSearchAround={(entityId) => {
              setSelectedEntityId(entityId);
              setView("graph");
              setSearchAroundRequest({ entityId });
            }}
            onPredictInGraph={(entityId) => {
              setSelectedEntityId(entityId);
              setView("graph");
              setExternalOverlayToggle("suggestedLinks");
              setSearchAroundRequest({ entityId });
            }}
            onAuthorLink={(fromId, toId) => {
              setRelationshipPrefill({
                fromId,
                toId: toId ?? "",
                provenance: toId ? "analytical" : "analyst",
              });
              setAuthoringKind("relationship");
            }}
            onOpenPivot={() => {
              setView("intel");
            }}
            onSetPathSource={(entityId) => {
              setPathSourceId(entityId);
              setView("graph");
            }}
            onSetPathTarget={(entityId) => {
              setPathTargetId(entityId);
              setView("graph");
            }}
            onEgoDiff={(entityId) => {
              setSelectedEntityId(entityId);
              setView("graph");
              setEgoDiffRequest({ entityId });
            }}
            onOpenDossier360={(entityId) => {
              setSelectedEntityId(entityId);
              setView("dossier360");
            }}
            onFindPaths={(entityId) => {
              setSelectedEntityId(entityId);
              setPathSourceId(entityId);
              setView("pathfinding");
            }}
            onOpenCompare={(entityId) => {
              seedCompareEntity(entityId);
              setView("compare");
            }}
          />
        </div>
      </div>

      <CommandPalette
        open={paletteOpen}
        onClose={closePalette}
        cases={cases}
        onNavigate={setView}
        onNavigateSplit={(next) => {
          setSplit((current) => setSecondaryView(current, next));
        }}
        onSelectCase={(id) => {
          setActiveCaseId(id);
          setSplit((current) => selectEntityInPane(current, current.activePane, null));
        }}
        searchAll={onPaletteSearchAll}
        onSelectGlobalHit={(hit) => {
          const next = resolveGlobalHitNavigation(hit);
          setActiveCaseId(next.caseId);
          setSplit((current) =>
            selectEntityInPane(setPrimaryView(current, next.view), "primary", next.selectedEntityId),
          );
        }}
        graphActions={graphPaletteActions}
        governanceActions={governancePaletteActions}
        workbenchActions={workbenchPaletteActions}
      />

      <AuthoringModals
        client={client}
        caseId={activeCaseId}
        entities={bundle.entities}
        kind={authoringKind}
        relationshipPrefill={relationshipPrefill}
        onClose={() => {
          setAuthoringKind(null);
          setRelationshipPrefill(null);
        }}
        onCreatedCase={(id) => {
          void reloadCases().then(() => {
            setActiveCaseId(id);
            setCaseReloadToken((value) => value + 1);
          });
        }}
        onRefreshCase={refreshActiveCase}
      />

      <ShortcutHelpModal open={shortcutHelpOpen} onClose={() => setShortcutHelpOpen(false)} />
    </div>
  );
}