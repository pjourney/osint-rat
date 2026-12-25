import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { ApiClient } from "../../api/client";
import type { EgoNetworkView, Entity, Marking, Relationship } from "../../api/types";
import {
  DEFAULT_EGO_NETWORK_NODES,
  MAX_EGO_NETWORK_HOPS,
  MIN_EGO_NETWORK_HOPS,
  buildRadialEgoLayout,
  createInitialEgoNetworkState,
  downloadEgoNetworkExport,
  egoNetworkExportFilename,
  egoNetworkSelectorOptions,
  formatEgoNetworkCsv,
  formatEgoNetworkGraphMl,
  formatEgoNetworkJson,
  formatEgoNetworkMermaid,
  highestDegreeEntityId,
  inspectEgoNetworkNode,
  patchEgoNetworkState,
  recenterEgoNetwork,
  toEgoNetworkQuery,
  toggleListValue,
  truncateEgoLabel,
  type EgoNetworkUiState,
} from "./egoNetworkState";

type Props = {
  client: ApiClient;
  caseId: string;
  caseMarking?: Marking;
  asOf?: string;
  knownAt?: string;
  entities: Entity[];
  relationships: Relationship[];
  selectedEntityId: string | null;
  onSelectEntity: (entityId: string) => void;
  onOpenDossier360: (entityId: string) => void;
  onFindPaths: (entityId: string) => void;
  onOpenGraph: (entityId: string) => void;
};

const HOP_CHOICES = [1, 2, 3, 4] as const;
const NODE_CHOICES = [25, 50, 100, 200, 300] as const;
const PROVENANCE_CHOICES = ["collected", "external", "analyst", "agent"] as const;

export function EgoNetworkStudio({
  client,
  caseId,
  caseMarking = "tlp:clear",
  asOf = "",
  knownAt = "",
  entities,
  relationships,
  selectedEntityId,
  onSelectEntity,
  onOpenDossier360,
  onFindPaths,
  onOpenGraph,
}: Props) {
  const fallbackSeed = useMemo(
    () => highestDegreeEntityId(entities, relationships),
    [entities, relationships],
  );
  const [ui, setUi] = useState<EgoNetworkUiState>(() =>
    createInitialEgoNetworkState(selectedEntityId, fallbackSeed),
  );
  const [view, setView] = useState<EgoNetworkView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const didDefaultSeed = useRef(Boolean(selectedEntityId ?? fallbackSeed));

  const patch = useCallback((partial: Partial<EgoNetworkUiState>) => {
    setUi((current) => patchEgoNetworkState(current, partial));
  }, []);

  useEffect(() => {
    if (didDefaultSeed.current || ui.seedEntityId) {
      didDefaultSeed.current = didDefaultSeed.current || Boolean(ui.seedEntityId);
      return;
    }
    const nextSeed = selectedEntityId ?? fallbackSeed;
    if (nextSeed) {
      didDefaultSeed.current = true;
      patch({ seedEntityId: nextSeed, selectedNodeId: nextSeed });
    }
  }, [fallbackSeed, patch, selectedEntityId, ui.seedEntityId]);

  const selectorOptions = useMemo(
    () => egoNetworkSelectorOptions(entities, view?.visible_entities ?? null),
    [entities, view],
  );

  const load = useCallback(async () => {
    const query = toEgoNetworkQuery(ui, {
      markingCeiling: caseMarking,
      asOf: asOf.trim() || undefined,
      knownAt: knownAt.trim() || undefined,
    });
    if (!query || !ui.seedEntityId) {
      setView(null);
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const next = await client.getEgoNetworkStudio(caseId, ui.seedEntityId, query);
      setView(next);
    } catch (err) {
      setView(null);
      setError(err instanceof Error ? err.message : "ego-network extraction failed");
    } finally {
      setBusy(false);
    }
  }, [asOf, caseId, caseMarking, client, knownAt, ui]);

  useEffect(() => {
    void load();
  }, [load]);

  const layout = useMemo(() => (view ? buildRadialEgoLayout(view) : null), [view]);
  const positions = useMemo(() => {
    const map = new Map<string, { x: number; y: number }>();
    for (const node of layout?.nodes ?? []) {
      map.set(node.id, { x: node.x, y: node.y });
    }
    return map;
  }, [layout]);

  const inspectNode = (entityId: string) => {
    setUi((current) => inspectEgoNetworkNode(current, entityId));
    onSelectEntity(entityId);
  };

  const recenter = (entityId: string) => {
    setUi((current) => recenterEgoNetwork(current, entityId));
    onSelectEntity(entityId);
  };

  const selectedNode = view?.nodes.find((node) => node.entity_id === ui.selectedNodeId) ?? null;
  const bridgingIds = new Set((view?.bridging_neighbors ?? []).map((row) => row.entity_id));
  const frontierRows =
    view?.nodes.filter((node) => node.is_frontier && !bridgingIds.has(node.entity_id)) ?? [];

  return (
    <div className="flex h-full min-h-0 flex-col" data-testid="ego-network-studio">
      <div className="flex flex-wrap items-center gap-2 border-b px-4 py-2" style={{ borderColor: "var(--border)" }}>
        <div className="text-[13px] font-semibold">Ego-Network & N-Hop Subgraph Studio</div>
        <select
          className="rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
          value={ui.seedEntityId ?? ""}
          onChange={(event) => patch({ seedEntityId: event.target.value || null })}
          data-testid="ego-network-seed-selector"
        >
          <option value="">Select seed entity</option>
          {selectorOptions.map((option) => (
            <option key={option.id} value={option.id}>
              {option.label}
            </option>
          ))}
        </select>
        <div className="flex items-center gap-1" data-testid="ego-network-hops">
          {HOP_CHOICES.map((hop) => (
            <button
              key={hop}
              type="button"
              className="rounded-[3px] border px-2 py-1 text-[12px]"
              style={{
                borderColor: ui.hops === hop ? "var(--accent)" : "var(--border)",
                color: ui.hops === hop ? "var(--accent)" : "var(--text)",
              }}
              onClick={() => patch({ hops: hop })}
              data-testid={`ego-network-hop-${hop}`}
            >
              {hop}
            </button>
          ))}
        </div>
        <select
          className="rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
          value={ui.direction}
          onChange={(event) =>
            patch({ direction: event.target.value as EgoNetworkUiState["direction"] })
          }
          data-testid="ego-network-direction"
        >
          <option value="both">Both</option>
          <option value="outbound">Outbound</option>
          <option value="inbound">Inbound</option>
        </select>
        <select
          className="rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
          value={ui.maxNodes}
          onChange={(event) => patch({ maxNodes: Number(event.target.value) || DEFAULT_EGO_NETWORK_NODES })}
          data-testid="ego-network-max-nodes"
        >
          {NODE_CHOICES.map((value) => (
            <option key={value} value={value}>
              {value} nodes
            </option>
          ))}
        </select>
        {PROVENANCE_CHOICES.map((provenance) => (
          <button
            key={provenance}
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[11px]"
            style={{
              borderColor: ui.provenances.includes(provenance) ? "var(--accent)" : "var(--border)",
            }}
            onClick={() => patch({ provenances: toggleListValue(ui.provenances, provenance) })}
            data-testid={`ego-network-provenance-${provenance}`}
          >
            {provenance}
          </button>
        ))}
        {(view?.available_entity_kinds ?? []).map((kind) => (
          <button
            key={kind}
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[11px]"
            style={{
              borderColor: ui.entityKinds.includes(kind) ? "var(--accent)" : "var(--border)",
            }}
            onClick={() => patch({ entityKinds: toggleListValue(ui.entityKinds, kind) })}
            data-testid={`ego-network-kind-${kind}`}
          >
            {kind}
          </button>
        ))}
        {view && (
          <>
            <button
              type="button"
              className="rounded-[3px] border px-2 py-1 text-[12px]"
              style={{ borderColor: "var(--border)" }}
              onClick={() =>
                downloadEgoNetworkExport(
                  formatEgoNetworkJson(view),
                  egoNetworkExportFilename(caseId, view.seed_entity_id, "json"),
                  "application/json",
                )
              }
              data-testid="ego-network-export-json"
            >
              JSON
            </button>
            <button
              type="button"
              className="rounded-[3px] border px-2 py-1 text-[12px]"
              style={{ borderColor: "var(--border)" }}
              onClick={() =>
                downloadEgoNetworkExport(
                  formatEgoNetworkGraphMl(view),
                  egoNetworkExportFilename(caseId, view.seed_entity_id, "graphml"),
                  "application/graphml+xml",
                )
              }
              data-testid="ego-network-export-graphml"
            >
              GraphML
            </button>
            <button
              type="button"
              className="rounded-[3px] border px-2 py-1 text-[12px]"
              style={{ borderColor: "var(--border)" }}
              onClick={() =>
                downloadEgoNetworkExport(
                  formatEgoNetworkCsv(view),
                  egoNetworkExportFilename(caseId, view.seed_entity_id, "csv"),
                  "text/csv",
                )
              }
              data-testid="ego-network-export-csv"
            >
              CSV
            </button>
            <button
              type="button"
              className="rounded-[3px] border px-2 py-1 text-[12px]"
              style={{ borderColor: "var(--border)" }}
              onClick={() =>
                downloadEgoNetworkExport(
                  formatEgoNetworkMermaid(view),
                  egoNetworkExportFilename(caseId, view.seed_entity_id, "mmd"),
                  "text/plain",
                )
              }
              data-testid="ego-network-export-mermaid"
            >
              Mermaid
            </button>
          </>
        )}
      </div>
      {!ui.seedEntityId && (
        <div className="px-4 py-3 text-[12px]" style={{ color: "var(--text-muted)" }} data-testid="ego-network-empty">
          Select a seed entity to extract an ego-network.
        </div>
      )}
      {error && (
        <div className="px-4 py-2 text-[12px]" style={{ color: "var(--danger)" }} data-testid="ego-network-error">
          {error}
        </div>
      )}
      {busy && (
        <div className="px-4 py-2 text-[12px]" style={{ color: "var(--text-muted)" }} data-testid="ego-network-busy">
          Extracting ego-network…
        </div>
      )}
      {view && layout && (
        <div className="grid min-h-0 flex-1 grid-cols-[minmax(0,1.4fr)_minmax(280px,0.8fr)] gap-3 overflow-auto p-3">
          <div className="flex min-h-0 flex-col gap-3">
            <div className="grid grid-cols-5 gap-2" data-testid="ego-network-kpis">
              <Kpi label="Nodes" value={String(view.kpis.total_nodes)} testId="ego-network-kpi-nodes" />
              <Kpi label="Edges" value={String(view.kpis.total_edges)} testId="ego-network-kpi-edges" />
              <Kpi label="Ego Density" value={view.kpis.ego_density.toFixed(3)} testId="ego-network-kpi-density" />
              <Kpi
                label="Clustering"
                value={view.kpis.clustering_coefficient.toFixed(3)}
                testId="ego-network-kpi-clustering"
              />
              <Kpi label="Frontier" value={String(view.kpis.frontier_count)} testId="ego-network-kpi-frontier" />
            </div>
            <svg
              viewBox={`0 0 ${layout.size} ${layout.size}`}
              className="h-[640px] w-full rounded-[3px] border"
              style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
              data-testid="ego-network-canvas"
            >
              {layout.rings.map((ring) => (
                <g key={ring.hop}>
                  <circle
                    cx={layout.center}
                    cy={layout.center}
                    r={ring.radius}
                    fill="none"
                    stroke="var(--text-muted)"
                    strokeDasharray="4 4"
                    strokeOpacity="0.7"
                  />
                  <text
                    x={layout.center + 6}
                    y={layout.center - ring.radius - 6}
                    fill="var(--text-muted)"
                    fontSize="11"
                  >
                    {`H${ring.hop}`}
                  </text>
                </g>
              ))}
              {layout.edges.map((edge) => {
                const from = positions.get(edge.fromId);
                const to = positions.get(edge.toId);
                if (!from || !to) {
                  return null;
                }
                return (
                  <line
                    key={edge.id}
                    x1={from.x}
                    y1={from.y}
                    x2={to.x}
                    y2={to.y}
                    stroke="var(--text-muted)"
                    strokeWidth="1.2"
                    markerEnd="url(#ego-arrow)"
                  />
                );
              })}
              <defs>
                <marker id="ego-arrow" markerWidth="8" markerHeight="8" refX="7" refY="3" orient="auto">
                  <path d="M0,0 L0,6 L8,3 z" fill="var(--text-muted)" />
                </marker>
              </defs>
              {layout.nodes.map((node) => (
                <g
                  key={node.id}
                  onClick={() => inspectNode(node.id)}
                  style={{ cursor: "pointer" }}
                  data-testid={`ego-network-node-${node.id}`}
                >
                  <circle
                    cx={node.x}
                    cy={node.y}
                    r={node.hop === 0 ? 16 : 11}
                    fill={node.frontier ? "var(--accent)" : "var(--bg)"}
                    stroke="var(--accent)"
                  />
                  <text
                    x={node.labelX}
                    y={node.labelY}
                    fill="var(--text)"
                    fontSize="10"
                    textAnchor={node.labelAnchor}
                  >
                    {node.displayLabel}
                  </text>
                </g>
              ))}
            </svg>
          </div>
          <div className="flex min-h-0 flex-col gap-3 text-[12px]">
            <section data-testid="ego-network-rings">
              <div className="mb-1 font-semibold">Ring Breakdown</div>
              {view.ring_summary.map((ring) => (
                <div key={ring.hop} className="flex justify-between border-b py-1" style={{ borderColor: "var(--border)" }}>
                  <span>{`H${ring.hop}`}</span>
                  <span>
                    {ring.node_count} nodes · {ring.edge_count} edges
                  </span>
                </div>
              ))}
            </section>
            <section data-testid="ego-network-frontier">
              <div className="mb-1 font-semibold">Frontier & Bridging Neighbors</div>
              <div className="mb-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
                Bridging neighbors
              </div>
              {view.bridging_neighbors.map((row) => (
                <div key={row.entity_id} className="flex items-center justify-between gap-2 py-1">
                  <button
                    type="button"
                    className="min-w-0 truncate text-left"
                    onClick={() => inspectNode(row.entity_id)}
                    data-testid={`ego-network-bridge-${row.entity_id}`}
                    title={row.label}
                  >
                    {truncateEgoLabel(row.label, 28)} · reaches {row.reached_far_nodes}
                  </button>
                  <button
                    type="button"
                    className="shrink-0 whitespace-nowrap rounded-[3px] border px-2 py-0.5"
                    style={{ borderColor: "var(--border)" }}
                    onClick={() => recenter(row.entity_id)}
                    data-testid={`ego-network-recenter-${row.entity_id}`}
                  >
                    Re-center
                  </button>
                </div>
              ))}
              <div className="mb-1 mt-2 text-[11px]" style={{ color: "var(--text-muted)" }}>
                Frontier nodes
              </div>
              {frontierRows.map((row) => (
                <div key={`frontier-${row.entity_id}`} className="flex items-center justify-between gap-2 py-1">
                  <button
                    type="button"
                    className="min-w-0 truncate text-left"
                    onClick={() => inspectNode(row.entity_id)}
                    data-testid={`ego-network-frontier-${row.entity_id}`}
                    title={row.label}
                  >
                    {truncateEgoLabel(row.label, 28)} · unexplored {row.unexplored_degree}
                  </button>
                  <button
                    type="button"
                    className="shrink-0 whitespace-nowrap rounded-[3px] border px-2 py-0.5"
                    style={{ borderColor: "var(--border)" }}
                    onClick={() => recenter(row.entity_id)}
                    data-testid={`ego-network-frontier-recenter-${row.entity_id}`}
                  >
                    Re-center
                  </button>
                </div>
              ))}
            </section>
            {selectedNode && (
              <section data-testid="ego-network-inspector">
                <div className="mb-1 font-semibold">{selectedNode.label}</div>
                <div>
                  hop {selectedNode.hop_distance} · {selectedNode.kind} · {selectedNode.provenance_badge}
                </div>
                <div className="mt-2 flex flex-wrap gap-2">
                  <button
                    type="button"
                    className="rounded-[3px] border px-2 py-1"
                    style={{ borderColor: "var(--border)" }}
                    onClick={() => recenter(selectedNode.entity_id)}
                    data-testid="ego-network-recenter-selected"
                  >
                    Re-center
                  </button>
                  <button
                    type="button"
                    className="rounded-[3px] border px-2 py-1"
                    style={{ borderColor: "var(--border)" }}
                    onClick={() => onOpenDossier360(selectedNode.entity_id)}
                    data-testid="ego-network-open-dossier"
                  >
                    Dossier 360
                  </button>
                  <button
                    type="button"
                    className="rounded-[3px] border px-2 py-1"
                    style={{ borderColor: "var(--border)" }}
                    onClick={() => onFindPaths(selectedNode.entity_id)}
                    data-testid="ego-network-open-pathfinder"
                  >
                    Pathfinder
                  </button>
                  <button
                    type="button"
                    className="rounded-[3px] border px-2 py-1"
                    style={{ borderColor: "var(--border)" }}
                    onClick={() => onOpenGraph(selectedNode.entity_id)}
                    data-testid="ego-network-open-graph"
                  >
                    Graph Canvas
                  </button>
                </div>
              </section>
            )}
            <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
              Hop range {MIN_EGO_NETWORK_HOPS}–{MAX_EGO_NETWORK_HOPS}. Truncated: {String(view.truncated)} (
              {view.truncated_node_count}).
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

function Kpi({ label, value, testId }: { label: string; value: string; testId: string }) {
  return (
    <div className="rounded-[3px] border px-2 py-1" style={{ borderColor: "var(--border)" }} data-testid={testId}>
      <div className="text-[10px]" style={{ color: "var(--text-muted)" }}>
        {label}
      </div>
      <div className="text-[14px] font-semibold">{value}</div>
    </div>
  );
}
