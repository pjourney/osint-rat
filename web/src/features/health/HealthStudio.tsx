import { useCallback, useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import type { AppView, HealthFinding, Marking, OntologyHealthView } from "../../api/types";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import {
  CATEGORY_LABELS,
  HEALTH_SEVERITIES,
  clampStaleDays,
  createInitialHealthState,
  downloadHealthExport,
  filterHealthFindings,
  formatHealthCsv,
  formatHealthJson,
  formatHealthMarkdown,
  formatPercent,
  gaugeStrokeDash,
  healthExportFilename,
  recommendedStudioView,
  toHealthStudioQuery,
  type HealthUiState,
} from "./healthState";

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

const GAUGE_RADIUS = 42;
const CONTROL =
  "rounded-[3px] border px-2 py-1 text-[12px]";

export function HealthStudio({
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
  const [ui, setUi] = useState<HealthUiState>(() => createInitialHealthState(asOf, knownAt));
  const [view, setView] = useState<OntologyHealthView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const patch = useCallback((partial: Partial<HealthUiState>) => {
    setUi((current) => ({ ...current, ...partial }));
  }, []);

  const load = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const next = await client.getHealthStudio(
        caseId,
        toHealthStudioQuery(ui, { markingCeiling: caseMarking }),
      );
      setView(next);
    } catch (caught) {
      setView(null);
      setError(caught instanceof Error ? caught.message : "health studio failed");
    } finally {
      setBusy(false);
    }
  }, [caseId, caseMarking, client, ui.asOf, ui.category, ui.knownAt, ui.severity, ui.staleDays]);

  useEffect(() => {
    void load();
  }, [caseId, caseMarking, load]);

  const findings = useMemo(
    () => (view ? filterHealthFindings(view.scorecard.findings, ui) : []),
    [ui, view],
  );
  const gauge = gaugeStrokeDash(view?.scorecard.overall_score ?? 0, GAUGE_RADIUS);

  return (
    <div className="flex h-full min-h-0 flex-col" data-testid="health-studio">
      <header
        className="flex flex-wrap items-center gap-3 border-b px-4 py-3"
        style={{ borderColor: "var(--border)" }}
      >
        <div>
          <div className="text-[11px] uppercase tracking-wide" style={{ color: "var(--text-muted)" }}>
            Ontology Health
          </div>
          <div className="text-[15px] font-semibold">Quality & Coverage Diagnostics</div>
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
            data-testid="health-stale-days"
            onChange={(event) => patch({ staleDays: clampStaleDays(Number(event.target.value)) })}
          />
        </label>
        <input
          className="min-w-[160px] flex-1 rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
          style={{ borderColor: "var(--border)" }}
          placeholder="Search findings"
          value={ui.search}
          data-testid="health-search"
          onChange={(event) => patch({ search: event.target.value })}
        />
        <button
          type="button"
          className={CONTROL}
          style={{ borderColor: "var(--border)" }}
          data-testid="health-export-json"
          disabled={!view}
          onClick={() => {
            if (!view) {
              return;
            }
            downloadHealthExport(
              formatHealthJson(view),
              healthExportFilename(caseId, "json"),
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
          data-testid="health-export-csv"
          disabled={!view}
          onClick={() => {
            if (!view) {
              return;
            }
            downloadHealthExport(
              formatHealthCsv(view),
              healthExportFilename(caseId, "csv"),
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
          data-testid="health-export-md"
          disabled={!view}
          onClick={() => {
            if (!view) {
              return;
            }
            downloadHealthExport(
              formatHealthMarkdown(view),
              healthExportFilename(caseId, "md"),
              "text/markdown",
            );
          }}
        >
          Markdown
        </button>
      </header>

      {error && (
        <div className="px-4 py-2 text-[12px]" style={{ color: "var(--danger)" }} data-testid="health-error">
          {error}
        </div>
      )}
      {busy && (
        <div className="px-4 py-2 text-[12px]" style={{ color: "var(--text-muted)" }} data-testid="health-busy">
          Scoring visible ontology…
        </div>
      )}

      {view && (
        <div className="scroll-thin min-h-0 flex-1 overflow-auto p-4">
          <section
            className="mb-4 grid gap-4 rounded-[4px] border p-4 md:grid-cols-[140px_1fr]"
            style={{ borderColor: "var(--border)" }}
            data-testid="health-scorecard"
          >
            <svg width="120" height="120" viewBox="0 0 120 120" data-testid="health-gauge">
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
              <text x="60" y="56" textAnchor="middle" fontSize="22" fill="currentColor">
                {view.scorecard.overall_score}
              </text>
              <text x="60" y="76" textAnchor="middle" fontSize="14" fill="currentColor" data-testid="health-grade">
                {view.scorecard.grade}
              </text>
            </svg>
            <div>
              <div className="mb-2 flex flex-wrap gap-2" data-testid="health-severity-pills">
                {HEALTH_SEVERITIES.map((severity) => (
                  <button
                    key={severity}
                    type="button"
                    className={CONTROL}
                    style={{
                      borderColor: "var(--border)",
                      background: ui.severity === severity ? "var(--bg-muted, transparent)" : "transparent",
                    }}
                    data-testid={`health-severity-${severity}`}
                    onClick={() => patch({ severity: ui.severity === severity ? "" : severity })}
                  >
                    {severity} {view.scorecard.counts[severity]}
                  </button>
                ))}
              </div>
              <div className="grid gap-2 text-[12px] md:grid-cols-3" data-testid="health-ratios">
                <div>Corroborated entities {formatPercent(view.scorecard.counts.corroborated_entity_ratio)}</div>
                <div>NATO-graded evidence {formatPercent(view.scorecard.counts.nato_graded_evidence_ratio)}</div>
                <div>AI-only entities {formatPercent(view.scorecard.counts.ai_only_entity_ratio)}</div>
              </div>
            </div>
          </section>

          <section className="mb-4 grid gap-2 md:grid-cols-2 xl:grid-cols-4" data-testid="health-dimensions">
            {view.dimensions.map((dimension) => (
              <button
                key={dimension.category}
                type="button"
                className="rounded-[4px] border p-3 text-left"
                style={{
                  borderColor: "var(--border)",
                  background: ui.category === dimension.category ? "var(--bg-muted, transparent)" : "transparent",
                }}
                data-testid={`health-dimension-${dimension.category}`}
                onClick={() =>
                  patch({ category: ui.category === dimension.category ? "" : dimension.category })
                }
              >
                <div className="flex items-center justify-between text-[12px]">
                  <span>{CATEGORY_LABELS[dimension.category]}</span>
                  <span data-testid={`health-dimension-status-${dimension.category}`}>{dimension.status}</span>
                </div>
                <div className="mt-2 h-1.5 overflow-hidden rounded-full" style={{ background: "var(--border)" }}>
                  <div
                    className="h-full"
                    style={{ width: `${dimension.score}%`, background: "var(--accent, #5b91e0)" }}
                  />
                </div>
                <div className="mt-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
                  {dimension.score} · {dimension.finding_count} findings
                </div>
              </button>
            ))}
          </section>

          <section data-testid="health-queue">
            <div className="mb-2 text-[12px]" style={{ color: "var(--text-muted)" }}>
              {findings.length} visible findings
              {selectedEntityId ? ` · selected ${selectedEntityId}` : ""}
            </div>
            {findings.map((finding) => (
              <FindingRow
                key={finding.id}
                finding={finding}
                onSelectEntity={onSelectEntity}
                onOpenDossier360={onOpenDossier360}
                onOpenStudio={onOpenStudio}
              />
            ))}
          </section>
        </div>
      )}
    </div>
  );
}

function FindingRow({
  finding,
  onSelectEntity,
  onOpenDossier360,
  onOpenStudio,
}: {
  finding: HealthFinding;
  onSelectEntity: (entityId: string) => void;
  onOpenDossier360: (entityId: string) => void;
  onOpenStudio: (view: AppView) => void;
}) {
  const entityId = finding.subject_kind === "entity" ? finding.subject_id : null;
  return (
    <article
      className="mb-2 rounded-[4px] border p-3"
      style={{ borderColor: "var(--border)" }}
      data-testid={`health-finding-${finding.id}`}
    >
      <div className="flex flex-wrap items-center gap-2">
        <span className="text-[11px] uppercase" data-testid={`health-finding-severity-${finding.id}`}>
          {finding.severity}
        </span>
        <span className="text-[11px]" style={{ color: "var(--text-muted)" }}>
          {CATEGORY_LABELS[finding.category]}
        </span>
        <ProvenanceBadge provenance={finding.provenance} />
        <strong className="text-[13px]">{finding.title}</strong>
      </div>
      <p className="mt-1 text-[12px]">{finding.summary}</p>
      <p className="mt-1 text-[12px]" style={{ color: "var(--text-muted)" }}>
        {finding.remediation_hint}
      </p>
      <div className="mt-2 flex flex-wrap gap-2">
        {entityId && (
          <button
            type="button"
            className={CONTROL}
            style={{ borderColor: "var(--border)" }}
            data-testid={`health-inspect-${finding.id}`}
            onClick={() => onSelectEntity(entityId)}
          >
            Inspect
          </button>
        )}
        {entityId && (
          <button
            type="button"
            className={CONTROL}
            style={{ borderColor: "var(--border)" }}
            data-testid={`health-dossier-${finding.id}`}
            onClick={() => onOpenDossier360(entityId)}
          >
            Open Dossier 360
          </button>
        )}
        <button
          type="button"
          className={CONTROL}
          style={{ borderColor: "var(--border)" }}
          data-testid={`health-studio-${finding.id}`}
          onClick={() => onOpenStudio(recommendedStudioView(finding.recommended_studio))}
        >
          Open Target Studio
        </button>
      </div>
    </article>
  );
}
