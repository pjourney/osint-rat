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
import { AchCorroborationStudio } from "./features/ach";
import {
  AuthoringModals,
  type AuthoringKind,
  type RelationshipPrefill,
} from "./features/authoring";
import { SnapshotDeltaStudio } from "./features/snapshots";
import { PlaybookStudio } from "./features/playbooks";
import { CollectorStudio } from "./features/collectors";
import { DossierComposer } from "./features/dossier";
import { BriefingStudioView } from "./features/briefing";
import { GovernanceStudio } from "./features/governance";
import { GeoMapStudio } from "./features/geo";
import { GraphWorkbench } from "./features/graph";
import type { OverlayFlags } from "./features/graph";
import { IntelWorkbench } from "./features/intel";
import { OqlStudio } from "./features/oql";
import { pendingCount, ProposalStudio } from "./features/proposals";
import { ResolutionStudio } from "./features/resolution";
import { resolvePreferredCaseId } from "./lib/caseSelection";
import { CaseTimelineStudio } from "./features/timeline";
import { StixInteropStudio } from "./features/stix";
import { CaseArchiveStudio } from "./features/cases";
import { ViewsStudio } from "./features/views";
import {
  MissionControlView,
  type MissionControlDeepLink,
} from "./features/operations";
import { TriadWorkspace } from "./features/triad";
import { AuditView } from "./views/AuditView";
import { OntologyView } from "./views/OntologyView";
import { OverviewView } from "./views/OverviewView";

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

export default function App() {
  const [client, setClient] = useState<ApiClient | null>(null);
  const [bootError, setBootError] = useState<string | null>(null);
  const [needsToken, setNeedsToken] = useState(false);
  const [bindLabel, setBindLabel] = useState("127.0.0.1");
  const [defaultCase, setDefaultCase] = useState<string | null>(null);
  const [cases, setCases] = useState<InvestigationSummary[]>([]);
  const [activeCaseId, setActiveCaseId] = useState<string | null>(null);
  const [view, setView] = useState<AppView>("workspace");
  const [bundle, setBundle] = useState<CaseBundle>(EMPTY_BUNDLE);
  const [verify, setVerify] = useState<AuditVerifyReport | null>(null);
  const [apiOk, setApiOk] = useState<boolean | null>(null);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const closePalette = useCallback(() => {
    setPaletteOpen(false);
  }, []);
  const [selectedEntityId, setSelectedEntityId] = useState<string | null>(null);
  const [explorer, setExplorer] = useState<ObjectExplorerView | null>(null);
  const [neighborhood, setNeighborhood] = useState<SearchAroundView | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [pathSourceId, setPathSourceId] = useState<string | null>(null);
  const [pathTargetId, setPathTargetId] = useState<string | null>(null);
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
  const chordStateRef = useRef(chordState);
  const shortcutHelpOpenRef = useRef(shortcutHelpOpen);
  const paletteOpenRef = useRef(paletteOpen);
  chordStateRef.current = chordState;
  shortcutHelpOpenRef.current = shortcutHelpOpen;
  paletteOpenRef.current = paletteOpen;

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
        setView(result.action.view);
      } else if (result.action.type === "toggleHelp") {
        setShortcutHelpOpen((open) => !open);
      } else if (result.action.type === "closeHelp") {
        setShortcutHelpOpen(false);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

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

  const activeInvestigation = useMemo(
    () => cases.find((item) => item.investigation.id === activeCaseId)?.investigation ?? null,
    [activeCaseId, cases],
  );

  const selectedEntity = useMemo(
    () => bundle.entities.find((entity) => entity.id === selectedEntityId) ?? null,
    [bundle.entities, selectedEntityId],
  );

  const pendingProposals = pendingCount(bundle.proposals);

  const inspectorOpen =
    selectedEntityId !== null &&
    (view === "ontology" ||
      view === "workspace" ||
      view === "timeline" ||
      view === "graph" ||
      view === "map" ||
      view === "triad" ||
      view === "ach" ||
      view === "oql" ||
      view === "intel" ||
      view === "dossier" ||
      view === "briefing" ||
      view === "snapshots" ||
      view === "playbooks" ||
      view === "proposals" ||
      view === "resolution" ||
      view === "governance");

  const openGovernanceTab = useCallback((tab: GovernanceTab) => {
    setGovernanceTab(tab);
    setGovernanceTabToken((value) => value + 1);
    setView("governance");
  }, []);

  const openMissionCase = useCallback(
    (investigationId: string, link: MissionControlDeepLink) => {
      setActiveCaseId(investigationId);
      if (link.kind === "governance") {
        openGovernanceTab(link.tab);
        return;
      }
      setView(link.view);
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
    [],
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

  const onPaletteSearchAll = useCallback(
    (query: string, signal: AbortSignal) => {
      if (!client) {
        return Promise.resolve({ hits: [] });
      }
      return client.searchAll(query, { limit: 15, signal });
    },
    [client],
  );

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
        active={view}
        onSelect={setView}
        pendingProposalCount={pendingProposals}
      />
      <div className="flex min-w-0 flex-1 flex-col">
        <TopBar
          cases={cases}
          activeCaseId={activeCaseId}
          onCaseChange={(id) => {
            setActiveCaseId(id);
            setSelectedEntityId(null);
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
        <div className="flex min-h-0 flex-1">
          <main className="min-w-0 flex-1" style={{ background: "transparent" }}>
            {loadError && (
              <div className="border-b px-4 py-2 text-[12px]" style={{ borderColor: "var(--border)", color: "var(--danger)" }}>
                {loadError}
              </div>
            )}
            {!activeInvestigation && view !== "mission" && view !== "cases" && view !== "collectors" && (
              <div className="flex h-full flex-col items-center justify-center gap-3 text-[12px]" style={{ color: "var(--text-muted)" }}>
                <div>No investigations found.</div>
                <button
                  type="button"
                  className="rounded-[3px] border px-3 py-1.5"
                  style={{ borderColor: "var(--accent)", color: "var(--accent)" }}
                  onClick={() => setAuthoringKind("case")}
                  data-testid="empty-new-case"
                >
                  + New Case
                </button>
              </div>
            )}
            {view === "mission" && (
              <MissionControlView client={client} onOpenCase={openMissionCase} />
            )}
            {view === "collectors" && (
              <CollectorStudio
                client={client}
                caseId={activeInvestigation?.id ?? null}
                caseMarking={activeInvestigation?.marking}
                onOpenPlaybooks={() => {
                  setView("playbooks");
                }}
              />
            )}
            {view === "cases" && (
              <CaseArchiveStudio
                client={client}
                cases={cases}
                activeCaseId={activeCaseId}
                caseMarking={activeInvestigation?.marking}
                onActivateCase={(id) => {
                  setActiveCaseId(id);
                  setSelectedEntityId(null);
                }}
                onCasesChanged={reloadCases}
              />
            )}
            {activeInvestigation && view === "workspace" && (
              <OverviewView
                client={client}
                investigation={activeInvestigation}
                entities={bundle.entities}
                relationships={bundle.relationships}
                sourcesCount={bundle.sources.length}
                findings={bundle.findings}
                eventsCount={bundle.events.length}
                hypothesesCount={bundle.hypothesesCount}
                audit={bundle.audit}
                verify={verify}
                onVerified={setVerify}
                onOpenOntology={() => setView("ontology")}
                onOpenAudit={() => setView("audit")}
              />
            )}
            {activeInvestigation && view === "ontology" && (
              <OntologyView
                client={client}
                caseId={activeInvestigation.id}
                entities={bundle.entities}
                relationships={bundle.relationships}
                sources={bundle.sources}
                findings={bundle.findings}
                events={bundle.events}
                selectedEntityId={selectedEntityId}
                onSelectEntity={setSelectedEntityId}
              />
            )}
            {activeInvestigation && view === "timeline" && (
              <CaseTimelineStudio
                client={client}
                caseId={activeInvestigation.id}
                caseMarking={activeInvestigation.marking}
                entities={bundle.entities}
                onSelectEntity={setSelectedEntityId}
                onOpenInGraph={(entityId) => {
                  setSelectedEntityId(entityId);
                  setView("graph");
                  setSearchAroundRequest({ entityId });
                  setFitRequestToken((value) => value + 1);
                }}
                onHighlightInGraph={(entityIds) => {
                  if (entityIds.length === 0) {
                    return;
                  }
                  setSelectedEntityId(entityIds[0] ?? null);
                  setView("graph");
                  setOqlHighlightRequest({ entityIds });
                  setFitRequestToken((value) => value + 1);
                }}
                onInspectGraphAsOf={(iso) => {
                  setGraphAsOf(iso);
                  setView("graph");
                }}
              />
            )}
            {activeInvestigation && view === "audit" && (
              <AuditView
                entries={bundle.audit}
                verify={verify}
                onVerify={async () => {
                  const report = await client.verifyAudit(activeInvestigation.id);
                  setVerify(report);
                }}
              />
            )}
            {activeInvestigation && view === "graph" && (
              <GraphWorkbench
                client={client}
                caseId={activeInvestigation.id}
                caseName={activeInvestigation.name}
                caseMarking={activeInvestigation.marking}
                entities={bundle.entities}
                relationships={bundle.relationships}
                events={bundle.events}
                selectedEntityId={selectedEntityId}
                onSelectEntity={setSelectedEntityId}
                pathSourceId={pathSourceId}
                pathTargetId={pathTargetId}
                onPathSource={setPathSourceId}
                onPathTarget={setPathTargetId}
                egoDiffRequest={egoDiffRequest}
                onEgoDiffRequestConsumed={() => setEgoDiffRequest(null)}
                searchAroundRequest={searchAroundRequest}
                onSearchAroundRequestConsumed={() => setSearchAroundRequest(null)}
                oqlHighlightRequest={oqlHighlightRequest}
                onOqlHighlightRequestConsumed={() => setOqlHighlightRequest(null)}
                externalOverlayToggle={externalOverlayToggle}
                onExternalOverlayToggleConsumed={() => setExternalOverlayToggle(null)}
                fitRequestToken={fitRequestToken}
                initialAsOf={graphAsOf}
                onInitialAsOfConsumed={() => setGraphAsOf(null)}
                onAddEntity={() => setAuthoringKind("entity")}
                onAddRelationship={() => {
                  setRelationshipPrefill(null);
                  setAuthoringKind("relationship");
                }}
                onAuthorSuggestedLink={(request) => {
                  setRelationshipPrefill({
                    fromId: request.fromId,
                    toId: request.toId,
                    provenance: request.provenance,
                  });
                  setAuthoringKind("relationship");
                }}
                onOpenObjectExplorer={(entityId) => {
                  setSelectedEntityId(entityId);
                  setView("ontology");
                }}
                onOpenTimeline={(entityId) => {
                  setSelectedEntityId(entityId);
                  setView("timeline");
                }}
              />
            )}
            {activeInvestigation && view === "map" && (
              <GeoMapStudio
                client={client}
                caseId={activeInvestigation.id}
                caseMarking={activeInvestigation.marking}
                onOpenInspector={(entityId) => {
                  setSelectedEntityId(entityId);
                }}
                onFocusInGraph={(entityId) => {
                  setSelectedEntityId(entityId);
                  setView("graph");
                  setSearchAroundRequest({ entityId });
                  setFitRequestToken((value) => value + 1);
                }}
              />
            )}
            {activeInvestigation && view === "triad" && (
              <TriadWorkspace
                client={client}
                caseId={activeInvestigation.id}
                caseName={activeInvestigation.name}
                caseMarking={activeInvestigation.marking}
                entities={bundle.entities}
                relationships={bundle.relationships}
                events={bundle.events}
                findings={bundle.findings}
                sources={bundle.sources}
                onSelectEntity={setSelectedEntityId}
                onExpandView={(next) => {
                  setView(next);
                  if (next === "graph" && selectedEntityId) {
                    setSearchAroundRequest({ entityId: selectedEntityId });
                    setFitRequestToken((value) => value + 1);
                  }
                }}
              />
            )}
            {activeInvestigation && view === "ach" && (
              <AchCorroborationStudio
                client={client}
                caseId={activeInvestigation.id}
                caseMarking={activeInvestigation.marking}
                entities={bundle.entities}
                sources={bundle.sources}
                findings={bundle.findings}
                events={bundle.events}
                onSelectEntity={setSelectedEntityId}
                onOpenInGraph={(entityId) => {
                  setSelectedEntityId(entityId);
                  setView("graph");
                  setSearchAroundRequest({ entityId });
                  setFitRequestToken((value) => value + 1);
                }}
              />
            )}
            {activeInvestigation && view === "oql" && (
              <OqlStudio
                client={client}
                caseId={activeInvestigation.id}
                entities={bundle.entities}
                initialQuery={oqlPrefillQuery}
                initialQueryToken={oqlPrefillToken}
                onSelectEntity={setSelectedEntityId}
                onOpenInGraph={(entityId) => {
                  setSelectedEntityId(entityId);
                  setView("graph");
                  setSearchAroundRequest({ entityId });
                  setFitRequestToken((value) => value + 1);
                }}
                onHighlightInGraph={(entityIds) => {
                  if (entityIds.length === 0) {
                    return;
                  }
                  setSelectedEntityId(entityIds[0] ?? null);
                  setView("graph");
                  setOqlHighlightRequest({ entityIds });
                  setFitRequestToken((value) => value + 1);
                }}
              />
            )}
            {activeInvestigation && view === "intel" && (
              <IntelWorkbench
                client={client}
                caseId={activeInvestigation.id}
                entities={bundle.entities}
                caseMarking={activeInvestigation.marking}
                onSelectEntity={setSelectedEntityId}
                onJumpToEntity={({ investigationId, entityId }) => {
                  setActiveCaseId(investigationId);
                  setSelectedEntityId(entityId);
                  setView("ontology");
                }}
                onOpenInGraph={(entityId) => {
                  setSelectedEntityId(entityId);
                  setView("graph");
                  setSearchAroundRequest({ entityId });
                }}
                onHighlightInGraph={(entityIds) => {
                  if (entityIds.length === 0) {
                    return;
                  }
                  setSelectedEntityId(entityIds[0] ?? null);
                  setView("graph");
                  setOqlHighlightRequest({ entityIds });
                  setFitRequestToken((value) => value + 1);
                }}
                onOpenHypotheses={() => {
                  setView("ach");
                }}
              />
            )}
            {activeInvestigation && view === "dossier" && (
              <DossierComposer
                client={client}
                caseId={activeInvestigation.id}
                caseName={activeInvestigation.name}
                caseMarking={activeInvestigation.marking}
                caseUpdatedAt={activeInvestigation.updated_at}
                entities={bundle.entities}
                findings={bundle.findings}
                events={bundle.events}
                sources={bundle.sources}
                verify={verify}
                onSelectEntity={setSelectedEntityId}
              />
            )}
            {activeInvestigation && view === "briefing" && (
              <BriefingStudioView
                client={client}
                caseId={activeInvestigation.id}
                caseName={activeInvestigation.name}
                caseMarking={activeInvestigation.marking}
                entities={bundle.entities}
                onSelectEntity={setSelectedEntityId}
              />
            )}
            {activeInvestigation && view === "snapshots" && (
              <SnapshotDeltaStudio
                client={client}
                caseId={activeInvestigation.id}
                caseMarking={activeInvestigation.marking}
                onSelectEntity={setSelectedEntityId}
                onOpenInGraph={(entityId) => {
                  setSelectedEntityId(entityId);
                  setView("graph");
                  setSearchAroundRequest({ entityId });
                }}
              />
            )}
            {activeInvestigation && view === "playbooks" && (
              <PlaybookStudio
                client={client}
                caseId={activeInvestigation.id}
                caseMarking={activeInvestigation.marking}
                entities={bundle.entities}
                onSelectEntity={setSelectedEntityId}
                onOpenInGraph={(entityId) => {
                  setSelectedEntityId(entityId);
                  setView("graph");
                  setSearchAroundRequest({ entityId });
                }}
              />
            )}
            {activeInvestigation && view === "resolution" && (
              <ResolutionStudio
                client={client}
                caseId={activeInvestigation.id}
                caseMarking={activeInvestigation.marking}
                onSelectEntity={setSelectedEntityId}
                onOpenInGraph={(entityId) => {
                  setSelectedEntityId(entityId);
                  setView("graph");
                  setSearchAroundRequest({ entityId });
                }}
                onOpenMergeLedger={() => openGovernanceTab("merges")}
              />
            )}
            {activeInvestigation && view === "proposals" && (
              <ProposalStudio
                client={client}
                caseId={activeInvestigation.id}
                caseMarking={activeInvestigation.marking}
                refreshToken={proposalReloadToken}
                onChanged={refreshActiveCase}
                onSelectEntity={setSelectedEntityId}
                onOpenInGraph={(entityId) => {
                  setSelectedEntityId(entityId);
                  setView("graph");
                  setSearchAroundRequest({ entityId });
                }}
              />
            )}
            {activeInvestigation && view === "views" && (
              <ViewsStudio
                client={client}
                caseId={activeInvestigation.id}
                caseMarking={activeInvestigation.marking}
                onSelectEntity={setSelectedEntityId}
                onOpenInGraph={(entityId) => {
                  setSelectedEntityId(entityId);
                  setView("graph");
                  setSearchAroundRequest({ entityId });
                  setFitRequestToken((value) => value + 1);
                }}
                onHighlightInGraph={(entityIds) => {
                  if (entityIds.length === 0) {
                    return;
                  }
                  setSelectedEntityId(entityIds[0] ?? null);
                  setView("graph");
                  setOqlHighlightRequest({ entityIds });
                  setFitRequestToken((value) => value + 1);
                }}
                onOpenInOql={(query) => {
                  setOqlPrefillQuery(query);
                  setOqlPrefillToken((value) => value + 1);
                  setView("oql");
                }}
                onOpenTimeline={() => {
                  setView("timeline");
                }}
              />
            )}
            {activeInvestigation && view === "stix" && (
              <StixInteropStudio
                client={client}
                caseId={activeInvestigation.id}
                caseMarking={activeInvestigation.marking}
                onSelectEntity={setSelectedEntityId}
                onOpenInGraph={(entityId) => {
                  setSelectedEntityId(entityId);
                  setView("graph");
                  setSearchAroundRequest({ entityId });
                }}
              />
            )}
            {activeInvestigation && view === "governance" && (
              <GovernanceStudio
                client={client}
                caseId={activeInvestigation.id}
                caseName={activeInvestigation.name}
                caseMarking={activeInvestigation.marking}
                onSelectEntity={setSelectedEntityId}
                initialTab={governanceTab}
                tabRequestToken={governanceTabToken}
              />
            )}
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
          />
        </div>
      </div>

      <CommandPalette
        open={paletteOpen}
        onClose={closePalette}
        cases={cases}
        onNavigate={setView}
        onSelectCase={(id) => {
          setActiveCaseId(id);
          setSelectedEntityId(null);
        }}
        searchAll={onPaletteSearchAll}
        onSelectGlobalHit={(hit) => {
          const next = resolveGlobalHitNavigation(hit);
          setActiveCaseId(next.caseId);
          setSelectedEntityId(next.selectedEntityId);
          setView(next.view);
        }}
        graphActions={graphPaletteActions}
        governanceActions={governancePaletteActions}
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
