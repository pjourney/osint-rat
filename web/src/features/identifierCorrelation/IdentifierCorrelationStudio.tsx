import { useCallback, useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import type {
  EntityCollisionPair,
  IdentifierCluster,
  IdentifierCollisionRisk,
  IdentifierCorrelationView,
  IdentifierKind,
  Marking,
} from "../../api/types";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import {
  IDENTIFIER_KINDS,
  IDENTIFIER_RISKS,
  createInitialIdentifierCorrelationState,
  downloadIdentifierCorrelationExport,
  filterClusters,
  filterPairs,
  formatIdentifierCollisionCsv,
  formatIdentifierCorrelationCsv,
  formatIdentifierCorrelationJson,
  formatIdentifierCorrelationMarkdown,
  identifierCorrelationExportFilename,
  patchIdentifierCorrelationState,
  provenanceBadges,
  toIdentifierCorrelationQuery,
  type IdentifierCorrelationUiState,
} from "./identifierCorrelationState";

type Props = {
  client: ApiClient;
  caseId: string;
  caseMarking?: Marking;
  asOf?: string;
  knownAt?: string;
  selectedEntityId: string | null;
  onSelectEntity: (entityId: string) => void;
  onOpenResolution: () => void;
  onOpenDossier360: (entityId: string) => void;
  onOpenEgoNetwork: (entityId: string) => void;
  onOpenGraph: (entityId: string) => void;
};

const MARKING_CHOICES: Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];
const CONTROL = "rounded-[3px] border px-2 py-1 text-[12px] bg-transparent";

export function IdentifierCorrelationStudio({
  client,
  caseId,
  caseMarking = "tlp:clear",
  asOf = "",
  knownAt = "",
  selectedEntityId,
  onSelectEntity,
  onOpenResolution,
  onOpenDossier360,
  onOpenEgoNetwork,
  onOpenGraph,
}: Props) {
  const [ui, setUi] = useState<IdentifierCorrelationUiState>(() =>
    createInitialIdentifierCorrelationState(caseMarking),
  );
  const [view, setView] = useState<IdentifierCorrelationView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const patch = useCallback((partial: Partial<IdentifierCorrelationUiState>) => {
    setUi((current) => patchIdentifierCorrelationState(current, partial));
  }, []);

  const load = useCallback(async () => {
    const query = toIdentifierCorrelationQuery(ui, {
      markingCeiling: caseMarking,
      asOf: asOf.trim() || undefined,
      knownAt: knownAt.trim() || undefined,
    });
    setBusy(true);
    setError(null);
    try {
      const next = await client.getIdentifierCorrelationStudio(caseId, query);
      setView(next);
    } catch (err) {
      setView(null);
      setError(err instanceof Error ? err.message : "identifier correlation failed");
    } finally {
      setBusy(false);
    }
  }, [asOf, caseId, caseMarking, client, knownAt, ui]);

  useEffect(() => {
    void load();
  }, [load]);

  const visibleClusters = useMemo(
    () => (view ? filterClusters(view.clusters, ui) : []),
    [ui, view],
  );
  const visiblePairs = useMemo(() => (view ? filterPairs(view.collision_pairs, ui) : []), [ui, view]);
  const selectedCluster =
    visibleClusters.find((row) => row.cluster_id === ui.selectedClusterId) ??
    visibleClusters[0] ??
    null;
  const selectedPair =
    visiblePairs.find((row) => row.pair_id === ui.selectedPairId) ?? visiblePairs[0] ?? null;

  return (
    <div
      className="flex h-full min-h-0 flex-col overflow-hidden"
      data-testid="identifier-correlation-studio"
    >
      <div
        className="flex flex-wrap items-center gap-2 border-b px-3 py-2"
        style={{ borderColor: "var(--border)" }}
      >
        <strong className="text-[13px]">Identifiers</strong>
        <input
          className={CONTROL}
          value={ui.query}
          placeholder="Search identifiers or entities"
          onChange={(event) => patch({ query: event.target.value })}
          data-testid="identifier-correlation-search"
        />
        <label className="flex items-center gap-1 text-[11px]">
          <input
            type="checkbox"
            checked={ui.sharedOnly}
            onChange={(event) => patch({ sharedOnly: event.target.checked })}
            data-testid="identifier-correlation-shared-only"
          />
          Shared Only
        </label>
        <select
          className={CONTROL}
          value={ui.kindFilter}
          onChange={(event) =>
            patch({ kindFilter: event.target.value as IdentifierKind | "all" })
          }
          data-testid="identifier-correlation-kind-filter"
        >
          <option value="all">All kinds</option>
          {IDENTIFIER_KINDS.map((kind) => (
            <option key={kind} value={kind}>
              {kind}
            </option>
          ))}
        </select>
        <select
          className={CONTROL}
          value={ui.riskFilter}
          onChange={(event) =>
            patch({ riskFilter: event.target.value as IdentifierCollisionRisk | "all" })
          }
          data-testid="identifier-correlation-risk-filter"
        >
          <option value="all">All risks</option>
          {IDENTIFIER_RISKS.map((risk) => (
            <option key={risk} value={risk}>
              {risk}
            </option>
          ))}
        </select>
        <select
          className={CONTROL}
          value={ui.provenanceFilter}
          onChange={(event) =>
            patch({
              provenanceFilter: event.target.value as IdentifierCorrelationUiState["provenanceFilter"],
            })
          }
          data-testid="identifier-correlation-provenance-filter"
        >
          <option value="all">All provenance</option>
          <option value="COL">COL</option>
          <option value="EXT">EXT</option>
          <option value="ANL">ANL</option>
          <option value="AI">AI</option>
        </select>
        <select
          className={CONTROL}
          value={ui.markingCeiling || caseMarking}
          onChange={(event) => patch({ markingCeiling: event.target.value as Marking })}
          data-testid="identifier-correlation-marking"
        >
          {MARKING_CHOICES.map((marking) => (
            <option key={marking} value={marking}>
              {marking}
            </option>
          ))}
        </select>
        {view && (
          <>
            <button
              type="button"
              className={CONTROL}
              onClick={() =>
                downloadIdentifierCorrelationExport(
                  formatIdentifierCorrelationJson(view),
                  identifierCorrelationExportFilename(caseId, "json"),
                  "application/json",
                )
              }
              data-testid="identifier-correlation-export-json"
            >
              JSON
            </button>
            <button
              type="button"
              className={CONTROL}
              onClick={() =>
                downloadIdentifierCorrelationExport(
                  ui.tab === "pairs"
                    ? formatIdentifierCollisionCsv(view)
                    : formatIdentifierCorrelationCsv(view),
                  identifierCorrelationExportFilename(caseId, "csv"),
                  "text/csv",
                )
              }
              data-testid="identifier-correlation-export-csv"
            >
              CSV
            </button>
            <button
              type="button"
              className={CONTROL}
              onClick={() =>
                downloadIdentifierCorrelationExport(
                  formatIdentifierCorrelationMarkdown(view),
                  identifierCorrelationExportFilename(caseId, "md"),
                  "text/markdown",
                )
              }
              data-testid="identifier-correlation-export-md"
            >
              Markdown
            </button>
          </>
        )}
      </div>
      {error && (
        <div className="px-3 py-2 text-[12px]" style={{ color: "var(--danger)" }} data-testid="identifier-correlation-error">
          {error}
        </div>
      )}
      {busy && !view && (
        <div className="px-3 py-2 text-[12px]" data-testid="identifier-correlation-loading">
          Correlating identifiers…
        </div>
      )}
      {view && (
        <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
          <div className="flex flex-wrap gap-2 border-b px-3 py-2 text-[11px]" data-testid="identifier-correlation-kpis">
            <span>{view.summary.total_unique_identifiers} identifiers</span>
            <span>{view.summary.shared_identifier_count} shared</span>
            <span>{view.summary.high_critical_collision_count} high/critical</span>
            <span>{view.summary.collision_pair_count} pairs</span>
            <span>
              COL {view.summary.provenance_mix.collected} · EXT {view.summary.provenance_mix.external} ·
              ANL {view.summary.provenance_mix.analyst + view.summary.provenance_mix.analytical} · AI{" "}
              {view.summary.provenance_mix.agent}
            </span>
            {view.summary.by_kind.map((row) => (
              <button
                key={row.key}
                type="button"
                className={CONTROL}
                style={{
                  borderColor: ui.kindFilter === row.key ? "var(--accent)" : "var(--border)",
                }}
                onClick={() =>
                  patch({
                    kindFilter: ui.kindFilter === row.key ? "all" : (row.key as IdentifierKind),
                  })
                }
                data-testid={`identifier-correlation-kind-pill-${row.key}`}
              >
                {row.key} {row.count}
              </button>
            ))}
          </div>
          <div className="flex gap-2 border-b px-3 py-2">
            <button
              type="button"
              className={CONTROL}
              style={{ borderColor: ui.tab === "directory" ? "var(--accent)" : "var(--border)" }}
              onClick={() => patch({ tab: "directory" })}
              data-testid="identifier-correlation-tab-directory"
            >
              Identifier Directory
            </button>
            <button
              type="button"
              className={CONTROL}
              style={{ borderColor: ui.tab === "pairs" ? "var(--accent)" : "var(--border)" }}
              onClick={() => patch({ tab: "pairs" })}
              data-testid="identifier-correlation-tab-pairs"
            >
              Collision Pairs
            </button>
          </div>
          <div className="grid min-h-0 flex-1 grid-cols-[minmax(0,1.4fr)_minmax(280px,0.8fr)] overflow-hidden">
            <div className="min-h-0 overflow-auto border-r px-3 py-2" style={{ borderColor: "var(--border)" }}>
              {ui.tab === "directory" &&
                visibleClusters.map((cluster) => (
                  <button
                    key={cluster.cluster_id}
                    type="button"
                    className="mb-2 w-full rounded-[3px] border px-2 py-2 text-left text-[12px]"
                    style={{
                      borderColor:
                        selectedCluster?.cluster_id === cluster.cluster_id
                          ? "var(--accent)"
                          : "var(--border)",
                    }}
                    onClick={() => patch({ selectedClusterId: cluster.cluster_id })}
                    data-testid={`identifier-correlation-cluster-${cluster.cluster_id}`}
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span>
                        {cluster.collision_risk} · {cluster.kind}
                      </span>
                      <span>{formatEntityCount(cluster.entity_count)}</span>
                    </div>
                    <div className="break-all">{cluster.normalized_value}</div>
                  </button>
                ))}
              {ui.tab === "pairs" &&
                visiblePairs.map((pair) => (
                  <button
                    key={pair.pair_id}
                    type="button"
                    className="mb-2 w-full rounded-[3px] border px-2 py-2 text-left text-[12px]"
                    style={{
                      borderColor:
                        selectedPair?.pair_id === pair.pair_id ? "var(--accent)" : "var(--border)",
                    }}
                    onClick={() => patch({ selectedPairId: pair.pair_id })}
                    data-testid={`identifier-correlation-pair-${pair.pair_id}`}
                  >
                    <div>
                      {pair.left_entity_name} ↔ {pair.right_entity_name}
                    </div>
                    <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                      {pair.same_kind_merge_candidate
                        ? "same-kind merge candidate"
                        : "cross-kind infrastructure link"}{" "}
                      · score {pair.collision_score}
                    </div>
                  </button>
                ))}
              {ui.tab === "directory" && visibleClusters.length === 0 && (
                <div className="text-[12px]" data-testid="identifier-correlation-empty">
                  No identifiers in the current filter.
                </div>
              )}
              {ui.tab === "pairs" && visiblePairs.length === 0 && (
                <div className="text-[12px]" data-testid="identifier-correlation-empty-pairs">
                  No collision pairs in the current filter.
                </div>
              )}
            </div>
            <aside className="min-h-0 overflow-auto p-3" data-testid="identifier-correlation-inspector">
              {ui.tab === "directory" && selectedCluster ? (
                <ClusterInspector
                  cluster={selectedCluster}
                  selectedEntityId={selectedEntityId}
                  onSelectEntity={onSelectEntity}
                  onOpenResolution={onOpenResolution}
                  onOpenDossier360={onOpenDossier360}
                  onOpenEgoNetwork={onOpenEgoNetwork}
                  onOpenGraph={onOpenGraph}
                />
              ) : ui.tab === "pairs" && selectedPair ? (
                <PairInspector
                  pair={selectedPair}
                  onSelectEntity={onSelectEntity}
                  onOpenResolution={onOpenResolution}
                  onOpenDossier360={onOpenDossier360}
                  onOpenEgoNetwork={onOpenEgoNetwork}
                  onOpenGraph={onOpenGraph}
                />
              ) : (
                <div className="text-[12px]">Select an identifier or collision pair.</div>
              )}
            </aside>
          </div>
        </div>
      )}
    </div>
  );
}

function formatEntityCount(count: number): string {
  return count === 1 ? "1 entity" : `${count} entities`;
}

function ClusterInspector({
  cluster,
  selectedEntityId,
  onSelectEntity,
  onOpenResolution,
  onOpenDossier360,
  onOpenEgoNetwork,
  onOpenGraph,
}: {
  cluster: IdentifierCluster;
  selectedEntityId: string | null;
  onSelectEntity: (entityId: string) => void;
  onOpenResolution: () => void;
  onOpenDossier360: (entityId: string) => void;
  onOpenEgoNetwork: (entityId: string) => void;
  onOpenGraph: (entityId: string) => void;
}) {
  const pivotId = cluster.sightings[0]?.entity_id ?? selectedEntityId;
  return (
    <div className="flex flex-col gap-2 text-[12px]">
      <strong className="break-all">{cluster.normalized_value}</strong>
      <div>
        {cluster.kind} · {cluster.collision_risk} · {formatEntityCount(cluster.entity_count)}
      </div>
      <div className="break-all">Raw variants: {cluster.raw_variants.join(", ") || "—"}</div>
      <div className="flex flex-wrap gap-1" data-testid="identifier-correlation-provenance">
        {provenanceBadges(cluster.provenance_mix).map((badge) => (
          <ProvenanceBadge
            key={badge}
            provenance={
              badge === "COL" ? "collected" : badge === "EXT" ? "external" : badge === "AI" ? "agent" : "analyst"
            }
          />
        ))}
      </div>
      <div data-testid="identifier-correlation-sightings">
        {cluster.sightings.map((sighting) => (
          <div className="break-all" key={`${sighting.entity_id}-${sighting.field}-${sighting.raw_value}`}>
            {sighting.entity_name} · {sighting.field} · {sighting.raw_value} · {sighting.provenance_badge}
          </div>
        ))}
      </div>
      <PivotButtons
        pivotId={pivotId}
        onSelectEntity={onSelectEntity}
        onOpenResolution={onOpenResolution}
        onOpenDossier360={onOpenDossier360}
        onOpenEgoNetwork={onOpenEgoNetwork}
        onOpenGraph={onOpenGraph}
      />
    </div>
  );
}

function PairInspector({
  pair,
  onSelectEntity,
  onOpenResolution,
  onOpenDossier360,
  onOpenEgoNetwork,
  onOpenGraph,
}: {
  pair: EntityCollisionPair;
  onSelectEntity: (entityId: string) => void;
  onOpenResolution: () => void;
  onOpenDossier360: (entityId: string) => void;
  onOpenEgoNetwork: (entityId: string) => void;
  onOpenGraph: (entityId: string) => void;
}) {
  return (
    <div className="flex flex-col gap-2 text-[12px]">
      <strong>
        {pair.left_entity_name} ↔ {pair.right_entity_name}
      </strong>
      <div>
        {pair.same_kind_merge_candidate
          ? "Same-kind merge candidate — advisory only"
          : "Cross-kind infrastructure / operator link"}
      </div>
      <div>Score {pair.collision_score}</div>
      <div>
        {pair.shared_identifiers
          .map((item) => `${item.kind}:${item.normalized_value}`)
          .join(", ")}
      </div>
      <PivotButtons
        pivotId={pair.left_entity_id}
        onSelectEntity={onSelectEntity}
        onOpenResolution={onOpenResolution}
        onOpenDossier360={onOpenDossier360}
        onOpenEgoNetwork={onOpenEgoNetwork}
        onOpenGraph={onOpenGraph}
      />
    </div>
  );
}

function PivotButtons({
  pivotId,
  onSelectEntity,
  onOpenResolution,
  onOpenDossier360,
  onOpenEgoNetwork,
  onOpenGraph,
}: {
  pivotId: string | null;
  onSelectEntity: (entityId: string) => void;
  onOpenResolution: () => void;
  onOpenDossier360: (entityId: string) => void;
  onOpenEgoNetwork: (entityId: string) => void;
  onOpenGraph: (entityId: string) => void;
}) {
  return (
    <div className="flex flex-wrap gap-2">
      <button
        type="button"
        className={CONTROL}
        onClick={onOpenResolution}
        data-testid="identifier-correlation-open-resolution"
      >
        Entity Resolution
      </button>
      <button
        type="button"
        className={CONTROL}
        disabled={!pivotId}
        onClick={() => pivotId && onOpenDossier360(pivotId)}
        data-testid="identifier-correlation-open-dossier"
      >
        Dossier 360
      </button>
      <button
        type="button"
        className={CONTROL}
        disabled={!pivotId}
        onClick={() => pivotId && onOpenEgoNetwork(pivotId)}
        data-testid="identifier-correlation-open-ego"
      >
        Ego Net
      </button>
      <button
        type="button"
        className={CONTROL}
        disabled={!pivotId}
        onClick={() => pivotId && onOpenGraph(pivotId)}
        data-testid="identifier-correlation-open-graph"
      >
        Graph Canvas
      </button>
      {pivotId && (
        <button
          type="button"
          className={CONTROL}
          onClick={() => onSelectEntity(pivotId)}
          data-testid="identifier-correlation-select-entity"
        >
          Select entity
        </button>
      )}
    </div>
  );
}
