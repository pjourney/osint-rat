import { useCallback, useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import type { Dossier360View, Entity, Marking } from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import { AdmiraltyBadge } from "../../components/AdmiraltyBadge";
import {
  DOSSIER360_TABS,
  createInitialDossier360State,
  downloadDossier360Export,
  dossier360ExportFilename,
  filterEvidenceItems,
  filterRelationshipGroups,
  formatDossier360Json,
  formatDossier360Markdown,
  patchDossier360State,
  dossierSelectorOptions,
  reliabilityWarning,
  resolveDossierEntityId,
  uniqueCollectors,
  uniqueNatoGrades,
  visiblePropertyRows,
  type Dossier360UiState,
} from "./dossier360State";

type Props = {
  client: ApiClient;
  caseId: string;
  caseMarking?: Marking;
  asOf?: string;
  knownAt?: string;
  entities: Entity[];
  selectedEntityId: string | null;
  onSelectEntity: (entityId: string) => void;
  onOpenInGraph: (entityId: string) => void;
  onOpenLineage: (entityId: string) => void;
  onFindPaths: (entityId: string) => void;
  onOpenCompare: (entityId: string) => void;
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
      <div className="text-[10px] font-semibold uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
        {label}
      </div>
      <div className="mt-1 mono text-[15px] font-semibold">{value}</div>
    </div>
  );
}

export function Dossier360Studio({
  client,
  caseId,
  caseMarking = "tlp:clear",
  asOf = "",
  knownAt = "",
  entities,
  selectedEntityId,
  onSelectEntity,
  onOpenInGraph,
  onOpenLineage,
  onFindPaths,
  onOpenCompare,
}: Props) {
  const [ui, setUi] = useState<Dossier360UiState>(() => createInitialDossier360State(selectedEntityId));
  const [studio, setStudio] = useState<Dossier360View | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState(false);

  const selectorOptions = useMemo(
    () => dossierSelectorOptions(entities, studio?.visible_entities ?? null),
    [entities, studio],
  );
  const requestIds = useMemo(() => entities.map((entity) => entity.id), [entities]);
  const focusId = resolveDossierEntityId(selectedEntityId, ui.selectedEntityId, requestIds);

  const patch = useCallback((partial: Partial<Dossier360UiState>) => {
    setUi((current) => patchDossier360State(current, partial));
  }, []);

  useEffect(() => {
    if (selectedEntityId) {
      patch({ selectedEntityId });
    }
  }, [patch, selectedEntityId]);

  const reload = useCallback(async () => {
    if (!focusId) {
      setStudio(null);
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const next = await client.getDossier360(caseId, focusId, {
        markingCeiling: caseMarking,
        asOf: asOf.trim() || undefined,
        knownAt: knownAt.trim() || undefined,
      });
      setStudio(next);
      const requestedStillVisible = next.visible_entities.some((entity) => entity.id === focusId);
      if (
        next.identity.id !== focusId &&
        next.visible_entities.length > 0 &&
        !requestedStillVisible
      ) {
        patch({ selectedEntityId: next.identity.id });
        onSelectEntity(next.identity.id);
      }
    } catch (err) {
      setStudio(null);
      setError(err instanceof Error ? err.message : "failed to load dossier 360");
    } finally {
      setBusy(false);
    }
  }, [asOf, caseId, caseMarking, client, focusId, knownAt, onSelectEntity, patch]);

  useEffect(() => {
    setCopied(false);
  }, [focusId]);

  useEffect(() => {
    void reload();
  }, [reload]);

  const warning = studio ? reliabilityWarning(studio.identity.reliability_posture) : null;
  const relationships = useMemo(
    () =>
      studio
        ? filterRelationshipGroups(studio.relationships, ui.relationshipQuery, ui.directionFilter)
        : [],
    [studio, ui.directionFilter, ui.relationshipQuery],
  );
  const evidence = useMemo(
    () =>
      studio
        ? filterEvidenceItems(studio.evidence, ui.evidenceQuery, ui.collectorFilter, ui.natoFilter)
        : [],
    [studio, ui.collectorFilter, ui.evidenceQuery, ui.natoFilter],
  );

  const copyCitation = useCallback(async () => {
    if (!studio) {
      return;
    }
    try {
      await navigator.clipboard.writeText(studio.citation.token);
      setCopied(true);
    } catch {
      setCopied(false);
    }
  }, [studio]);

  return (
    <div className="flex h-full min-h-0 flex-col" data-testid="dossier360-studio">
      <div className="flex flex-wrap items-center gap-2 border-b px-4 py-2" style={{ borderColor: "var(--border)" }}>
        <div className="text-[13px] font-semibold">Entity Dossier 360</div>
        <select
          className="rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
          value={focusId ?? ""}
          onChange={(event) => {
            const next = event.target.value;
            patch({ selectedEntityId: next });
            onSelectEntity(next);
          }}
          data-testid="dossier360-entity-selector"
        >
          {selectorOptions.map((option) => (
            <option key={option.id} value={option.id}>
              {option.label}
            </option>
          ))}
        </select>
        {studio && (
          <>
            <MarkingPill marking={studio.identity.marking} />
            <ProvenanceBadge provenance={studio.identity.provenance} />
            {studio.identity.nato_best_grade && <AdmiraltyBadge grade={studio.identity.nato_best_grade} />}
          </>
        )}
        <button
          type="button"
          className="rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          onClick={() => void copyCitation()}
          data-testid="dossier360-copy-citation"
        >
          {copied ? "Copied citation" : "Copy [[entity:id]]"}
        </button>
        <button
          type="button"
          className="rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          onClick={() => focusId && onOpenInGraph(focusId)}
          data-testid="dossier360-search-around"
        >
          Search Around
        </button>
        <button
          type="button"
          className="rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          onClick={() => focusId && onOpenLineage(focusId)}
          data-testid="dossier360-view-lineage"
        >
          View Lineage
        </button>
        <button
          type="button"
          className="rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          onClick={() => focusId && onFindPaths(focusId)}
          data-testid="dossier360-find-paths"
        >
          Find Paths
        </button>
        <button
          type="button"
          className="rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          onClick={() => focusId && onOpenCompare(focusId)}
          data-testid="dossier360-compare"
        >
          Compare
        </button>
        <button
          type="button"
          className="rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          onClick={() => {
            if (!studio) {
              return;
            }
            downloadDossier360Export(
              formatDossier360Json(studio),
              dossier360ExportFilename(caseId, studio.identity.id, "json"),
              "application/json",
            );
          }}
          data-testid="dossier360-export-json"
        >
          JSON
        </button>
        <button
          type="button"
          className="rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          onClick={() => {
            if (!studio) {
              return;
            }
            downloadDossier360Export(
              formatDossier360Markdown(studio),
              dossier360ExportFilename(caseId, studio.identity.id, "md"),
              "text/markdown",
            );
          }}
          data-testid="dossier360-export-md"
        >
          Markdown
        </button>
      </div>

      {warning && (
        <div
          className="border-b px-4 py-2 text-[12px]"
          style={{ borderColor: "var(--border)", color: "var(--danger)" }}
          data-testid="dossier360-reliability-warning"
        >
          {warning}
        </div>
      )}

      {studio && (
        <div className="grid grid-cols-2 gap-2 px-4 py-3 md:grid-cols-4">
          <TelemetryTile label="In degree" value={studio.identity.in_degree} testId="dossier360-in-degree" />
          <TelemetryTile label="Out degree" value={studio.identity.out_degree} testId="dossier360-out-degree" />
          <TelemetryTile label="Total degree" value={studio.identity.total_degree} testId="dossier360-total-degree" />
          <TelemetryTile
            label="Reliability"
            value={studio.identity.reliability_posture}
            testId="dossier360-reliability"
          />
        </div>
      )}

      <div className="flex flex-wrap gap-1 border-b px-4 py-2" style={{ borderColor: "var(--border)" }}>
        {DOSSIER360_TABS.map((tab) => (
          <button
            key={tab.id}
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[11px]"
            style={{
              borderColor: ui.tab === tab.id ? "var(--accent)" : "var(--border)",
              color: ui.tab === tab.id ? "var(--accent)" : "var(--text-muted)",
            }}
            onClick={() => patch({ tab: tab.id })}
            data-testid={`dossier360-tab-${tab.id}`}
          >
            {tab.label}
          </button>
        ))}
      </div>

      {error && (
        <div className="px-4 py-2 text-[12px]" style={{ color: "var(--danger)" }} data-testid="dossier360-error">
          {error}
        </div>
      )}
      {busy && !studio && (
        <div className="px-4 py-3 text-[12px]" style={{ color: "var(--text-muted)" }}>
          Loading dossier…
        </div>
      )}

      {studio && ui.tab === "properties" && (
        <div className="min-h-0 flex-1 overflow-auto px-4 py-3" data-testid="dossier360-properties">
          <label className="mb-2 flex items-center gap-2 text-[12px]">
            <input
              type="checkbox"
              checked={ui.showHistorical}
              onChange={(event) => patch({ showHistorical: event.target.checked })}
              data-testid="dossier360-historical-toggle"
            />
            Show historical values
          </label>
          <table className="w-full text-left text-[12px]">
            <thead>
              <tr>
                <th>Key</th>
                <th>Value</th>
                <th>Provenance</th>
                <th>NATO</th>
                <th>Status</th>
              </tr>
            </thead>
            <tbody>
              {studio.properties.flatMap((group) =>
                visiblePropertyRows(group, ui.showHistorical).map((row) => (
                  <tr key={row.id} data-testid={`dossier360-property-${row.id}`}>
                    <td>
                      {group.key}
                      {group.has_conflict && (
                        <span className="ml-1 text-[10px] uppercase" data-testid={`dossier360-conflict-${group.key}`}>
                          Conflict
                        </span>
                      )}
                    </td>
                    <td>{row.value}</td>
                    <td>{row.provenance_badge}</td>
                    <td>{row.nato_grade ?? "—"}</td>
                    <td>{row.is_active ? "canonical" : "historical"}</td>
                  </tr>
                )),
              )}
            </tbody>
          </table>
        </div>
      )}

      {studio && ui.tab === "relationships" && (
        <div className="min-h-0 flex-1 overflow-auto px-4 py-3" data-testid="dossier360-relationships">
          <div className="mb-2 flex flex-wrap gap-2">
            <input
              className="rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
              style={{ borderColor: "var(--border)" }}
              value={ui.relationshipQuery}
              onChange={(event) => patch({ relationshipQuery: event.target.value })}
              placeholder="Filter predicate or neighbor"
              data-testid="dossier360-relationship-filter"
            />
            <select
              className="rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
              style={{ borderColor: "var(--border)" }}
              value={ui.directionFilter}
              onChange={(event) => {
                const value = event.target.value;
                if (value === "all" || value === "outgoing" || value === "incoming") {
                  patch({ directionFilter: value });
                }
              }}
              data-testid="dossier360-direction-filter"
            >
              <option value="all">All directions</option>
              <option value="outgoing">Outgoing</option>
              <option value="incoming">Incoming</option>
            </select>
          </div>
          {relationships.map((group) => (
            <div key={`${group.direction}:${group.predicate}`} className="mb-3">
              <div className="mb-1 text-[11px] font-semibold uppercase" style={{ color: "var(--text-muted)" }}>
                {group.direction} · {group.predicate}
              </div>
              {group.links.map((link) => (
                <button
                  key={link.id}
                  type="button"
                  className="mb-1 flex w-full items-center justify-between rounded-[3px] border px-2 py-1 text-left text-[12px]"
                  style={{ borderColor: "var(--border)" }}
                  onClick={() => {
                    patch({ selectedEntityId: link.neighbor.id });
                    onSelectEntity(link.neighbor.id);
                  }}
                  data-testid={`dossier360-pivot-${link.neighbor.id}`}
                >
                  <span>
                    {link.neighbor.label} · {link.confidence} · {link.provenance_badge}
                  </span>
                  <span>{link.nato_grade ?? "ungraded"}</span>
                </button>
              ))}
            </div>
          ))}
        </div>
      )}

      {studio && ui.tab === "evidence" && (
        <div className="min-h-0 flex-1 overflow-auto px-4 py-3" data-testid="dossier360-evidence">
          <div className="mb-2 flex flex-wrap gap-2">
            <input
              className="rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
              style={{ borderColor: "var(--border)" }}
              value={ui.evidenceQuery}
              onChange={(event) => patch({ evidenceQuery: event.target.value })}
              placeholder="Filter evidence"
              data-testid="dossier360-evidence-filter"
            />
            <select
              className="rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
              style={{ borderColor: "var(--border)" }}
              value={ui.collectorFilter}
              onChange={(event) => patch({ collectorFilter: event.target.value })}
              data-testid="dossier360-collector-filter"
            >
              <option value="">All collectors</option>
              {uniqueCollectors(studio.evidence).map((collector) => (
                <option key={collector} value={collector}>
                  {collector}
                </option>
              ))}
            </select>
            <select
              className="rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
              style={{ borderColor: "var(--border)" }}
              value={ui.natoFilter}
              onChange={(event) => patch({ natoFilter: event.target.value })}
              data-testid="dossier360-nato-filter"
            >
              <option value="">All NATO grades</option>
              {uniqueNatoGrades(studio.evidence).map((grade) => (
                <option key={grade} value={grade}>
                  {grade}
                </option>
              ))}
            </select>
          </div>
          {evidence.map((item) => (
            <div
              key={`${item.kind}:${item.id}`}
              className="mb-2 rounded-[3px] border px-3 py-2 text-[12px]"
              style={{ borderColor: "var(--border)" }}
              data-testid={`dossier360-evidence-${item.id}`}
            >
              <div className="font-semibold">
                {item.reference} {item.title}
              </div>
              <div style={{ color: "var(--text-muted)" }}>
                {item.source} · {item.provenance_badge} · {item.nato_grade ?? "ungraded"} · {item.collected_at}
              </div>
              <div>{item.excerpt}</div>
            </div>
          ))}
        </div>
      )}

      {studio && ui.tab === "context" && (
        <div className="min-h-0 flex-1 overflow-auto px-4 py-3" data-testid="dossier360-context">
          <section className="mb-4">
            <h3 className="mb-2 text-[12px] font-semibold">Cross-case appearances</h3>
            {studio.cross_case.length === 0 && <div className="text-[12px]">No visible cross-case matches.</div>}
            {studio.cross_case.map((hit) => (
              <div
                key={`${hit.investigation_id}:${hit.entity_id}`}
                className="mb-2 rounded-[3px] border px-3 py-2 text-[12px]"
                style={{ borderColor: "var(--border)" }}
                data-testid={`dossier360-cross-${hit.entity_id}`}
              >
                {hit.investigation_name} · {hit.label} · {hit.match_reason}
              </div>
            ))}
          </section>
          <section className="mb-4">
            <h3 className="mb-2 text-[12px] font-semibold">ACH hypotheses</h3>
            {studio.hypotheses.map((hit) => (
              <div key={hit.id} className="mb-1 text-[12px]" data-testid={`dossier360-hypothesis-${hit.id}`}>
                {hit.reference} {hit.title} · {hit.status}
              </div>
            ))}
          </section>
          <section className="mb-4">
            <h3 className="mb-2 text-[12px] font-semibold">Watchlist alerts</h3>
            {studio.alerts.map((hit) => (
              <div key={hit.id} className="mb-1 text-[12px]" data-testid={`dossier360-alert-${hit.id}`}>
                {hit.rule_name} · {hit.severity} · {hit.title}
              </div>
            ))}
          </section>
          <section>
            <h3 className="mb-2 text-[12px] font-semibold">V17 merge lineage</h3>
            {studio.merges.map((hit) => (
              <div key={hit.id} className="mb-1 text-[12px]" data-testid={`dossier360-merge-${hit.id}`}>
                {hit.kept_label} ← {hit.absorbed_label} · {hit.status}
              </div>
            ))}
          </section>
        </div>
      )}
    </div>
  );
}
