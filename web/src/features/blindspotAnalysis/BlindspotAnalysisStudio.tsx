import { useCallback, useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import type {
  AppView,
  BlindSpotFinding,
  BlindSpotStudioView,
  BlindSpotTargetStudio,
  Marking,
} from "../../api/types";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import {
  BLINDSPOT_CATEGORIES,
  BLINDSPOT_SEVERITIES,
  CATEGORY_LABELS,
  TARGET_STUDIO_LABELS,
  clampStaleDays,
  createInitialBlindSpotState,
  downloadBlindSpotExport,
  filterBlindSpots,
  formatBlindSpotCsv,
  formatBlindSpotJson,
  formatBlindSpotMarkdown,
  gaugeStrokeDash,
  blindSpotExportFilename,
  patchBlindSpotState,
  provenanceBadges,
  sortCollectorMatrix,
  toBlindSpotStudioQuery,
  type BlindSpotUiState,
} from "./blindspotAnalysisState";

type Props = {
  client: ApiClient;
  caseId: string;
  caseMarking?: Marking;
  asOf?: string;
  knownAt?: string;
  selectedEntityId: string | null;
  onSelectEntity: (entityId: string) => void;
  onOpenDossier360: (entityId: string) => void;
  onOpenStudio: (view: AppView) => void;
};

const MARKING_CHOICES: Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];
const GAUGE_RADIUS = 42;
const CONTROL = "rounded-[3px] border px-2 py-1 text-[12px] bg-transparent";

const PIVOTS: BlindSpotTargetStudio[] = [
  "playbooks",
  "collectors",
  "ach",
  "evidenceVault",
  "assertionConflicts",
  "dossier360",
  "releaseReadiness",
];

export function BlindspotAnalysisStudio({
  client,
  caseId,
  caseMarking = "tlp:clear",
  asOf = "",
  knownAt = "",
  selectedEntityId,
  onSelectEntity,
  onOpenDossier360,
  onOpenStudio,
}: Props) {
  const [ui, setUi] = useState<BlindSpotUiState>(() => createInitialBlindSpotState(caseMarking));
  const [view, setView] = useState<BlindSpotStudioView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const patch = useCallback((partial: Partial<BlindSpotUiState>) => {
    setUi((current) => patchBlindSpotState(current, partial));
  }, []);

  const load = useCallback(async () => {
    const query = toBlindSpotStudioQuery(ui, {
      markingCeiling: caseMarking,
      asOf: asOf.trim() || undefined,
      knownAt: knownAt.trim() || undefined,
    });
    setBusy(true);
    setError(null);
    try {
      const next = await client.getBlindSpotStudio(caseId, query);
      setView(next);
    } catch (err) {
      setView(null);
      setError(err instanceof Error ? err.message : "blind-spot analysis failed");
    } finally {
      setBusy(false);
    }
  }, [asOf, caseId, caseMarking, client, knownAt, ui]);

  useEffect(() => {
    void load();
  }, [load]);

  const findings = useMemo(() => (view ? filterBlindSpots(view.blind_spots, ui) : []), [ui, view]);
  const selected =
    findings.find((row) => row.finding_id === ui.selectedFindingId) ?? findings[0] ?? null;
  const gauge = gaugeStrokeDash(view?.resilience_score ?? 0, GAUGE_RADIUS);
  const matrix = view ? sortCollectorMatrix(view.collector_matrix) : [];

  return (
    <div className="flex h-full min-h-0 flex-col overflow-hidden" data-testid="blindspot-analysis-studio">
      <header
        className="flex flex-wrap items-center gap-2 border-b px-3 py-2"
        style={{ borderColor: "var(--border)" }}
      >
        <div>
          <div className="text-[11px] uppercase tracking-wide" style={{ color: "var(--text-muted)" }}>
            Red Team
          </div>
          <div className="text-[15px] font-semibold">Blind-Spot Analysis</div>
        </div>
        <label className="text-[12px]">
          stale_days
          <input
            className="ml-2 w-16 rounded-[3px] border bg-transparent px-1 py-0.5"
            style={{ borderColor: "var(--border)" }}
            type="number"
            min={1}
            max={3650}
            value={ui.staleDays}
            data-testid="blindspot-stale-days"
            onChange={(event) => patch({ staleDays: clampStaleDays(Number(event.target.value)) })}
          />
        </label>
        <select
          className={CONTROL}
          style={{ borderColor: "var(--border)" }}
          value={ui.severityFilter}
          data-testid="blindspot-severity-filter"
          onChange={(event) =>
            patch({
              severityFilter: event.target.value as BlindSpotUiState["severityFilter"],
            })
          }
        >
          <option value="all">All severities</option>
          {BLINDSPOT_SEVERITIES.map((severity) => (
            <option key={severity} value={severity}>
              {severity}
            </option>
          ))}
        </select>
        <select
          className={CONTROL}
          style={{ borderColor: "var(--border)" }}
          value={ui.categoryFilter}
          data-testid="blindspot-category-filter"
          onChange={(event) =>
            patch({
              categoryFilter: event.target.value as BlindSpotUiState["categoryFilter"],
            })
          }
        >
          <option value="all">All categories</option>
          {BLINDSPOT_CATEGORIES.map((category) => (
            <option key={category} value={category}>
              {CATEGORY_LABELS[category]}
            </option>
          ))}
        </select>
        <select
          className={CONTROL}
          style={{ borderColor: "var(--border)" }}
          value={ui.markingCeiling}
          data-testid="blindspot-tlp-ceiling"
          onChange={(event) => patch({ markingCeiling: event.target.value as Marking | "" })}
        >
          <option value="">Case ceiling</option>
          {MARKING_CHOICES.map((marking) => (
            <option key={marking} value={marking}>
              {marking}
            </option>
          ))}
        </select>
        <button
          type="button"
          className={CONTROL}
          style={{ borderColor: "var(--border)" }}
          data-testid="blindspot-export-json"
          disabled={!view}
          onClick={() => {
            if (!view) {
              return;
            }
            downloadBlindSpotExport(
              formatBlindSpotJson(view),
              blindSpotExportFilename(caseId, "json"),
              "application/json",
            );
          }}
        >
          JSON
        </button>
        <button
          type="button"
          className={CONTROL}
          style={{ borderColor: "var(--border)" }}
          data-testid="blindspot-export-csv"
          disabled={!view}
          onClick={() => {
            if (!view) {
              return;
            }
            downloadBlindSpotExport(
              formatBlindSpotCsv(view),
              blindSpotExportFilename(caseId, "csv"),
              "text/csv",
            );
          }}
        >
          CSV
        </button>
        <button
          type="button"
          className={CONTROL}
          style={{ borderColor: "var(--border)" }}
          data-testid="blindspot-export-md"
          disabled={!view}
          onClick={() => {
            if (!view) {
              return;
            }
            downloadBlindSpotExport(
              formatBlindSpotMarkdown(view),
              blindSpotExportFilename(caseId, "md"),
              "text/markdown",
            );
          }}
        >
          Markdown
        </button>
      </header>

      {error && (
        <div className="px-4 py-2 text-[12px]" style={{ color: "var(--danger)" }} data-testid="blindspot-error">
          {error}
        </div>
      )}
      {busy && (
        <div className="px-4 py-2 text-[12px]" style={{ color: "var(--text-muted)" }} data-testid="blindspot-busy">
          Scoring analytical resilience…
        </div>
      )}

      {view && (
        <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
          <section
            className="grid gap-4 border-b p-4 md:grid-cols-[140px_1fr]"
            style={{ borderColor: "var(--border)" }}
            data-testid="blindspot-scorecard"
          >
            <svg width="120" height="120" viewBox="0 0 120 120" data-testid="blindspot-gauge">
              <circle cx="60" cy="60" r={GAUGE_RADIUS} fill="none" stroke="var(--border)" strokeWidth="8" />
              <circle
                cx="60"
                cy="60"
                r={GAUGE_RADIUS}
                fill="none"
                stroke="var(--accent, #5b91e0)"
                strokeWidth="8"
                strokeDasharray={gauge.circumference}
                strokeDashoffset={gauge.offset}
                strokeLinecap="round"
                transform="rotate(-90 60 60)"
              />
              <text x="60" y="64" textAnchor="middle" fontSize="22" fill="currentColor">
                {view.resilience_score}
              </text>
            </svg>
            <div>
              <div className="mb-2 flex flex-wrap items-center gap-2">
                <span
                  className="rounded-[3px] border px-2 py-0.5 text-[11px] uppercase"
                  style={{ borderColor: "var(--border)" }}
                  data-testid="blindspot-posture"
                >
                  {view.posture}
                </span>
                {BLINDSPOT_SEVERITIES.map((severity) => (
                  <button
                    key={severity}
                    type="button"
                    className={CONTROL}
                    style={{
                      borderColor: "var(--border)",
                      background: ui.severityFilter === severity ? "var(--bg-muted, transparent)" : "transparent",
                    }}
                    data-testid={`blindspot-severity-${severity}`}
                    onClick={() =>
                      patch({ severityFilter: ui.severityFilter === severity ? "all" : severity })
                    }
                  >
                    {severity} {view.findings_by_severity[severity]}
                  </button>
                ))}
              </div>
              <div className="flex flex-wrap gap-2" data-testid="blindspot-category-chips">
                {BLINDSPOT_CATEGORIES.map((category) => (
                  <button
                    key={category}
                    type="button"
                    className={CONTROL}
                    style={{
                      borderColor: "var(--border)",
                      background: ui.categoryFilter === category ? "var(--bg-muted, transparent)" : "transparent",
                    }}
                    data-testid={`blindspot-category-${category}`}
                    onClick={() =>
                      patch({ categoryFilter: ui.categoryFilter === category ? "all" : category })
                    }
                  >
                    {CATEGORY_LABELS[category]} {view.findings_by_category[category]}
                  </button>
                ))}
              </div>
            </div>
          </section>

          <div className="flex gap-2 border-b px-3 py-2" style={{ borderColor: "var(--border)" }}>
            <button
              type="button"
              className={CONTROL}
              style={{ borderColor: "var(--border)" }}
              data-testid="blindspot-tab-backlog"
              onClick={() => patch({ tab: "backlog" })}
            >
              Blind-Spot Backlog
            </button>
            <button
              type="button"
              className={CONTROL}
              style={{ borderColor: "var(--border)" }}
              data-testid="blindspot-tab-matrix"
              onClick={() => patch({ tab: "matrix" })}
            >
              Collector Coverage Matrix
            </button>
          </div>

          {ui.tab === "backlog" ? (
            <div className="grid min-h-0 flex-1 grid-cols-1 overflow-hidden lg:grid-cols-[1fr_320px]">
              <div className="scroll-thin min-h-0 overflow-auto p-3" data-testid="blindspot-backlog">
                {findings.map((finding) => (
                  <FindingRow
                    key={finding.finding_id}
                    finding={finding}
                    selected={selected?.finding_id === finding.finding_id}
                    onSelect={() => patch({ selectedFindingId: finding.finding_id })}
                  />
                ))}
                {findings.length === 0 && (
                  <div className="text-[12px]" style={{ color: "var(--text-muted)" }}>
                    No blind spots match the current filters.
                  </div>
                )}
              </div>
              <aside
                className="scroll-thin min-h-0 overflow-auto border-l p-3"
                style={{ borderColor: "var(--border)" }}
                data-testid="blindspot-inspector"
              >
                {selected ? (
                  <Inspector
                    finding={selected}
                    selectedEntityId={selectedEntityId}
                    onSelectEntity={onSelectEntity}
                    onOpenDossier360={onOpenDossier360}
                    onOpenStudio={onOpenStudio}
                  />
                ) : (
                  <div className="text-[12px]" style={{ color: "var(--text-muted)" }}>
                    Select a finding to inspect remediation.
                  </div>
                )}
              </aside>
            </div>
          ) : (
            <div className="scroll-thin min-h-0 flex-1 overflow-auto p-3" data-testid="blindspot-matrix">
              <table className="w-full text-left text-[12px]">
                <thead>
                  <tr>
                    <th className="pb-2">Entity kind</th>
                    <th className="pb-2">Collector</th>
                    <th className="pb-2">Eligible</th>
                    <th className="pb-2">Covered</th>
                    <th className="pb-2">Coverage</th>
                  </tr>
                </thead>
                <tbody>
                  {matrix.map((cell) => (
                    <tr key={`${cell.entity_kind}:${cell.collector}`} data-testid={`blindspot-cell-${cell.entity_kind}-${cell.collector}`}>
                      <td className="py-1">{cell.entity_kind}</td>
                      <td className="py-1">{cell.collector}</td>
                      <td className="py-1">{cell.eligible_entities}</td>
                      <td className="py-1">{cell.covered_entities}</td>
                      <td className="py-1">
                        <div className="flex items-center gap-2">
                          <div className="h-1.5 w-24 overflow-hidden rounded-full" style={{ background: "var(--border)" }}>
                            <div
                              className="h-full"
                              style={{
                                width: `${Math.max(0, Math.min(100, cell.coverage_pct))}%`,
                                background: cell.coverage_pct < 100 ? "var(--danger, #d66)" : "var(--accent, #5b91e0)",
                              }}
                            />
                          </div>
                          <span>{cell.coverage_pct}%</span>
                        </div>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </div>
      )}
    </div>
  );
}

function FindingRow({
  finding,
  selected,
  onSelect,
}: {
  finding: BlindSpotFinding;
  selected: boolean;
  onSelect: () => void;
}) {
  return (
    <button
      type="button"
      className="mb-2 w-full rounded-[4px] border p-2 text-left"
      style={{
        borderColor: "var(--border)",
        background: selected ? "var(--bg-muted, transparent)" : "transparent",
      }}
      data-testid={`blindspot-finding-${finding.finding_id}`}
      onClick={onSelect}
    >
      <div className="flex items-center justify-between gap-2 text-[12px]">
        <span className="font-medium">{finding.title}</span>
        <span className="uppercase" style={{ color: "var(--text-muted)" }}>
          {finding.severity}
        </span>
      </div>
      <div className="mt-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
        {CATEGORY_LABELS[finding.category]} · score {finding.score}
      </div>
    </button>
  );
}

function Inspector({
  finding,
  selectedEntityId,
  onSelectEntity,
  onOpenDossier360,
  onOpenStudio,
}: {
  finding: BlindSpotFinding;
  selectedEntityId: string | null;
  onSelectEntity: (entityId: string) => void;
  onOpenDossier360: (entityId: string) => void;
  onOpenStudio: (view: AppView) => void;
}) {
  const badges = provenanceBadges(finding.provenance_mix);
  return (
    <div>
      <div className="text-[13px] font-semibold">{finding.title}</div>
      <div className="mt-2 text-[12px]">{finding.explanation}</div>
      <div className="mt-2 text-[12px]" data-testid="blindspot-remediation">
        {finding.remediation}
      </div>
      <div className="mt-3 flex flex-wrap gap-1" data-testid="blindspot-provenance">
        {badges.map((badge) => (
          <ProvenanceBadge key={badge} provenance={badgeToProvenance(badge)} />
        ))}
      </div>
      <div className="mt-3 text-[11px]" style={{ color: "var(--text-muted)" }}>
        Entities
      </div>
      <div className="mt-1 flex flex-wrap gap-1">
        {finding.entity_ids.map((entityId) => (
          <button
            key={entityId}
            type="button"
            className={CONTROL}
            style={{
              borderColor: "var(--border)",
              background: selectedEntityId === entityId ? "var(--bg-muted, transparent)" : "transparent",
            }}
            onClick={() => onSelectEntity(entityId)}
          >
            {entityId}
          </button>
        ))}
      </div>
      <div className="mt-3 text-[11px]" style={{ color: "var(--text-muted)" }}>
        Evidence
      </div>
      <div className="mt-1 text-[12px]">{finding.evidence_ids.join(", ") || "none"}</div>
      <div className="mt-3 flex flex-wrap gap-1">
        {PIVOTS.map((studio) => (
          <button
            key={studio}
            type="button"
            className={CONTROL}
            style={{ borderColor: "var(--border)" }}
            data-testid={`blindspot-pivot-${studio}`}
            onClick={() => {
              if (studio === "dossier360") {
                const entityId = finding.entity_ids[0];
                if (entityId) {
                  onOpenDossier360(entityId);
                }
                return;
              }
              onOpenStudio(studio);
            }}
          >
            {TARGET_STUDIO_LABELS[studio]}
          </button>
        ))}
      </div>
    </div>
  );
}

function badgeToProvenance(badge: string): "collected" | "external" | "analyst" | "agent" {
  if (badge === "COL") {
    return "collected";
  }
  if (badge === "EXT") {
    return "external";
  }
  if (badge === "AI") {
    return "agent";
  }
  return "analyst";
}
