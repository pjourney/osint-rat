import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { ApiClient } from "../../api/client";
import type { AppView, GovernanceTab, Marking, ReleaseReadinessView } from "../../api/types";
import {
  GATE_FILTERS,
  allowedReleaseCeilings,
  callerReleaseCeiling,
  clampReleaseCeiling,
  createInitialReleaseReadinessState,
  downloadReleaseReadinessExport,
  filterReleaseGates,
  formatReleaseReadinessCsv,
  formatReleaseReadinessJson,
  formatReleaseReadinessMarkdown,
  gaugeStrokeDash,
  loadReleaseReadinessSession,
  recommendedStudioView,
  releaseReadinessExportFilename,
  saveReleaseReadinessSession,
  toReleaseReadinessQuery,
  verdictLabel,
  type ReleaseReadinessUiState,
} from "./releaseReadinessState";

type Props = {
  client: ApiClient;
  caseId: string;
  caseMarking?: Marking;
  asOf?: string;
  knownAt?: string;
  onOpenStudio: (view: AppView) => void;
  onOpenGovernanceTab?: (tab: GovernanceTab) => void;
};

const GAUGE_RADIUS = 42;
const CONTROL = "rounded-[3px] border px-2 py-1 text-[12px]";

export function ReleaseReadinessStudio({
  client,
  caseId,
  caseMarking = "tlp:clear",
  asOf = "",
  knownAt = "",
  onOpenStudio,
  onOpenGovernanceTab,
}: Props) {
  const callerCeiling = callerReleaseCeiling(caseMarking);
  const ceilingOptions = allowedReleaseCeilings(callerCeiling);
  const [ui, setUi] = useState<ReleaseReadinessUiState>(() =>
    loadReleaseReadinessSession(
      caseId,
      createInitialReleaseReadinessState(asOf, knownAt, callerCeiling, callerCeiling),
      callerCeiling,
    ),
  );
  const [view, setView] = useState<ReleaseReadinessView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const loadGeneration = useRef(0);

  const patch = useCallback(
    (partial: Partial<ReleaseReadinessUiState>) => {
      setUi((current) => {
        const next = { ...current, ...partial };
        saveReleaseReadinessSession(caseId, next);
        return next;
      });
    },
    [caseId],
  );

  useEffect(() => {
    setUi((current) => {
      const next = {
        ...current,
        asOf,
        knownAt,
        releaseCeiling: clampReleaseCeiling(current.releaseCeiling, callerCeiling),
      };
      saveReleaseReadinessSession(caseId, next);
      return next;
    });
  }, [asOf, callerCeiling, caseId, knownAt]);

  const load = useCallback(async () => {
    const generation = loadGeneration.current + 1;
    loadGeneration.current = generation;
    setBusy(true);
    setError(null);
    try {
      const next = await client.getReleaseReadinessStudio(
        caseId,
        toReleaseReadinessQuery(
          {
            ...ui,
            releaseCeiling: clampReleaseCeiling(ui.releaseCeiling, callerCeiling),
          },
          { markingCeiling: callerCeiling },
        ),
      );
      if (loadGeneration.current !== generation) {
        return;
      }
      setView(next);
    } catch (caught) {
      if (loadGeneration.current !== generation) {
        return;
      }
      setView(null);
      setError(caught instanceof Error ? caught.message : "release readiness studio failed");
    } finally {
      if (loadGeneration.current === generation) {
        setBusy(false);
      }
    }
  }, [callerCeiling, caseId, client, ui.asOf, ui.knownAt, ui.releaseCeiling, ui.strict]);

  useEffect(() => {
    void load();
  }, [caseId, caseMarking, load]);

  const gates = useMemo(
    () => (view ? filterReleaseGates(view.gates, ui.gateFilter) : []),
    [ui.gateFilter, view],
  );
  const gauge = gaugeStrokeDash(view?.readiness_score ?? 0, GAUGE_RADIUS);

  return (
    <div className="flex h-full min-h-0 flex-col" data-testid="release-readiness-studio">
      <header
        className="flex flex-wrap items-center gap-3 border-b px-4 py-3"
        style={{ borderColor: "var(--border)" }}
      >
        <div>
          <div className="text-[11px] uppercase tracking-wide" style={{ color: "var(--text-muted)" }}>
            Release Gate
          </div>
          <div className="text-[15px] font-semibold">Case Executive Readiness</div>
        </div>
        <label className="text-[12px]">
          Target ceiling
          <select
            className="ml-2 rounded-[3px] border bg-transparent px-1 py-0.5"
            style={{ borderColor: "var(--border)" }}
            value={ui.releaseCeiling}
            data-testid="release-ceiling"
            onChange={(event) => {
              const next = ceilingOptions.find((ceiling) => ceiling === event.target.value);
              if (next) {
                patch({ releaseCeiling: next });
              }
            }}
          >
            {ceilingOptions.map((ceiling) => (
              <option key={ceiling} value={ceiling}>
                {ceiling.toUpperCase()}
              </option>
            ))}
          </select>
        </label>
        <label className="flex items-center gap-2 text-[12px]">
          <input
            type="checkbox"
            checked={ui.strict}
            data-testid="release-strict"
            onChange={(event) => patch({ strict: event.target.checked })}
          />
          Strict mode
        </label>
        <button
          type="button"
          className={CONTROL}
          style={{ borderColor: "var(--border)" }}
          data-testid="release-export-json"
          disabled={!view}
          onClick={() => {
            if (!view) {
              return;
            }
            downloadReleaseReadinessExport(
              formatReleaseReadinessJson(view),
              releaseReadinessExportFilename(caseId, "json"),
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
          data-testid="release-export-csv"
          disabled={!view}
          onClick={() => {
            if (!view) {
              return;
            }
            downloadReleaseReadinessExport(
              formatReleaseReadinessCsv(view),
              releaseReadinessExportFilename(caseId, "csv"),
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
          data-testid="release-export-md"
          disabled={!view}
          onClick={() => {
            if (!view) {
              return;
            }
            downloadReleaseReadinessExport(
              formatReleaseReadinessMarkdown(view),
              releaseReadinessExportFilename(caseId, "md"),
              "text/markdown",
            );
          }}
        >
          Markdown
        </button>
      </header>

      {error && (
        <div className="px-4 py-2 text-[12px]" style={{ color: "var(--danger)" }} data-testid="release-error">
          {error}
        </div>
      )}
      {busy && (
        <div className="px-4 py-2 text-[12px]" style={{ color: "var(--text-muted)" }} data-testid="release-busy">
          Evaluating release gates…
        </div>
      )}

      {view && (
        <div className="scroll-thin min-h-0 flex-1 overflow-auto p-4">
          <section
            className="mb-4 grid gap-4 rounded-[4px] border p-4 md:grid-cols-[140px_1fr]"
            style={{ borderColor: "var(--border)" }}
            data-testid="release-verdict-banner"
          >
            <svg width="120" height="120" viewBox="0 0 120 120" data-testid="release-gauge">
              <circle cx="60" cy="60" r={GAUGE_RADIUS} fill="none" stroke="var(--border)" strokeWidth="8" />
              <circle
                cx="60"
                cy="60"
                r={GAUGE_RADIUS}
                fill="none"
                stroke="var(--accent)"
                strokeWidth="8"
                strokeDasharray={gauge.circumference}
                strokeDashoffset={gauge.offset}
                transform="rotate(-90 60 60)"
              />
              <text
                x="60"
                y="64"
                textAnchor="middle"
                fontSize="18"
                fill="var(--text)"
                data-testid="release-score"
              >
                {view.readiness_score}
              </text>
            </svg>
            <div>
              <div className="text-[20px] font-semibold" data-testid="release-verdict">
                {verdictLabel(view.verdict)}
              </div>
              <div className="mt-1 text-[12px]" style={{ color: "var(--text-muted)" }}>
                {view.gate_counts.passed} passed · {view.gate_counts.warned} warned · {view.gate_counts.blocked}{" "}
                blocked · audit {view.audit_entry_count} · head {view.audit_chain_head_hash || "none"}
              </div>
            </div>
          </section>

          <section
            className="mb-4 grid gap-2 rounded-[4px] border p-3 md:grid-cols-4"
            style={{ borderColor: "var(--border)" }}
            data-testid="release-redaction-strip"
          >
            {(
              [
                ["Entities", view.redaction_preview.entities],
                ["Relationships", view.redaction_preview.relationships],
                ["Evidence", view.redaction_preview.evidence],
                ["Assertions", view.redaction_preview.assertions],
              ] as const
            ).map(([label, bucket]) => (
              <div key={label} className="text-[12px]">
                <div className="font-semibold">{label}</div>
                <div>
                  {bucket.included} included · {bucket.redacted} redacted
                </div>
              </div>
            ))}
            <div className="text-[12px] md:col-span-4" style={{ color: "var(--text-muted)" }}>
              Redaction rate {view.redaction_preview.redaction_rate_pct}% at {view.release_ceiling}
            </div>
          </section>

          <div className="mb-3 flex flex-wrap gap-2">
            {GATE_FILTERS.map((filter) => (
              <button
                key={filter}
                type="button"
                className={CONTROL}
                style={{
                  borderColor: ui.gateFilter === filter ? "var(--accent)" : "var(--border)",
                }}
                data-testid={`release-filter-${filter}`}
                onClick={() => patch({ gateFilter: filter })}
              >
                {filter}
              </button>
            ))}
          </div>

          <section className="grid gap-2" data-testid="release-gate-matrix">
            {gates.map((gate) => {
              const expanded = ui.expandedGateId === gate.gate_id;
              return (
                <article
                  key={gate.gate_id}
                  className="rounded-[4px] border p-3"
                  style={{ borderColor: "var(--border)" }}
                  data-testid={`release-gate-${gate.gate_id}`}
                >
                  <div className="flex flex-wrap items-center gap-2">
                    <button
                      type="button"
                      className="text-left text-[13px] font-semibold"
                      data-testid={`release-expand-${gate.gate_id}`}
                      onClick={() =>
                        patch({ expandedGateId: expanded ? null : gate.gate_id })
                      }
                    >
                      {gate.title}
                    </button>
                    <span className="text-[11px] uppercase" data-testid={`release-status-${gate.gate_id}`}>
                      {gate.status}
                    </span>
                    <span className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                      {gate.metric_label} · {gate.earned_points}/{gate.score_weight}
                    </span>
                    <button
                      type="button"
                      className={CONTROL}
                      style={{ borderColor: "var(--border)" }}
                      data-testid={`release-pivot-${gate.gate_id}`}
                      onClick={() => {
                        if (
                          (gate.remediation_studio === "custody" ||
                            gate.remediation_studio === "governance") &&
                          onOpenGovernanceTab
                        ) {
                          onOpenGovernanceTab("custody");
                          return;
                        }
                        onOpenStudio(recommendedStudioView(gate.remediation_studio));
                      }}
                    >
                      Remediate
                    </button>
                  </div>
                  <p className="mt-1 text-[12px]">{gate.summary}</p>
                  {expanded && (
                    <div className="mt-2 text-[12px]" data-testid={`release-affected-${gate.gate_id}`}>
                      <div style={{ color: "var(--text-muted)" }}>{gate.remediation_hint}</div>
                      {gate.affected_labels.length === 0 ? (
                        <div>No sample items.</div>
                      ) : (
                        <ul className="mt-1 list-disc pl-4">
                          {gate.affected_labels.map((label, index) => (
                            <li key={`${gate.gate_id}-${gate.affected_ids[index] ?? label}`}>{label}</li>
                          ))}
                        </ul>
                      )}
                    </div>
                  )}
                </article>
              );
            })}
          </section>
        </div>
      )}
    </div>
  );
}
