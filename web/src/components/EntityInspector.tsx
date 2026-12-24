import { useEffect, useMemo, useState, type ReactNode } from "react";
import { Check, Copy, Link2, Radar, Search, X } from "lucide-react";
import type { ApiClient } from "../api/client";
import { fieldMap } from "../api/client";
import type {
  CaseEvent,
  Entity,
  Finding,
  LinkPredictionReport,
  ObjectExplorerView,
  PredictedLink,
  SearchAroundView,
  Source,
} from "../api/types";
import { entityDisplay, formatTimestamp, kindOf } from "../lib/format";
import {
  copyTextToClipboard,
  predictedLeadCounterpart,
  summarizeAdmiralty,
  type ExplorerTab,
} from "../lib/objectExplorer";
import { AdmiraltyBadge } from "./AdmiraltyBadge";
import { MarkingPill } from "./MarkingPill";
import { ProvenanceBadge } from "./ProvenanceBadge";

export type EntityInspectorProps = {
  open: boolean;
  client: ApiClient | null;
  caseId: string | null;
  entity: Entity | null;
  explorer: ObjectExplorerView | null;
  neighborhood: SearchAroundView | null;
  findings: Finding[];
  sources: Source[];
  events: CaseEvent[];
  onClose: () => void;
  onSelectNeighbor: (entityId: string) => void;
  onSearchAround: (entityId: string) => void;
  onPredictInGraph: (entityId: string) => void;
  onAuthorLink: (fromId: string, toId?: string) => void;
  onOpenPivot: () => void;
  onSetPathSource?: (entityId: string) => void;
  onSetPathTarget?: (entityId: string) => void;
  onEgoDiff?: (entityId: string) => void;
  onOpenDossier360?: (entityId: string) => void;
  onFindPaths?: (entityId: string) => void;
  onOpenCompare?: (entityId: string) => void;
};

export function EntityInspector({
  open,
  client,
  caseId,
  entity,
  explorer,
  neighborhood,
  findings,
  sources,
  events,
  onClose,
  onSelectNeighbor,
  onSearchAround,
  onPredictInGraph,
  onAuthorLink,
  onOpenPivot,
  onSetPathSource,
  onSetPathTarget,
  onEgoDiff,
  onOpenDossier360,
  onFindPaths,
  onOpenCompare,
}: EntityInspectorProps) {
  const [tab, setTab] = useState<ExplorerTab>("properties");
  const [expandedKeys, setExpandedKeys] = useState<Record<string, boolean>>({});
  const [copied, setCopied] = useState(false);
  const [predictReport, setPredictReport] = useState<LinkPredictionReport | null>(null);
  const [predictBusy, setPredictBusy] = useState(false);
  const [predictError, setPredictError] = useState<string | null>(null);
  const [predictRequested, setPredictRequested] = useState(false);

  useEffect(() => {
    setTab("properties");
    setExpandedKeys({});
    setCopied(false);
    setPredictReport(null);
    setPredictBusy(false);
    setPredictError(null);
    setPredictRequested(false);
  }, [entity?.id, caseId]);

  useEffect(() => {
    if (!predictRequested || !client || !caseId || !entity) {
      return;
    }
    const controller = new AbortController();
    let cancelled = false;
    setPredictBusy(true);
    setPredictError(null);
    void (async () => {
      try {
        const report = await client.graphPredict(caseId, {
          entityId: entity.id,
          limit: 8,
          signal: controller.signal,
        });
        if (cancelled || controller.signal.aborted) {
          return;
        }
        setPredictReport(report);
        setPredictBusy(false);
      } catch (err) {
        if (cancelled || controller.signal.aborted) {
          return;
        }
        setPredictReport(null);
        setPredictBusy(false);
        setPredictError(err instanceof Error ? err.message : "predict failed");
      }
    })();
    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [caseId, client, entity, predictRequested]);

  const propertyGroups = explorer?.property_assertions ?? [];

  const admiralty = useMemo(() => {
    if (!entity) {
      return { grades: [] as Array<{ sourceId: string; reference: string; title: string; grade: string | null }>, strongest: null as string | null };
    }
    if (explorer?.admiralty) {
      return {
        grades: explorer.admiralty.sources.map((source) => ({
          sourceId: source.source_id,
          reference: source.reference,
          title: source.title,
          grade: source.grade ?? null,
        })),
        strongest: explorer.admiralty.strongest ?? null,
      };
    }
    return summarizeAdmiralty(entity, sources, []);
  }, [entity, explorer, sources]);

  const corroboration = explorer?.corroboration;

  if (!open || !entity) {
    return null;
  }
  const focusedEntity: Entity = entity;

  const fields = fieldMap(focusedEntity.fields);
  const marking = fields.marking ?? "unmarked";
  const neighbors = (neighborhood?.nodes ?? []).filter(
    (node) => node.id !== focusedEntity.id && node.hop > 0,
  );
  const linkedFindings =
    explorer && explorer.findings.length > 0
      ? explorer.findings
      : findings
          .filter((finding) =>
            finding.source_ids.some((sourceId) => focusedEntity.source_ids.includes(sourceId)),
          )
          .map((finding) => ({
            reference: `F-${finding.seq}`,
            title: finding.title,
            provenance: finding.provenance,
          }));
  const linkedEvents =
    explorer && explorer.events.length > 0
      ? explorer.events
      : events
          .filter((event) => (event.entity_ids ?? []).includes(focusedEntity.id))
          .map((event) => ({
            id: event.id,
            reference: `V-${event.seq}`,
            title: event.title,
            started_at: event.started_at ?? event.created_at,
            provenance: event.provenance,
          }));
  const pivot = explorer?.pivot;
  const explorerSources = explorer?.sources ?? [];

  async function handleCopyId() {
    const ok = await copyTextToClipboard(focusedEntity.id);
    if (ok) {
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    }
  }

  function handlePredictLinks() {
    setTab("connections");
    setPredictRequested(true);
  }

  return (
    <aside
      className="flex h-full flex-col border-l animate-drawer-in"
      style={{
        width: "var(--inspector-width)",
        background: "var(--bg-1)",
        borderColor: "var(--border)",
      }}
      data-testid="entity-inspector"
    >
      <div className="flex items-start gap-2 border-b px-3 py-3" style={{ borderColor: "var(--border)" }}>
        <div className="min-w-0 flex-1">
          <div className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
            {explorer?.short_ref ?? `E-${focusedEntity.seq}`} · {kindOf(focusedEntity)}
          </div>
          <h2 className="truncate text-[14px] font-semibold tracking-tight">
            {explorer?.title ?? entityDisplay(focusedEntity)}
          </h2>
          <div className="mono mt-0.5 truncate text-[11px]" style={{ color: "var(--text-muted)" }}>
            {focusedEntity.value}
          </div>
        </div>
        <button
          type="button"
          onClick={onClose}
          className="rounded-[3px] p-1"
          style={{ color: "var(--text-muted)" }}
          aria-label="Close inspector"
        >
          <X size={14} />
        </button>
      </div>

      <div className="flex flex-wrap items-center gap-2 border-b px-3 py-2" style={{ borderColor: "var(--border)" }}>
        <span
          className="mono rounded-[2px] border px-1.5 py-[1px] text-[10px] font-semibold uppercase"
          style={{ borderColor: "var(--border-strong)", color: "var(--text-muted)" }}
          data-testid="entity-kind-badge"
        >
          {kindOf(focusedEntity)}
        </span>
        <ProvenanceBadge provenance={focusedEntity.provenance} />
        <MarkingPill marking={marking} />
        {admiralty.strongest && <AdmiraltyBadge grade={admiralty.strongest} />}
      </div>

      <div
        className="flex flex-wrap gap-1.5 border-b px-3 py-2"
        style={{ borderColor: "var(--border)" }}
        data-testid="inspector-toolbar"
      >
        <ActionChip
          icon={<Search size={11} />}
          label="Search Around"
          onClick={() => onSearchAround(focusedEntity.id)}
          testId="inspector-search-around"
        />
        {onOpenDossier360 && (
          <ActionChip
            icon={<Radar size={11} />}
            label="Open 360° Dossier"
            onClick={() => onOpenDossier360(focusedEntity.id)}
            testId="inspector-open-dossier360"
          />
        )}
        {onFindPaths && (
          <ActionChip
            icon={<Radar size={11} />}
            label="Find Paths"
            onClick={() => onFindPaths(focusedEntity.id)}
            testId="inspector-find-paths"
          />
        )}
        {onOpenCompare && (
          <ActionChip
            icon={<Radar size={11} />}
            label="Compare"
            onClick={() => onOpenCompare(focusedEntity.id)}
            testId="inspector-compare"
          />
        )}
        <ActionChip
          icon={<Radar size={11} />}
          label="Predict Links"
          onClick={handlePredictLinks}
          testId="inspector-predict-links"
        />
        <ActionChip
          icon={<Link2 size={11} />}
          label="Author Link…"
          onClick={() => onAuthorLink(focusedEntity.id)}
          testId="inspector-author-link"
        />
        <ActionChip
          icon={copied ? <Check size={11} /> : <Copy size={11} />}
          label={copied ? "Copied" : "Copy ID"}
          onClick={() => void handleCopyId()}
          testId="inspector-copy-id"
        />
        {onSetPathSource && (
          <ActionChip
            label="Set Path Source"
            onClick={() => onSetPathSource(focusedEntity.id)}
            testId="inspector-path-source"
          />
        )}
        {onSetPathTarget && (
          <ActionChip
            label="Set Path Target"
            onClick={() => onSetPathTarget(focusedEntity.id)}
            testId="inspector-path-target"
          />
        )}
        {onEgoDiff && (
          <ActionChip
            label="Ego Diff"
            onClick={() => onEgoDiff(focusedEntity.id)}
            testId="inspector-ego-diff"
          />
        )}
      </div>

      <div
        className="flex border-b"
        style={{ borderColor: "var(--border)" }}
        role="tablist"
        aria-label="Object Explorer tabs"
      >
        {(
          [
            ["properties", "Properties"],
            ["connections", "Connections"],
            ["evidence", "Evidence"],
          ] as const
        ).map(([id, label]) => {
          const active = tab === id;
          return (
            <button
              key={id}
              type="button"
              role="tab"
              aria-selected={active}
              className="flex-1 px-2 py-2 text-[10px] font-semibold uppercase tracking-[0.12em]"
              style={{
                color: active ? "var(--text)" : "var(--text-faint)",
                borderBottom: active ? "2px solid var(--accent)" : "2px solid transparent",
                background: active ? "var(--bg-2)" : "transparent",
              }}
              onClick={() => setTab(id)}
              data-testid={`inspector-tab-${id}`}
            >
              {label}
            </button>
          );
        })}
      </div>

      <div className="scroll-thin flex-1 overflow-auto p-3">
        {tab === "properties" && (
          <Section title="Properties & History">
            {propertyGroups.length === 0 ? (
              <Empty>No assertions</Empty>
            ) : (
              <ul className="space-y-2">
                {propertyGroups.map((group) => {
                  const expanded = expandedKeys[group.key] ?? group.has_conflict;
                  return (
                    <li
                      key={group.key}
                      className="rounded-[3px] border px-2 py-2"
                      style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                      data-testid={`property-group-${group.key}`}
                    >
                      <button
                        type="button"
                        className="flex w-full items-center gap-2 text-left"
                        onClick={() =>
                          setExpandedKeys((prev) => ({
                            ...prev,
                            [group.key]: !expanded,
                          }))
                        }
                      >
                        <span className="mono text-[11px] font-semibold">{group.key}</span>
                        {group.has_conflict && (
                          <span
                            className="mono rounded-[2px] border px-1.5 py-[1px] text-[9px] font-semibold uppercase"
                            style={{
                              color: "var(--warn)",
                              borderColor: "rgba(200, 118, 25, 0.55)",
                              background: "rgba(200, 118, 25, 0.16)",
                            }}
                            data-testid={`conflict-badge-${group.key}`}
                          >
                            Conflict
                          </span>
                        )}
                        <span className="ml-auto mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                          {group.assertions.length}
                        </span>
                      </button>
                      {expanded && (
                        <ul className="mt-2 space-y-1.5 border-t pt-2" style={{ borderColor: "var(--border)" }}>
                          {group.assertions.map((row) => (
                            <li key={row.id} className="text-[11px]" data-testid={`assertion-row-${row.id}`}>
                              <div className="flex flex-wrap items-center gap-1.5">
                                <ProvenanceBadge
                                  provenance={row.provenance_key || row.provenance}
                                  title={row.provenance}
                                />
                                {!row.is_active && (
                                  <span className="mono text-[9px]" style={{ color: "var(--text-faint)" }}>
                                    superseded
                                  </span>
                                )}
                                {row.admiralty && <AdmiraltyBadge grade={row.admiralty} />}
                              </div>
                              <div className="mt-0.5 break-all">{row.value}</div>
                              <div className="mono mt-0.5 text-[10px]" style={{ color: "var(--text-faint)" }}>
                                {formatTimestamp(row.valid_from ?? row.observed_at ?? row.asserted_at)}
                              </div>
                            </li>
                          ))}
                        </ul>
                      )}
                    </li>
                  );
                })}
              </ul>
            )}
          </Section>
        )}

        {tab === "connections" && (
          <>
            <Section title="1-Hop Neighbors">
              {neighbors.length === 0 ? (
                <Empty>No neighbors</Empty>
              ) : (
                <ul className="space-y-1">
                  {neighbors.map((node) => (
                    <li key={node.id}>
                      <button
                        type="button"
                        className="flex w-full items-center gap-2 rounded-[3px] border px-2 py-1.5 text-left hover:border-[var(--border-strong)]"
                        style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                        onClick={() => onSelectNeighbor(node.id)}
                      >
                        <span className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                          {node.reference}
                        </span>
                        <span className="min-w-0 flex-1 truncate text-[11px]">
                          {node.label || node.value}
                        </span>
                        <ProvenanceBadge provenance={node.provenance} />
                      </button>
                    </li>
                  ))}
                </ul>
              )}
            </Section>

            <Section title="Predicted Leads (ANL)">
              <div className="mb-2 flex flex-wrap gap-1.5">
                <ActionChip
                  label={predictBusy ? "Loading…" : predictRequested ? "Refresh Leads" : "Load Leads"}
                  onClick={() => setPredictRequested(true)}
                  testId="inspector-load-predict"
                />
                <ActionChip
                  label="Open in Graph"
                  onClick={() => onPredictInGraph(focusedEntity.id)}
                  testId="inspector-predict-in-graph"
                />
              </div>
              {predictError && (
                <div className="mb-2 text-[11px]" style={{ color: "var(--danger)" }} data-testid="predict-error">
                  {predictError}
                </div>
              )}
              {!predictRequested ? (
                <Empty>Load analytical leads on demand — never auto-linked.</Empty>
              ) : predictBusy ? (
                <Empty>Computing shared-neighbor leads…</Empty>
              ) : !predictReport || predictReport.predictions.length === 0 ? (
                <Empty>No predicted leads</Empty>
              ) : (
                <ul className="space-y-2" data-testid="predicted-leads">
                  {predictReport.predictions.map((lead) => (
                    <PredictedLeadRow
                      key={`${lead.from_id}:${lead.to_id}`}
                      lead={lead}
                      entityId={focusedEntity.id}
                      onAuthor={(toId) => onAuthorLink(focusedEntity.id, toId)}
                    />
                  ))}
                </ul>
              )}
            </Section>
          </>
        )}

        {tab === "evidence" && (
          <>
            <Section title="Findings">
              {linkedFindings.length === 0 ? (
                <Empty>No linked findings</Empty>
              ) : (
                <ul className="space-y-2">
                  {linkedFindings.map((finding) => (
                    <li
                      key={finding.reference}
                      className="rounded-[3px] border px-2 py-2"
                      style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                    >
                      <div className="flex items-center gap-2">
                        <span className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                          {finding.reference}
                        </span>
                        <ProvenanceBadge provenance={finding.provenance} />
                      </div>
                      <div className="mt-1 text-[12px]">{finding.title}</div>
                    </li>
                  ))}
                </ul>
              )}
            </Section>

            <Section title="Sources & Admiralty">
              {admiralty.grades.length === 0 && explorerSources.length === 0 ? (
                <Empty>No linked sources</Empty>
              ) : (
                <ul className="space-y-2">
                  {admiralty.grades.length > 0
                    ? admiralty.grades.map((grade) => (
                        <li
                          key={grade.sourceId}
                          className="flex items-center gap-2 rounded-[3px] border px-2 py-2"
                          style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                        >
                          <span className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                            {grade.reference}
                          </span>
                          <span className="min-w-0 flex-1 truncate text-[11px]">{grade.title}</span>
                          <AdmiraltyBadge grade={grade.grade} />
                        </li>
                      ))
                    : explorerSources.map((source) => (
                        <li
                          key={source.reference}
                          className="flex items-center gap-2 rounded-[3px] border px-2 py-2"
                          style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                        >
                          <span className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                            {source.reference}
                          </span>
                          <span className="min-w-0 flex-1 truncate text-[11px]">{source.title}</span>
                          <ProvenanceBadge provenance={source.provenance} />
                        </li>
                      ))}
                </ul>
              )}
              {corroboration && (
                <div className="mono mt-2 text-[10px]" style={{ color: "var(--text-faint)" }}>
                  Corroboration · {corroboration.corroborated} ok ·{" "}
                  {corroboration.single_origin_echo} echo · {corroboration.uncorroborated} single ·{" "}
                  {corroboration.circular_warning_count} warn
                </div>
              )}
            </Section>

            <Section title="Events">
              {linkedEvents.length === 0 ? (
                <Empty>No events</Empty>
              ) : (
                <ul className="space-y-2">
                  {linkedEvents.map((event) => (
                    <li
                      key={"id" in event && event.id ? event.id : event.reference}
                      className="rounded-[3px] border px-2 py-2"
                      style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                    >
                      <div className="flex items-center gap-2">
                        <span className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                          {event.reference}
                        </span>
                        <ProvenanceBadge provenance={event.provenance} />
                      </div>
                      <div className="mt-1 text-[12px]">{event.title}</div>
                      <div className="mono mt-1 text-[10px]" style={{ color: "var(--text-faint)" }}>
                        {formatTimestamp(event.started_at)}
                      </div>
                    </li>
                  ))}
                </ul>
              )}
            </Section>

            <Section title="Cross-Case Pivot">
              {!pivot ? (
                <Empty>No pivot summary</Empty>
              ) : (
                <div
                  className="rounded-[3px] border px-2 py-2"
                  style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                  data-testid="pivot-summary"
                >
                  <div className="text-[12px]">
                    {pivot.has_cross_case_matches
                      ? `Appears in ${pivot.other_case_count} other accessible case(s) (${pivot.other_match_count} match${pivot.other_match_count === 1 ? "" : "es"}).`
                      : "No cross-case matches under this case’s marking ceiling."}
                  </div>
                  <div className="mono mt-1 text-[10px]" style={{ color: "var(--text-faint)" }}>
                    {pivot.value}
                    {pivot.kind ? ` · ${pivot.kind}` : ""} · {pivot.case_count} case(s) total
                  </div>
                  <div className="mt-2">
                    <ActionChip
                      label="Open Pivot Workbench"
                      onClick={onOpenPivot}
                      testId="inspector-open-pivot"
                    />
                  </div>
                </div>
              )}
            </Section>
          </>
        )}
      </div>
    </aside>
  );
}

function PredictedLeadRow({
  lead,
  entityId,
  onAuthor,
}: {
  lead: PredictedLink;
  entityId: string;
  onAuthor: (toId: string) => void;
}) {
  const other = predictedLeadCounterpart(lead, entityId);
  return (
    <li
      className="rounded-[3px] border px-2 py-2"
      style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
      data-testid={`predicted-lead-${lead.from_id}-${lead.to_id}`}
    >
      <div className="flex items-center gap-2">
        <ProvenanceBadge provenance="analytical" title="ANL analytical lead" />
        <span className="min-w-0 flex-1 truncate text-[12px] font-medium">{other.label}</span>
      </div>
      <div className="mono mt-1 text-[10px]" style={{ color: "var(--text-faint)" }}>
        AA {lead.adamic_adar.toFixed(3)} · Jaccard {lead.jaccard.toFixed(3)} · shared{" "}
        {lead.common_neighbors}
      </div>
      {lead.shared_neighbor_labels.length > 0 && (
        <div className="mt-1 truncate text-[10px]" style={{ color: "var(--text-muted)" }}>
          via {lead.shared_neighbor_labels.slice(0, 4).join(", ")}
        </div>
      )}
      <div className="mt-2">
        <ActionChip
          label="Author Link…"
          onClick={() => onAuthor(other.id)}
          testId={`author-predicted-${other.id}`}
        />
      </div>
    </li>
  );
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="mb-4">
      <h3
        className="mb-2 text-[10px] font-semibold uppercase tracking-[0.14em]"
        style={{ color: "var(--text-faint)" }}
      >
        {title}
      </h3>
      {children}
    </section>
  );
}

function Empty({ children }: { children: ReactNode }) {
  return (
    <div className="text-[11px]" style={{ color: "var(--text-faint)" }}>
      {children}
    </div>
  );
}

function ActionChip({
  label,
  onClick,
  testId,
  icon,
}: {
  label: string;
  onClick: () => void;
  testId: string;
  icon?: ReactNode;
}) {
  return (
    <button
      type="button"
      className="inline-flex items-center gap-1 rounded-[3px] border px-2 py-1 text-[10px]"
      style={{ borderColor: "var(--border)", background: "var(--bg-2)", color: "var(--text-muted)" }}
      onClick={onClick}
      data-testid={testId}
    >
      {icon}
      {label}
    </button>
  );
}
