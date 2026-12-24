import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { ApiClient } from "../../api/client";
import type {
  CompareEntitiesView,
  Entity,
  Marking,
  Relationship,
} from "../../api/types";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import {
  MAX_COMPARE_ENTITIES,
  addCompareEntity,
  compareEntityLabel,
  compareExportFilename,
  compareSelectorOptions,
  createInitialCompareState,
  downloadCompareExport,
  filterPropertyDiffs,
  formatCompareCsv,
  formatCompareJson,
  formatCompareMarkdown,
  pairKey,
  patchCompareState,
  removeCompareEntity,
  toCompareSpec,
  topDegreeEntityIds,
  type CompareDiffFilter,
  type CompareUiState,
} from "./compareState";

type Props = {
  client: ApiClient;
  caseId: string;
  caseMarking?: Marking;
  asOf?: string;
  knownAt?: string;
  entities: Entity[];
  relationships: Relationship[];
  selectedEntityId: string | null;
  seedEntityIds?: string[];
  seedToken?: number;
  persistedEntityIds?: string[];
  onPersistEntityIds?: (entityIds: string[]) => void;
  onSelectEntity: (entityId: string) => void;
  onOpenDossier360: (entityId: string) => void;
  onRunPathfinder: (leftId: string, rightId: string) => void;
};

export function CompareStudio({
  client,
  caseId,
  caseMarking = "tlp:clear",
  asOf = "",
  knownAt = "",
  entities,
  relationships,
  selectedEntityId,
  seedEntityIds = [],
  seedToken = 0,
  persistedEntityIds = [],
  onPersistEntityIds,
  onSelectEntity,
  onOpenDossier360,
  onRunPathfinder,
}: Props) {
  const [ui, setUi] = useState<CompareUiState>(() =>
    createInitialCompareState(
      persistedEntityIds.length > 0
        ? persistedEntityIds
        : seedEntityIds.length > 0
          ? seedEntityIds
          : selectedEntityId
            ? [selectedEntityId]
            : [],
    ),
  );
  const [pendingId, setPendingId] = useState("");
  const [view, setView] = useState<CompareEntitiesView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const patch = useCallback((partial: Partial<CompareUiState>) => {
    setUi((current) => patchCompareState(current, partial));
  }, []);

  const skipInitialSeed = useRef(true);
  useEffect(() => {
    if (skipInitialSeed.current) {
      skipInitialSeed.current = false;
      return;
    }
    if (seedEntityIds.length === 0) {
      return;
    }
    setUi((current) => {
      let next = current;
      for (const entityId of seedEntityIds) {
        next = addCompareEntity(next, entityId);
      }
      return next;
    });
  }, [seedEntityIds, seedToken]);

  useEffect(() => {
    onPersistEntityIds?.(ui.entityIds);
  }, [onPersistEntityIds, ui.entityIds]);

  const selectorOptions = useMemo(
    () => compareSelectorOptions(entities, view?.visible_entities ?? null),
    [entities, view],
  );
  const degreeChips = useMemo(
    () => topDegreeEntityIds(entities, relationships),
    [entities, relationships],
  );
  const visibleDiffs = useMemo(
    () => (view ? filterPropertyDiffs(view.property_diffs, ui.diffFilter) : []),
    [ui.diffFilter, view],
  );

  const analyze = useCallback(async () => {
    const spec = toCompareSpec(ui, {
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
      const next = await client.compareEntities(caseId, spec);
      setView(next);
    } catch (err) {
      setView(null);
      setError(err instanceof Error ? err.message : "entity comparison failed");
    } finally {
      setBusy(false);
    }
  }, [asOf, caseId, caseMarking, client, knownAt, ui]);

  useEffect(() => {
    void analyze();
  }, [analyze]);

  return (
    <div className="flex h-full min-h-0 flex-col" data-testid="compare-studio">
      <div
        className="flex flex-wrap items-center gap-2 border-b px-4 py-2"
        style={{ borderColor: "var(--border)" }}
      >
        <div className="text-[13px] font-semibold">Entity Comparison Studio</div>
        <select
          className="rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
          style={{ borderColor: "var(--border)" }}
          value={pendingId}
          onChange={(event) => setPendingId(event.target.value)}
          data-testid="compare-entity-selector"
        >
          <option value="">Add entity…</option>
          {selectorOptions
            .filter((option) => !ui.entityIds.includes(option.id))
            .map((option) => (
              <option key={option.id} value={option.id}>
                {option.label}
              </option>
            ))}
        </select>
        <button
          type="button"
          className="rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          onClick={() => {
            if (!pendingId) {
              return;
            }
            setUi((current) => addCompareEntity(current, pendingId));
            setPendingId("");
          }}
          data-testid="compare-add-entity"
        >
          Add
        </button>
        {ui.entityIds.map((entityId) => (
          <button
            key={entityId}
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)" }}
            onClick={() => setUi((current) => removeCompareEntity(current, entityId))}
            data-testid={`compare-remove-${entityId}`}
          >
            {compareEntityLabel(entityId, view, entities)} ×
          </button>
        ))}
        {degreeChips.map((entityId) => (
          <button
            key={`chip-${entityId}`}
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)" }}
            disabled={ui.entityIds.includes(entityId) || ui.entityIds.length >= MAX_COMPARE_ENTITIES}
            onClick={() => setUi((current) => addCompareEntity(current, entityId))}
            data-testid={`compare-chip-${entityId}`}
          >
            + {compareEntityLabel(entityId, view, entities)}
          </button>
        ))}
        <button
          type="button"
          className="rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          disabled={!view}
          onClick={() => {
            if (!view) {
              return;
            }
            downloadCompareExport(
              formatCompareJson(view),
              compareExportFilename(caseId, ui.entityIds, "json"),
              "application/json",
            );
          }}
          data-testid="compare-export-json"
        >
          JSON
        </button>
        <button
          type="button"
          className="rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          disabled={!view}
          onClick={() => {
            if (!view) {
              return;
            }
            downloadCompareExport(
              formatCompareCsv(view),
              compareExportFilename(caseId, ui.entityIds, "csv"),
              "text/csv",
            );
          }}
          data-testid="compare-export-csv"
        >
          CSV
        </button>
        <button
          type="button"
          className="rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          disabled={!view}
          onClick={() => {
            if (!view) {
              return;
            }
            downloadCompareExport(
              formatCompareMarkdown(view),
              compareExportFilename(caseId, ui.entityIds, "md"),
              "text/markdown",
            );
          }}
          data-testid="compare-export-md"
        >
          Markdown
        </button>
      </div>
      {error && (
        <div className="px-4 py-2 text-[12px]" style={{ color: "var(--danger)" }} data-testid="compare-error">
          {error}
        </div>
      )}
      {busy && (
        <div className="px-4 py-2 text-[12px]" style={{ color: "var(--text-muted)" }} data-testid="compare-busy">
          Comparing visible entities…
        </div>
      )}
      {ui.entityIds.length < 2 && (
        <div className="px-4 py-3 text-[12px]" style={{ color: "var(--text-muted)" }} data-testid="compare-empty">
          Select 2–4 visible entities to build the side-by-side matrix.
        </div>
      )}
      {view && (
        <div className="min-h-0 flex-1 overflow-auto px-4 py-3">
          <div className="mb-3 grid gap-2 md:grid-cols-2 xl:grid-cols-4" data-testid="compare-profiles">
            {view.entities.map((entity) => (
              <button
                key={entity.id}
                type="button"
                className="rounded-[3px] border p-2 text-left text-[12px]"
                style={{ borderColor: "var(--border)" }}
                onClick={() => onSelectEntity(entity.id)}
                data-testid={`compare-profile-${entity.id}`}
              >
                <div className="font-semibold">{entity.label}</div>
                <div>
                  {entity.kind} · {entity.marking} · {entity.reliability_posture}
                </div>
                <div>
                  in {entity.in_degree} / out {entity.out_degree} · evidence {entity.evidence_count}
                </div>
                <ProvenanceBadge provenance={entity.provenance} />
              </button>
            ))}
          </div>
          <div className="mb-3" data-testid="compare-matrix">
            <div className="mb-1 text-[12px] font-semibold">Pairwise similarity</div>
            {view.pairwise.map((pair) => (
              <div
                key={pairKey(pair)}
                className="mb-2 rounded-[3px] border p-2 text-[12px]"
                style={{ borderColor: "var(--border)" }}
                data-testid={`compare-pair-${pair.left_id}-${pair.right_id}`}
              >
                <div>
                  {compareEntityLabel(pair.left_id, view, entities)} ↔{" "}
                  {compareEntityLabel(pair.right_id, view, entities)}
                </div>
                <div data-testid={`compare-verdict-${pair.left_id}-${pair.right_id}`}>
                  {pair.verdict} · composite {pair.composite_similarity}
                </div>
                <div>
                  neighbor Jaccard {pair.neighbor_jaccard} · evidence Jaccard {pair.evidence_jaccard} · hops{" "}
                  {pair.shortest_hop_distance ?? "∞"}
                </div>
                <button
                  type="button"
                  className="mt-1 rounded-[3px] border px-2 py-1 text-[11px]"
                  style={{ borderColor: "var(--border)" }}
                  onClick={() => onRunPathfinder(pair.left_id, pair.right_id)}
                  data-testid={`compare-pathfinder-${pair.left_id}-${pair.right_id}`}
                >
                  Run Pathfinder
                </button>
              </div>
            ))}
          </div>
          <div className="mb-3" data-testid="compare-property-diffs">
            <div className="mb-1 flex flex-wrap items-center gap-2 text-[12px] font-semibold">
              Property diffs
              {(["all", "differences", "shared"] as CompareDiffFilter[]).map((filter) => (
                <button
                  key={filter}
                  type="button"
                  className="rounded-[3px] border px-2 py-1 text-[11px] font-normal"
                  style={{
                    borderColor: ui.diffFilter === filter ? "var(--accent)" : "var(--border)",
                  }}
                  onClick={() => patch({ diffFilter: filter })}
                  data-testid={`compare-filter-${filter}`}
                >
                  {filter === "all" ? "All Keys" : filter === "differences" ? "Differences Only" : "Shared Only"}
                </button>
              ))}
            </div>
            <table className="w-full text-left text-[12px]">
              <thead>
                <tr>
                  <th>Key</th>
                  <th>Status</th>
                  {view.entities.map((entity) => (
                    <th key={entity.id}>{entity.label}</th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {visibleDiffs.map((row) => (
                  <tr key={row.key} data-testid={`compare-diff-${row.key}`}>
                    <td>{row.key}</td>
                    <td>{row.status}</td>
                    {row.cells.map((cell) => (
                      <td key={cell.entity_id}>
                        {cell.values.length === 0
                          ? "—"
                          : cell.values.map((value) => (
                              <div key={`${cell.entity_id}-${value.value}`}>
                                {value.value}{" "}
                                <ProvenanceBadge provenance={value.provenance} />
                                {value.nato_grade ? ` ${value.nato_grade}` : ""}
                              </div>
                            ))}
                      </td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <div className="mb-3" data-testid="compare-shared-neighbors">
            <div className="mb-1 text-[12px] font-semibold">Shared neighbors</div>
            {view.shared_neighbors.map((row) => (
              <button
                key={row.entity.id}
                type="button"
                className="mb-1 block text-left text-[12px]"
                onClick={() => onOpenDossier360(row.entity.id)}
                data-testid={`compare-neighbor-${row.entity.id}`}
              >
                {row.entity.label} · {row.predicates.join(", ")}
              </button>
            ))}
          </div>
          <div data-testid="compare-shared-evidence">
            <div className="mb-1 text-[12px] font-semibold">Shared evidence</div>
            {view.shared_evidence.map((row) => (
              <div key={row.id} className="text-[12px]" data-testid={`compare-evidence-${row.id}`}>
                {row.reference} {row.title} {row.nato_grade ?? ""}
              </div>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
