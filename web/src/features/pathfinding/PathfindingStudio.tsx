import { useCallback, useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import type { Entity, Marking, PathfindingView } from "../../api/types";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import {
  buildLayeredPathDiagram,
  clampPathfindingHops,
  clampPathfindingPaths,
  createInitialPathfindingState,
  downloadPathfindingExport,
  edgeBadgeAnchor,
  formatPathfindingCsv,
  formatPathfindingJson,
  formatPathfindingMarkdown,
  layeredNodePosition,
  patchPathfindingState,
  pathNodeSequence,
  pathfindingEntityLabel,
  pathfindingExportFilename,
  pathfindingSelectorOptions,
  truncatePathfindingLabel,
  swapPathfindingEndpoints,
  toPathfindingSpec,
  toggleListValue,
  type PathfindingUiState,
} from "./pathfindingState";

type Props = {
  client: ApiClient;
  caseId: string;
  caseMarking?: Marking;
  asOf?: string;
  knownAt?: string;
  entities: Entity[];
  selectedEntityId: string | null;
  pathSourceId?: string | null;
  pathTargetId?: string | null;
  onSelectEntity: (entityId: string) => void;
  onOpenDossier360: (entityId: string) => void;
  onPathSource?: (id: string | null) => void;
  onPathTarget?: (id: string | null) => void;
};

export function PathfindingStudio({
  client,
  caseId,
  caseMarking = "tlp:clear",
  asOf = "",
  knownAt = "",
  entities,
  selectedEntityId,
  pathSourceId = null,
  pathTargetId = null,
  onSelectEntity,
  onOpenDossier360,
  onPathSource,
  onPathTarget,
}: Props) {
  const [ui, setUi] = useState<PathfindingUiState>(() =>
    createInitialPathfindingState(pathSourceId ?? selectedEntityId, pathTargetId),
  );
  const [view, setView] = useState<PathfindingView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const patch = useCallback((partial: Partial<PathfindingUiState>) => {
    setUi((current) => patchPathfindingState(current, partial));
  }, []);

  useEffect(() => {
    if (pathSourceId) {
      patch({ sourceEntityId: pathSourceId });
    }
  }, [patch, pathSourceId]);

  useEffect(() => {
    if (pathTargetId) {
      patch({ targetEntityId: pathTargetId });
    }
  }, [patch, pathTargetId]);

  const selectorOptions = useMemo(
    () => pathfindingSelectorOptions(entities, view?.visible_entities ?? null),
    [entities, view],
  );

  const analyze = useCallback(async () => {
    const spec = toPathfindingSpec(ui, {
      markingCeiling: caseMarking,
      asOf: asOf.trim() || undefined,
      knownAt: knownAt.trim() || undefined,
    });
    if (!spec) {
      setView(null);
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const next = await client.analyzePathfinding(caseId, spec);
      setView(next);
    } catch (err) {
      setView(null);
      setError(err instanceof Error ? err.message : "pathfinding analysis failed");
    } finally {
      setBusy(false);
    }
  }, [asOf, caseId, caseMarking, client, knownAt, ui]);

  useEffect(() => {
    void analyze();
  }, [analyze]);

  const diagram = useMemo(() => (view ? buildLayeredPathDiagram(view) : null), [view]);
  const nodePositions = useMemo(() => {
    const positions = new Map<string, { x: number; y: number }>();
    for (const node of diagram?.nodes ?? []) {
      positions.set(node.id, layeredNodePosition(node));
    }
    return positions;
  }, [diagram]);

  const toggleExclude = (entityId: string) => {
    if (entityId === ui.sourceEntityId || entityId === ui.targetEntityId) {
      return;
    }
    patch({ excludeEntityIds: toggleListValue(ui.excludeEntityIds, entityId) });
  };

  return (
    <div className="flex h-full min-h-0 flex-col" data-testid="pathfinding-studio">
      <div className="flex flex-wrap items-center gap-2 border-b px-4 py-2" style={{ borderColor: "var(--border)" }}>
        <div className="text-[13px] font-semibold">Pathfinding & Chokepoint Studio</div>
        <select
          className="rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
          value={ui.sourceEntityId ?? ""}
          onChange={(event) => {
            const next = event.target.value || null;
            patch({ sourceEntityId: next });
            onPathSource?.(next);
          }}
          data-testid="pathfinding-source-selector"
        >
          <option value="">Source entity</option>
          {selectorOptions.map((option) => (
            <option key={`source-${option.id}`} value={option.id}>
              {option.label}
            </option>
          ))}
        </select>
        <select
          className="rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
          value={ui.targetEntityId ?? ""}
          onChange={(event) => {
            const next = event.target.value || null;
            patch({ targetEntityId: next });
            onPathTarget?.(next);
          }}
          data-testid="pathfinding-target-selector"
        >
          <option value="">Target entity</option>
          {selectorOptions.map((option) => (
            <option key={`target-${option.id}`} value={option.id}>
              {option.label}
            </option>
          ))}
        </select>
        <button
          type="button"
          className="rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          onClick={() => {
            const swapped = swapPathfindingEndpoints(ui);
            setUi(swapped);
            onPathSource?.(swapped.sourceEntityId);
            onPathTarget?.(swapped.targetEntityId);
          }}
          data-testid="pathfinding-swap"
        >
          Swap
        </button>
        <select
          className="rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
          value={ui.direction}
          onChange={(event) => patch({ direction: event.target.value === "directed" ? "directed" : "undirected" })}
          data-testid="pathfinding-direction"
        >
          <option value="undirected">Undirected</option>
          <option value="directed">Directed</option>
        </select>
        <select
          className="rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
          value={ui.weightMode}
          onChange={(event) => {
            const value = event.target.value;
            patch({
              weightMode:
                value === "confidence" || value === "provenance_weighted" ? value : "hops",
            });
          }}
          data-testid="pathfinding-weight-mode"
        >
          <option value="hops">Hops</option>
          <option value="confidence">Confidence</option>
          <option value="provenance_weighted">Provenance-Weighted</option>
        </select>
        <label className="flex items-center gap-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
          Hops
          <input
            type="number"
            min={1}
            max={10}
            className="w-14 rounded-[3px] border bg-transparent px-1 py-1 text-[12px]"
            style={{ borderColor: "var(--border)" }}
            value={ui.maxHops}
            onChange={(event) => patch({ maxHops: clampPathfindingHops(Number(event.target.value)) })}
            data-testid="pathfinding-max-hops"
          />
        </label>
        <label className="flex items-center gap-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
          K
          <input
            type="number"
            min={1}
            max={12}
            className="w-14 rounded-[3px] border bg-transparent px-1 py-1 text-[12px]"
            style={{ borderColor: "var(--border)" }}
            value={ui.maxPaths}
            onChange={(event) => patch({ maxPaths: clampPathfindingPaths(Number(event.target.value)) })}
            data-testid="pathfinding-max-paths"
          />
        </label>
        <button
          type="button"
          className="rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          onClick={() => {
            if (!view) {
              return;
            }
            downloadPathfindingExport(
              formatPathfindingJson(view),
              pathfindingExportFilename(caseId, view.source.id, view.target.id, "json"),
              "application/json",
            );
          }}
          data-testid="pathfinding-export-json"
        >
          JSON
        </button>
        <button
          type="button"
          className="rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          onClick={() => {
            if (!view) {
              return;
            }
            downloadPathfindingExport(
              formatPathfindingCsv(view),
              pathfindingExportFilename(caseId, view.source.id, view.target.id, "csv"),
              "text/csv",
            );
          }}
          data-testid="pathfinding-export-csv"
        >
          CSV
        </button>
        <button
          type="button"
          className="rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          onClick={() => {
            if (!view) {
              return;
            }
            downloadPathfindingExport(
              formatPathfindingMarkdown(view),
              pathfindingExportFilename(caseId, view.source.id, view.target.id, "md"),
              "text/markdown",
            );
          }}
          data-testid="pathfinding-export-md"
        >
          Markdown
        </button>
      </div>

      <div className="flex flex-wrap gap-1 border-b px-4 py-2" style={{ borderColor: "var(--border)" }}>
        {(view?.available_predicates ?? []).map((predicate) => {
          const active = ui.allowedPredicates.includes(predicate);
          return (
            <button
              key={predicate}
              type="button"
              className="rounded-[3px] border px-2 py-0.5 text-[11px]"
              style={{
                borderColor: active ? "var(--accent)" : "var(--border)",
                color: active ? "var(--accent)" : "var(--text-muted)",
              }}
              onClick={() => patch({ allowedPredicates: toggleListValue(ui.allowedPredicates, predicate) })}
              data-testid={`pathfinding-predicate-${predicate}`}
            >
              {predicate}
            </button>
          );
        })}
        {ui.excludeEntityIds.map((entityId) => (
          <button
            key={`exclude-${entityId}`}
            type="button"
            className="rounded-[3px] border px-2 py-0.5 text-[11px]"
            style={{ borderColor: "var(--danger)", color: "var(--danger)" }}
            onClick={() => toggleExclude(entityId)}
            data-testid={`pathfinding-exclude-${entityId}`}
          >
            exclude {pathfindingEntityLabel(entityId, view, entities)}
          </button>
        ))}
      </div>

      {error && (
        <div className="px-4 py-2 text-[12px]" style={{ color: "var(--danger)" }} data-testid="pathfinding-error">
          {error}
        </div>
      )}
      {busy && (
        <div className="px-4 py-2 text-[12px]" style={{ color: "var(--text-muted)" }} data-testid="pathfinding-busy">
          Analyzing paths…
        </div>
      )}

      <div className="grid min-h-0 flex-1 grid-cols-1 gap-3 overflow-auto p-4 lg:grid-cols-[minmax(0,1.4fr)_minmax(280px,0.8fr)]">
        <div className="min-h-[420px] overflow-auto rounded-[3px] border p-2" style={{ borderColor: "var(--border)" }}>
          <div className="mb-2 text-[11px] font-semibold uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
            Layered path flow
          </div>
          {diagram && diagram.nodes.length > 0 ? (
            <svg
              viewBox={`0 0 ${diagram.width} ${diagram.height}`}
              width="100%"
              height={diagram.height}
              role="img"
              aria-label="Layered path flow diagram"
              data-testid="pathfinding-diagram"
            >
              {diagram.edges.map((edge) => {
                const from = nodePositions.get(edge.fromId);
                const to = nodePositions.get(edge.toId);
                if (!from || !to) {
                  return null;
                }
                const badge = edgeBadgeAnchor(from, to);
                return (
                  <g key={edge.id}>
                    <title>{`${edge.predicate} · ${edge.provenanceBadge}`}</title>
                    <line
                      x1={from.x}
                      y1={from.y}
                      x2={to.x}
                      y2={to.y}
                      stroke={edge.aiDependent ? "#d97706" : "var(--border-strong)"}
                      strokeWidth={edge.aiDependent ? 2 : 1.5}
                      strokeDasharray={edge.aiDependent ? "5 4" : undefined}
                    />
                    {badge && (
                      <text
                        x={badge.x}
                        y={badge.y}
                        textAnchor="middle"
                        fontSize="10"
                        fill={edge.aiDependent ? "#d97706" : "var(--text-muted)"}
                      >
                        {edge.provenanceBadge}
                      </text>
                    )}
                  </g>
                );
              })}
              {diagram.nodes.map((node) => {
                const position = layeredNodePosition(node);
                return (
                  <g
                    key={node.id}
                    onClick={() => {
                      onSelectEntity(node.id);
                      onOpenDossier360(node.id);
                    }}
                    style={{ cursor: "pointer" }}
                    data-testid={`pathfinding-node-${node.id}`}
                  >
                    <circle
                      cx={position.x}
                      cy={position.y}
                      r={16}
                      fill={node.mandatory ? "rgba(217,119,6,0.25)" : "var(--bg-2)"}
                      stroke={node.mandatory ? "#d97706" : "var(--accent)"}
                    />
                    <text x={position.x} y={position.y + 32} textAnchor="middle" fontSize="10" fill="var(--text)">
                      {node.label}
                    </text>
                  </g>
                );
              })}
            </svg>
          ) : (
            <div className="text-[12px]" style={{ color: "var(--text-muted)" }} data-testid="pathfinding-empty">
              {ui.sourceEntityId && ui.targetEntityId
                ? "No K-shortest paths remain for the current filters."
                : "Select a source and target to analyze K-shortest paths."}
            </div>
          )}
        </div>

        <div className="flex min-h-0 flex-col gap-3">
          <div className="rounded-[3px] border p-3" style={{ borderColor: "var(--border)" }} data-testid="pathfinding-cuts">
            <div className="text-[11px] font-semibold uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
              Min-cut resilience
            </div>
            <div className="mt-2 grid grid-cols-2 gap-2 text-[12px]">
              <div data-testid="pathfinding-min-vertex-cut">Vertex cut: {view?.min_vertex_cut ?? "—"}</div>
              <div data-testid="pathfinding-min-edge-cut">Edge cut: {view?.min_edge_cut ?? "—"}</div>
            </div>
            <div className="mt-2 text-[11px]" style={{ color: "var(--text-muted)" }}>
              Mandatory bridge nodes
            </div>
            {(view?.mandatory_cut_vertices ?? []).map((entity) => (
              <div key={entity.id} className="mt-1 flex items-center justify-between gap-2 text-[12px]">
                <button
                  type="button"
                  className="truncate text-left"
                  onClick={() => onSelectEntity(entity.id)}
                  data-testid={`pathfinding-bridge-${entity.id}`}
                >
                  {truncatePathfindingLabel(entity.label || entity.value)}
                </button>
                <button
                  type="button"
                  className="rounded-[3px] border px-2 py-0.5 text-[11px]"
                  style={{ borderColor: "var(--border)" }}
                  onClick={() => toggleExclude(entity.id)}
                  data-testid={`pathfinding-test-removal-${entity.id}`}
                >
                  Test Removal
                </button>
              </div>
            ))}
          </div>

          <div className="rounded-[3px] border p-3" style={{ borderColor: "var(--border)" }}>
            <div className="text-[11px] font-semibold uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
              Chokepoints
            </div>
            {(view?.chokepoints ?? []).map((row) => (
              <button
                key={row.entity.id}
                type="button"
                className="mt-1 flex w-full items-center justify-between gap-2 text-left text-[12px]"
                onClick={() => toggleExclude(row.entity.id)}
                data-testid={`pathfinding-chokepoint-${row.entity.id}`}
              >
                <span>
                  {truncatePathfindingLabel(row.entity.label || row.entity.value)} · {row.path_count} paths · {Math.round(row.path_coverage_ratio * 100)}%
                  {row.is_mandatory_chokepoint ? " · mandatory" : ""}
                </span>
                <ProvenanceBadge provenance={row.entity.provenance} />
              </button>
            ))}
          </div>
        </div>
      </div>

      <div className="min-h-0 overflow-auto border-t px-4 py-3" style={{ borderColor: "var(--border)" }}>
        <div className="mb-2 text-[11px] font-semibold uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
          Ranked paths
        </div>
        <table className="w-full text-left text-[12px]" data-testid="pathfinding-paths-table">
          <thead>
            <tr style={{ color: "var(--text-muted)" }}>
              <th className="py-1">Rank</th>
              <th>Path</th>
              <th>Hops</th>
              <th>Weight</th>
              <th>Min conf</th>
              <th>Worst prov</th>
              <th>AI</th>
            </tr>
          </thead>
          <tbody>
            {(view?.paths ?? []).map((path) => (
              <tr key={path.rank} data-testid={`pathfinding-path-${path.rank}`}>
                <td className="py-1">{path.rank}</td>
                <td title={pathNodeSequence(path)}>
                  {path.nodes.map((node) => truncatePathfindingLabel(node.label || node.value)).join(" → ")}
                </td>
                <td>{path.hop_count}</td>
                <td>{path.total_weight}</td>
                <td>{path.min_confidence}</td>
                <td>{path.worst_provenance}</td>
                <td>{path.has_ai_dependency ? "yes" : "no"}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}
