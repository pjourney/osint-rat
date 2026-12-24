import {
  useCallback,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import type { ApiClient } from "../../api/client";
import type {
  BridgesReport,
  CentralityReport,
  CommunityReport,
  CyclesReport,
  Entity,
  GraphPath,
  Marking,
  MotifsReport,
  ShortestPathsReport,
} from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import {
  ANALYTICS_PANEL_OPTIONS,
  CENTRALITY_METRIC_OPTIONS,
  MARKING_CEILING_OPTIONS,
  bridgeEntityIds,
  collectMotifEntries,
  communityEntityIds,
  computeAnalyticsTelemetry,
  createInitialAnalyticsUiState,
  entityDisplayLabel,
  formatMetricValue,
  motifKindLabel,
  pathEntityIds,
  rankKeyPlayers,
  selectAnalyticsCommunity,
  setAnalyticsMaxMarking,
  setAnalyticsMetric,
  setAnalyticsPanel,
  setAnalyticsPathDirected,
  setAnalyticsPathFrom,
  setAnalyticsPathTo,
  summarizeCommunities,
  type CentralityMetric,
} from "./analyticsState";

type Props = {
  client: ApiClient;
  caseId: string;
  entities: Entity[];
  caseMarking?: Marking;
  onSelectEntity: (entityId: string) => void;
  onOpenInGraph?: (entityId: string) => void;
  onHighlightInGraph?: (entityIds: string[]) => void;
};

function TelemetryTile({
  label,
  value,
  testId,
}: {
  label: string;
  value: string | number;
  testId: string;
}) {
  return (
    <div
      className="rounded-[3px] border px-3 py-2"
      style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      data-testid={testId}
    >
      <div
        className="text-[10px] font-semibold uppercase tracking-wider"
        style={{ color: "var(--text-faint)" }}
      >
        {label}
      </div>
      <div className="mt-1 mono text-[15px] font-semibold">{value}</div>
    </div>
  );
}

function Control({ label, children }: { label: string; children: ReactNode }) {
  return (
    <label className="flex flex-col gap-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
      <span className="text-[10px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
        {label}
      </span>
      {children}
    </label>
  );
}

export function GraphAnalyticsStudio({
  client,
  caseId,
  entities,
  caseMarking = "tlp:clear",
  onSelectEntity,
  onOpenInGraph,
  onHighlightInGraph,
}: Props) {
  const [ui, setUi] = useState(() => createInitialAnalyticsUiState(caseMarking));
  const [centrality, setCentrality] = useState<CentralityReport | null>(null);
  const [communities, setCommunities] = useState<CommunityReport | null>(null);
  const [bridges, setBridges] = useState<BridgesReport | null>(null);
  const [motifs, setMotifs] = useState<MotifsReport | null>(null);
  const [cycles, setCycles] = useState<CyclesReport | null>(null);
  const [pathReport, setPathReport] = useState<ShortestPathsReport | null>(null);
  const [pathError, setPathError] = useState<string | null>(null);
  const [pathBusy, setPathBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const entityById = useMemo(() => {
    const map = new Map<string, Entity>();
    for (const entity of entities) {
      map.set(entity.id, entity);
    }
    return map;
  }, [entities]);

  const resolveLabel = useCallback(
    (entityId: string) => {
      const entity = entityById.get(entityId);
      if (!entity) {
        return entityId.slice(0, 8);
      }
      return entity.label?.trim() || entity.value;
    },
    [entityById],
  );

  const reload = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const [centralityReport, communitiesReport, bridgesReport, motifsReport, cyclesReport] =
        await Promise.all([
          client.graphCentrality(caseId, {
            top: 50,
            maxMarking: ui.maxMarking,
          }),
          client.graphCommunities(caseId, {
            minSize: 1,
            maxMarking: ui.maxMarking,
          }),
          client.graphBridges(caseId, { maxMarking: ui.maxMarking }),
          client.graphMotifs(caseId, { limit: 25, maxMarking: ui.maxMarking }),
          client.graphCycles(caseId, { limit: 25, maxMarking: ui.maxMarking }),
        ]);
      setCentrality(centralityReport);
      setCommunities(communitiesReport);
      setBridges(bridgesReport);
      setMotifs(motifsReport);
      setCycles(cyclesReport);
    } catch (err) {
      setError(err instanceof Error ? err.message : "graph analytics failed");
    } finally {
      setBusy(false);
    }
  }, [caseId, client, ui.maxMarking]);

  useEffect(() => {
    void reload();
  }, [reload]);

  const rankedPlayers = useMemo(
    () => rankKeyPlayers(centrality, ui.metric, bridges),
    [bridges, centrality, ui.metric],
  );
  const communitySummaries = useMemo(
    () => summarizeCommunities(communities),
    [communities],
  );
  const motifEntries = useMemo(
    () => collectMotifEntries(motifs, cycles),
    [cycles, motifs],
  );
  const telemetry = useMemo(
    () =>
      computeAnalyticsTelemetry({
        centrality,
        communities,
        bridges,
        motifs,
        cycles,
        metric: ui.metric,
        maxMarking: ui.maxMarking,
      }),
    [bridges, centrality, communities, cycles, motifs, ui.maxMarking, ui.metric],
  );

  const openEntity = useCallback(
    (entityId: string) => {
      onSelectEntity(entityId);
    },
    [onSelectEntity],
  );

  const openInGraph = useCallback(
    (entityId: string) => {
      if (onOpenInGraph) {
        onOpenInGraph(entityId);
        return;
      }
      onSelectEntity(entityId);
    },
    [onOpenInGraph, onSelectEntity],
  );

  const highlightIds = useCallback(
    (entityIds: string[]) => {
      if (entityIds.length === 0) {
        return;
      }
      if (onHighlightInGraph) {
        onHighlightInGraph(entityIds);
        return;
      }
      openInGraph(entityIds[0]!);
    },
    [onHighlightInGraph, openInGraph],
  );

  const runPathSearch = useCallback(async () => {
    if (!ui.pathFromId || !ui.pathToId) {
      setPathError("Select Entity A and Entity B.");
      return;
    }
    setPathBusy(true);
    setPathError(null);
    try {
      const report = await client.graphPath(caseId, ui.pathFromId, ui.pathToId, {
        directed: ui.pathDirected,
        maxMarking: ui.maxMarking,
      });
      setPathReport(report);
    } catch (err) {
      setPathReport(null);
      setPathError(err instanceof Error ? err.message : "path search failed");
    } finally {
      setPathBusy(false);
    }
  }, [
    caseId,
    client,
    ui.maxMarking,
    ui.pathDirected,
    ui.pathFromId,
    ui.pathToId,
  ]);

  return (
    <div className="space-y-4" data-testid="graph-analytics-studio">
      <div
        className="rounded-[3px] border px-3 py-2 text-[11px]"
        style={{
          borderColor: "var(--border)",
          background: "var(--bg-1)",
          color: "var(--text-muted)",
        }}
        data-testid="analytics-analytical-banner"
      >
        Structural analytics · pure graph algorithms · TLP ceiling honored · never probes · never
        auto-links · never merges · provenance preserved
      </div>

      <section
        className="grid gap-2 rounded-[3px] border px-3 py-3 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-6"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
        data-testid="analytics-telemetry"
      >
        <TelemetryTile label="Nodes" value={telemetry.nodeCount} testId="analytics-telemetry-nodes" />
        <TelemetryTile label="Edges" value={telemetry.edgeCount} testId="analytics-telemetry-edges" />
        <TelemetryTile
          label="Top key player"
          value={telemetry.topKeyPlayer}
          testId="analytics-telemetry-top"
        />
        <TelemetryTile
          label="Communities"
          value={telemetry.communityCount}
          testId="analytics-telemetry-communities"
        />
        <TelemetryTile
          label="Bridges / articulations"
          value={`${telemetry.bridgeCount} / ${telemetry.articulationCount}`}
          testId="analytics-telemetry-bridges"
        />
        <TelemetryTile
          label="Motifs & cycles"
          value={telemetry.motifCount}
          testId="analytics-telemetry-motifs"
        />
      </section>

      <section
        className="flex flex-wrap items-end gap-3 rounded-[3px] border px-3 py-3"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
        data-testid="analytics-controls"
      >
        <Control label="TLP Ceiling">
          <div className="flex items-center gap-2">
            <select
              value={ui.maxMarking}
              onChange={(event) =>
                setUi((state) => setAnalyticsMaxMarking(state, event.target.value as Marking))
              }
              className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
              style={{ borderColor: "var(--border)", minWidth: 140 }}
              data-testid="analytics-ceiling"
            >
              {MARKING_CEILING_OPTIONS.map((marking) => (
                <option key={marking} value={marking}>
                  {marking.toUpperCase()}
                </option>
              ))}
            </select>
            <MarkingPill marking={ui.maxMarking} />
          </div>
        </Control>
        <Control label="Panel">
          <div className="flex gap-1" data-testid="analytics-panels">
            {ANALYTICS_PANEL_OPTIONS.map((option) => (
              <button
                key={option.value}
                type="button"
                className="rounded-[3px] border px-2.5 py-1 text-[11px]"
                style={{
                  borderColor: ui.panel === option.value ? "var(--accent)" : "var(--border)",
                  background: ui.panel === option.value ? "var(--accent-soft)" : "transparent",
                }}
                onClick={() => setUi((state) => setAnalyticsPanel(state, option.value))}
                data-testid={`analytics-panel-${option.value}`}
              >
                {option.label}
              </button>
            ))}
          </div>
        </Control>
        <button
          type="button"
          className="rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          onClick={() => void reload()}
          disabled={busy}
          data-testid="analytics-refresh"
        >
          {busy ? "Loading…" : "Refresh"}
        </button>
      </section>

      {error && (
        <div
          className="rounded-[3px] border px-3 py-2 text-[12px]"
          style={{ borderColor: "var(--border)", color: "var(--danger)" }}
          data-testid="analytics-error"
        >
          {error}
        </div>
      )}

      {ui.panel === "players" && (
        <KeyPlayersPanel
          metric={ui.metric}
          onMetricChange={(metric) => setUi((state) => setAnalyticsMetric(state, metric))}
          ranked={rankedPlayers}
          onInspect={openEntity}
          onOpenInGraph={openInGraph}
        />
      )}

      {ui.panel === "paths" && (
        <PathsBridgesPanel
          entities={entities}
          pathFromId={ui.pathFromId}
          pathToId={ui.pathToId}
          pathDirected={ui.pathDirected}
          pathReport={pathReport}
          pathError={pathError}
          pathBusy={pathBusy}
          bridges={bridges}
          resolveLabel={resolveLabel}
          onPathFrom={(id) => setUi((state) => setAnalyticsPathFrom(state, id))}
          onPathTo={(id) => setUi((state) => setAnalyticsPathTo(state, id))}
          onPathDirected={(directed) =>
            setUi((state) => setAnalyticsPathDirected(state, directed))
          }
          onRunPath={() => void runPathSearch()}
          onHighlight={highlightIds}
          onInspect={openEntity}
        />
      )}

      {ui.panel === "communities" && (
        <CommunitiesMotifsPanel
          summaries={communitySummaries}
          selectedCommunityId={ui.selectedCommunityId}
          motifEntries={motifEntries}
          modularity={communities?.modularity ?? null}
          onSelectCommunity={(id) => setUi((state) => selectAnalyticsCommunity(state, id))}
          onHighlight={highlightIds}
          onInspect={openEntity}
        />
      )}
    </div>
  );
}

function KeyPlayersPanel({
  metric,
  onMetricChange,
  ranked,
  onInspect,
  onOpenInGraph,
}: {
  metric: CentralityMetric;
  onMetricChange: (metric: CentralityMetric) => void;
  ranked: ReturnType<typeof rankKeyPlayers>;
  onInspect: (entityId: string) => void;
  onOpenInGraph: (entityId: string) => void;
}) {
  return (
    <section className="space-y-3" data-testid="analytics-players-pane">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="text-[13px] font-semibold tracking-tight">Key Players · Centrality</h2>
        <select
          value={metric}
          onChange={(event) => onMetricChange(event.target.value as CentralityMetric)}
          className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          data-testid="analytics-metric"
        >
          {CENTRALITY_METRIC_OPTIONS.map((option) => (
            <option key={option.value} value={option.value}>
              {option.label}
            </option>
          ))}
        </select>
      </div>
      {ranked.length === 0 ? (
        <div className="text-[12px]" style={{ color: "var(--text-muted)" }}>
          No centrality ranks under this ceiling.
        </div>
      ) : (
        <div className="space-y-1" data-testid="analytics-leaderboard">
          {ranked.map((row) => (
            <article
              key={row.entity.entity_id}
              className="rounded-[3px] border px-3 py-2"
              style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
              data-testid={`analytics-player-${row.entity.entity_id}`}
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                      #{row.rank}
                    </span>
                    <span className="text-[12px] font-medium">
                      {row.entity.reference} · {entityDisplayLabel(row.entity)}
                    </span>
                    <span className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                      {row.entity.kind}
                    </span>
                    {row.isArticulation && (
                      <span
                        className="rounded-[2px] border px-1.5 py-0.5 text-[10px]"
                        style={{ borderColor: "var(--warn)", color: "var(--warn)" }}
                        data-testid={`analytics-articulation-badge-${row.entity.entity_id}`}
                      >
                        Articulation
                      </span>
                    )}
                    {row.bridgeCount > 0 && (
                      <span
                        className="rounded-[2px] border px-1.5 py-0.5 text-[10px]"
                        style={{ borderColor: "var(--accent)", color: "var(--accent)" }}
                        data-testid={`analytics-bridge-badge-${row.entity.entity_id}`}
                      >
                        Bridge×{row.bridgeCount}
                      </span>
                    )}
                  </div>
                  <div className="mt-1.5 flex items-center gap-2">
                    <div
                      className="h-1.5 flex-1 overflow-hidden rounded-[2px]"
                      style={{ background: "var(--bg-3)" }}
                    >
                      <div
                        className="h-full rounded-[2px]"
                        style={{
                          width: `${row.barPercent}%`,
                          background: "var(--accent)",
                        }}
                        data-testid={`analytics-bar-${row.entity.entity_id}`}
                      />
                    </div>
                    <span className="mono text-[11px]" style={{ color: "var(--text-muted)" }}>
                      {formatMetricValue(row.metricValue, metric)}
                    </span>
                  </div>
                </div>
                <div className="flex gap-1">
                  <button
                    type="button"
                    className="rounded-[3px] border px-2 py-1 text-[11px]"
                    style={{ borderColor: "var(--border)" }}
                    onClick={() => onInspect(row.entity.entity_id)}
                    data-testid={`analytics-inspect-${row.entity.entity_id}`}
                  >
                    Inspect
                  </button>
                  <button
                    type="button"
                    className="rounded-[3px] border px-2 py-1 text-[11px]"
                    style={{ borderColor: "var(--accent)", color: "var(--accent)" }}
                    onClick={() => onOpenInGraph(row.entity.entity_id)}
                    data-testid={`analytics-graph-${row.entity.entity_id}`}
                  >
                    Open in Graph
                  </button>
                </div>
              </div>
            </article>
          ))}
        </div>
      )}
    </section>
  );
}

function PathsBridgesPanel({
  entities,
  pathFromId,
  pathToId,
  pathDirected,
  pathReport,
  pathError,
  pathBusy,
  bridges,
  resolveLabel,
  onPathFrom,
  onPathTo,
  onPathDirected,
  onRunPath,
  onHighlight,
  onInspect,
}: {
  entities: Entity[];
  pathFromId: string;
  pathToId: string;
  pathDirected: boolean;
  pathReport: ShortestPathsReport | null;
  pathError: string | null;
  pathBusy: boolean;
  bridges: BridgesReport | null;
  resolveLabel: (entityId: string) => string;
  onPathFrom: (id: string) => void;
  onPathTo: (id: string) => void;
  onPathDirected: (directed: boolean) => void;
  onRunPath: () => void;
  onHighlight: (entityIds: string[]) => void;
  onInspect: (entityId: string) => void;
}) {
  const primaryPath: GraphPath | null = pathReport?.paths[0] ?? null;

  return (
    <section className="space-y-4" data-testid="analytics-paths-pane">
      <div
        className="rounded-[3px] border px-3 py-3"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      >
        <h2 className="text-[13px] font-semibold tracking-tight">Shortest Path</h2>
        <div className="mt-3 flex flex-wrap items-end gap-3">
          <Control label="Entity A">
            <select
              value={pathFromId}
              onChange={(event) => onPathFrom(event.target.value)}
              className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
              style={{ borderColor: "var(--border)", minWidth: 180 }}
              data-testid="analytics-path-from"
            >
              <option value="">Select…</option>
              {entities.map((entity) => (
                <option key={entity.id} value={entity.id}>
                  E-{entity.seq} · {entity.label || entity.value}
                </option>
              ))}
            </select>
          </Control>
          <Control label="Entity B">
            <select
              value={pathToId}
              onChange={(event) => onPathTo(event.target.value)}
              className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
              style={{ borderColor: "var(--border)", minWidth: 180 }}
              data-testid="analytics-path-to"
            >
              <option value="">Select…</option>
              {entities.map((entity) => (
                <option key={entity.id} value={entity.id}>
                  E-{entity.seq} · {entity.label || entity.value}
                </option>
              ))}
            </select>
          </Control>
          <label className="flex items-center gap-2 text-[11px]" style={{ color: "var(--text-muted)" }}>
            <input
              type="checkbox"
              checked={pathDirected}
              onChange={(event) => onPathDirected(event.target.checked)}
              data-testid="analytics-path-directed"
            />
            Directed
          </label>
          <button
            type="button"
            className="rounded-[3px] border px-3 py-1.5 text-[11px]"
            style={{ borderColor: "var(--accent)", color: "var(--accent)" }}
            onClick={onRunPath}
            disabled={pathBusy}
            data-testid="analytics-path-run"
          >
            {pathBusy ? "Searching…" : "Find path"}
          </button>
        </div>
        {pathError && (
          <div className="mt-2 text-[12px]" style={{ color: "var(--danger)" }} data-testid="analytics-path-error">
            {pathError}
          </div>
        )}
        {pathReport && (
          <div className="mt-3 space-y-2" data-testid="analytics-path-result">
            {(pathReport.paths.length === 0 || !primaryPath) && (
              <div className="text-[12px]" style={{ color: "var(--text-muted)" }}>
                No path within hop budget.
              </div>
            )}
            {primaryPath && (
              <>
                <div className="flex flex-wrap items-center gap-2">
                  <span className="mono text-[11px]" style={{ color: "var(--text-muted)" }}>
                    {primaryPath.hops} hop{primaryPath.hops === 1 ? "" : "s"} ·{" "}
                    {pathReport.paths.length} path{pathReport.paths.length === 1 ? "" : "s"}
                  </span>
                  <button
                    type="button"
                    className="rounded-[3px] border px-2 py-1 text-[11px]"
                    style={{ borderColor: "var(--accent)", color: "var(--accent)" }}
                    onClick={() => onHighlight(pathEntityIds(primaryPath))}
                    data-testid="analytics-highlight-path"
                  >
                    Highlight Path in Graph
                  </button>
                </div>
                <div className="flex flex-wrap items-center gap-1" data-testid="analytics-path-chips">
                  {primaryPath.entity_ids.map((entityId, index) => {
                    const step = primaryPath.steps[index];
                    return (
                      <span key={`${entityId}-${index}`} className="flex items-center gap-1">
                        <button
                          type="button"
                          className="rounded-[2px] border px-1.5 py-0.5 text-[11px] hover:underline"
                          style={{ borderColor: "var(--border)", color: "var(--accent)" }}
                          onClick={() => onInspect(entityId)}
                          data-testid={`analytics-path-chip-${entityId}`}
                        >
                          {resolveLabel(entityId)}
                        </button>
                        {step && (
                          <span className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                            —{step.relationship_kind}→
                          </span>
                        )}
                      </span>
                    );
                  })}
                </div>
              </>
            )}
          </div>
        )}
      </div>

      <div
        className="rounded-[3px] border px-3 py-3"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
        data-testid="analytics-bridges-list"
      >
        <h2 className="text-[13px] font-semibold tracking-tight">
          Structural Bridges & Articulation Points
        </h2>
        <div className="mt-3 space-y-2">
          {(bridges?.bridges ?? []).length === 0 &&
            (bridges?.articulation_points ?? []).length === 0 && (
              <div className="text-[12px]" style={{ color: "var(--text-muted)" }}>
                No bridges or articulation points under this ceiling.
              </div>
            )}
          {(bridges?.bridges ?? []).map((bridge) => (
            <div
              key={bridge.relationship_id}
              className="flex flex-wrap items-center justify-between gap-2 border-t pt-2"
              style={{ borderColor: "var(--border)" }}
              data-testid={`analytics-bridge-${bridge.relationship_id}`}
            >
              <div className="text-[12px]">
                <span className="font-medium">
                  {resolveLabel(bridge.from_id)} ↔ {resolveLabel(bridge.to_id)}
                </span>
                <span className="mono ml-2 text-[10px]" style={{ color: "var(--text-faint)" }}>
                  {bridge.relationship_kind} · split {bridge.split_sizes[0]}/{bridge.split_sizes[1]}
                </span>
              </div>
              <button
                type="button"
                className="rounded-[3px] border px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--accent)", color: "var(--accent)" }}
                onClick={() => onHighlight(bridgeEntityIds(bridge))}
                data-testid={`analytics-highlight-bridge-${bridge.relationship_id}`}
              >
                Highlight Bridge in Graph
              </button>
            </div>
          ))}
          {(bridges?.articulation_points ?? []).map((point) => (
            <div
              key={point.entity_id}
              className="flex flex-wrap items-center justify-between gap-2 border-t pt-2"
              style={{ borderColor: "var(--border)" }}
              data-testid={`analytics-articulation-${point.entity_id}`}
            >
              <div className="text-[12px]">
                <span className="font-medium">{point.value || resolveLabel(point.entity_id)}</span>
                <span className="mono ml-2 text-[10px]" style={{ color: "var(--text-faint)" }}>
                  articulation · deg {point.degree} · splits {point.components_created}
                </span>
              </div>
              <button
                type="button"
                className="rounded-[3px] border px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--accent)", color: "var(--accent)" }}
                onClick={() => onHighlight([point.entity_id])}
                data-testid={`analytics-highlight-articulation-${point.entity_id}`}
              >
                Highlight in Graph
              </button>
            </div>
          ))}
        </div>
      </div>
    </section>
  );
}

function CommunitiesMotifsPanel({
  summaries,
  selectedCommunityId,
  motifEntries,
  modularity,
  onSelectCommunity,
  onHighlight,
  onInspect,
}: {
  summaries: ReturnType<typeof summarizeCommunities>;
  selectedCommunityId: number | null;
  motifEntries: ReturnType<typeof collectMotifEntries>;
  modularity: number | null;
  onSelectCommunity: (id: number | null) => void;
  onHighlight: (entityIds: string[]) => void;
  onInspect: (entityId: string) => void;
}) {
  return (
    <section className="space-y-4" data-testid="analytics-communities-pane">
      <div>
        <div className="mb-2 flex flex-wrap items-baseline justify-between gap-2">
          <h2 className="text-[13px] font-semibold tracking-tight">Communities</h2>
          {modularity !== null && (
            <span className="mono text-[11px]" style={{ color: "var(--text-muted)" }}>
              modularity {modularity.toFixed(3)}
            </span>
          )}
        </div>
        {summaries.length === 0 ? (
          <div className="text-[12px]" style={{ color: "var(--text-muted)" }}>
            No communities under this ceiling.
          </div>
        ) : (
          <div className="grid gap-2 lg:grid-cols-2" data-testid="analytics-community-cards">
            {summaries.map((summary) => {
              const selected = selectedCommunityId === summary.community.id;
              return (
                <article
                  key={summary.community.id}
                  className="rounded-[3px] border px-3 py-3"
                  style={{
                    borderColor: selected ? "var(--accent)" : "var(--border)",
                    background: selected ? "var(--accent-soft)" : "var(--bg-1)",
                  }}
                  data-testid={`analytics-community-${summary.community.id}`}
                >
                  <div className="flex flex-wrap items-start justify-between gap-2">
                    <div>
                      <button
                        type="button"
                        className="text-left text-[12px] font-medium"
                        onClick={() => onSelectCommunity(summary.community.id)}
                      >
                        Community {summary.community.id}
                      </button>
                      <div className="mono mt-0.5 text-[10px]" style={{ color: "var(--text-faint)" }}>
                        {summary.memberCount} members · int {summary.community.internal_edges} ·
                        ext {summary.community.external_edges}
                      </div>
                      {summary.topHub && (
                        <div className="mt-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
                          Hub{" "}
                          <button
                            type="button"
                            className="hover:underline"
                            style={{ color: "var(--accent)" }}
                            onClick={() => onInspect(summary.topHub!.entityId)}
                          >
                            {summary.topHub.reference} · {summary.topHub.label}
                          </button>
                        </div>
                      )}
                      <div className="mt-1 flex flex-wrap gap-1">
                        {summary.kindBreakdown.map((entry) => (
                          <span
                            key={entry.kind}
                            className="rounded-[2px] border px-1.5 py-0.5 mono text-[10px]"
                            style={{ borderColor: "var(--border)", color: "var(--text-faint)" }}
                          >
                            {entry.kind}×{entry.count}
                          </span>
                        ))}
                      </div>
                    </div>
                    <button
                      type="button"
                      className="rounded-[3px] border px-2 py-1 text-[11px]"
                      style={{ borderColor: "var(--accent)", color: "var(--accent)" }}
                      onClick={() => onHighlight(communityEntityIds(summary))}
                      data-testid={`analytics-highlight-community-${summary.community.id}`}
                    >
                      Highlight Community in Graph
                    </button>
                  </div>
                  <div className="mt-2 flex flex-wrap gap-1">
                    {summary.community.members.slice(0, 12).map((member) => (
                      <button
                        key={member.entity_id}
                        type="button"
                        className="rounded-[2px] border px-1.5 py-0.5 text-[10px] hover:underline"
                        style={{ borderColor: "var(--border)", color: "var(--accent)" }}
                        onClick={() => onInspect(member.entity_id)}
                      >
                        {member.reference}
                      </button>
                    ))}
                    {summary.community.members.length > 12 && (
                      <span className="text-[10px]" style={{ color: "var(--text-faint)" }}>
                        +{summary.community.members.length - 12}
                      </span>
                    )}
                  </div>
                </article>
              );
            })}
          </div>
        )}
      </div>

      <div
        className="rounded-[3px] border px-3 py-3"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
        data-testid="analytics-motifs-list"
      >
        <h2 className="text-[13px] font-semibold tracking-tight">Motifs & Cycles</h2>
        <div className="mt-3 space-y-2">
          {motifEntries.length === 0 && (
            <div className="text-[12px]" style={{ color: "var(--text-muted)" }}>
              No motifs or cycles detected under this ceiling.
            </div>
          )}
          {motifEntries.map((entry) => (
            <div
              key={entry.key}
              className="flex flex-wrap items-center justify-between gap-2 border-t pt-2"
              style={{ borderColor: "var(--border)" }}
              data-testid={`analytics-motif-${entry.key}`}
            >
              <div>
                <div className="text-[12px] font-medium">
                  <span className="mono mr-2 text-[10px]" style={{ color: "var(--text-faint)" }}>
                    {motifKindLabel(entry.kind)}
                  </span>
                  {entry.title}
                </div>
                <div className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                  {entry.subtitle} · {entry.entityIds.length} entities
                </div>
              </div>
              <button
                type="button"
                className="rounded-[3px] border px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--accent)", color: "var(--accent)" }}
                onClick={() => onHighlight(entry.entityIds)}
                data-testid={`analytics-highlight-motif-${entry.key}`}
              >
                Highlight Subgraph in Graph
              </button>
            </div>
          ))}
        </div>
      </div>
    </section>
  );
}
