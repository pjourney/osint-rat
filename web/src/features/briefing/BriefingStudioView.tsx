import { useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import type {
  Confidence,
  DossierExportView,
  DossierFormat,
  Entity,
  IntelligenceDossierView,
  Marking,
} from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import { entityDisplay, formatHash, formatTimestamp } from "../../lib/format";
import {
  BRIEFING_CEILING_OPTIONS,
  BRIEFING_PREVIEW_DEBOUNCE_MS,
  BRIEFING_SECTIONS,
  buildDossierExportRequest,
  buildDossierPreviewRequest,
  canExportBriefing,
  canPreviewBriefing,
  createInitialBriefingState,
  downloadBriefingExport,
  toggleFocusEntity,
  toggleSection,
  type BriefingStudioState,
} from "./briefingState";

type Props = {
  client: ApiClient;
  caseId: string;
  caseName: string;
  caseMarking: Marking;
  entities: Entity[];
  onSelectEntity?: (entityId: string) => void;
};

const CONFIDENCE_TONE: Record<Confidence, string> = {
  unknown: "var(--text-muted)",
  low: "#c87619",
  medium: "#5b91e0",
  high: "#3d9b6a",
  confirmed: "var(--ok)",
};

function ConfidencePill({ confidence }: { confidence: Confidence }) {
  const color = CONFIDENCE_TONE[confidence];
  return (
    <span
      className="mono inline-flex items-center rounded-[2px] border px-1.5 py-[1px] text-[10px] font-semibold uppercase tracking-wide"
      style={{ color, borderColor: `${color}66`, background: `${color}18` }}
      data-testid="confidence-pill"
    >
      {confidence}
    </span>
  );
}

function KpiTile({ label, value, testId }: { label: string; value: string | number; testId: string }) {
  return (
    <div
      className="rounded-[3px] border px-3 py-2"
      style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      data-testid={testId}
    >
      <div className="text-[10px] font-semibold uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
        {label}
      </div>
      <div className="mt-1 mono text-[16px] font-semibold">{value}</div>
    </div>
  );
}

function BriefingPreview({
  preview,
  onSelectEntity,
}: {
  preview: IntelligenceDossierView;
  onSelectEntity?: (entityId: string) => void;
}) {
  const summary = preview.executive_summary;
  const entities = preview.key_entities ?? [];
  const ach = preview.competing_hypotheses;
  const corroboration = preview.corroboration_and_conflicts;
  const timeline = preview.timeline ?? [];
  const custody = preview.custody_attestation;

  return (
    <article className="mx-auto w-full max-w-4xl px-5 py-5" data-testid="briefing-preview">
      <div
        className="rounded-[3px] px-3 py-2 text-center text-[11px] font-semibold uppercase tracking-[0.14em]"
        style={{ background: "var(--bg-1)", border: "1px solid var(--border)" }}
        data-testid="briefing-tlp-banner"
      >
        Classification: {preview.effective_marking.toUpperCase()}
      </div>
      <header className="mt-4 border-b pb-4" style={{ borderColor: "var(--border)" }}>
        <div className="text-[10px] font-semibold uppercase tracking-[0.16em]" style={{ color: "var(--text-faint)" }}>
          Executive Intelligence Briefing
        </div>
        <h1 className="mt-1 text-[20px] font-semibold tracking-tight" data-testid="briefing-preview-title">
          {preview.title}
        </h1>
        <div className="mt-2 flex flex-wrap items-center gap-2 text-[11px]" style={{ color: "var(--text-muted)" }}>
          <MarkingPill marking={preview.effective_marking} />
          {preview.ceiling ? (
            <>
              <span>ceiling</span>
              <MarkingPill marking={preview.ceiling} />
            </>
          ) : null}
          <span>·</span>
          <span>{preview.case_name}</span>
          <span className="mono">{formatTimestamp(preview.generated_at)}</span>
        </div>
        <p className="mt-2 text-[11px]" style={{ color: "var(--text-muted)" }} data-testid="briefing-redaction-counts">
          Redacted {preview.redacted_entity_count} entities · {preview.redacted_evidence_count} evidence ·{" "}
          {preview.redacted_relationship_count} relationships
        </p>
      </header>

      {summary ? (
        <section className="mt-5" data-testid="briefing-kpis">
          <h2 className="text-[10px] font-semibold uppercase tracking-[0.14em]" style={{ color: "var(--text-faint)" }}>
            Executive Summary
          </h2>
          <div className="mt-2 grid gap-2 sm:grid-cols-3 lg:grid-cols-5">
            <KpiTile label="Entities" value={summary.total_entities} testId="briefing-kpi-entities" />
            <KpiTile label="Relationships" value={summary.total_relationships} testId="briefing-kpi-relationships" />
            <KpiTile label="Evidence" value={summary.total_evidence} testId="briefing-kpi-evidence" />
            <KpiTile label="Findings" value={summary.total_findings} testId="briefing-kpi-findings" />
            <KpiTile label="Hypotheses" value={summary.total_hypotheses} testId="briefing-kpi-hypotheses" />
          </div>
          <p className="mt-2 text-[11px]" style={{ color: "var(--text-muted)" }}>
            Custody chain{" "}
            <span style={{ color: summary.custody_chain_valid ? "var(--ok)" : "var(--danger)" }}>
              {summary.custody_chain_valid ? "VALID" : "BROKEN"}
            </span>
            {" · "}
            <span className="mono">{formatHash(summary.custody_head_hash, 16)}</span>
          </p>
          {summary.schema_status ? (
            <p className="mt-1 text-[11px]" style={{ color: "var(--text-muted)" }} data-testid="briefing-schema-status">
              Schema conformance {summary.schema_status.conformance_pct.toFixed(1)}% ·{" "}
              {summary.schema_status.violation_count} violations / {summary.schema_status.total_checked} checked
            </p>
          ) : null}
          {summary.top_central_entities.length > 0 ? (
            <ul className="mt-2 space-y-1 text-[12px]" data-testid="briefing-central-entities">
              {summary.top_central_entities.map((entity) => (
                <li key={entity.id}>
                  {entity.name} <span style={{ color: "var(--text-muted)" }}>({entity.kind})</span> · degree{" "}
                  {entity.degree} · PageRank {entity.pagerank.toFixed(4)}
                </li>
              ))}
            </ul>
          ) : null}
        </section>
      ) : null}

      {preview.key_entities ? (
        <section className="mt-6" data-testid="briefing-entity-table">
          <h2 className="text-[10px] font-semibold uppercase tracking-[0.14em]" style={{ color: "var(--text-faint)" }}>
            Key Entities
          </h2>
          <table className="mt-2 w-full text-left text-[11px]">
            <thead>
              <tr style={{ color: "var(--text-faint)" }}>
                <th className="py-1 pr-2 font-medium">Name</th>
                <th className="py-1 pr-2 font-medium">Kind</th>
                <th className="py-1 pr-2 font-medium">Prov</th>
                <th className="py-1 pr-2 font-medium">Marking</th>
                <th className="py-1 pr-2 font-medium">Confidence</th>
                <th className="py-1 pr-2 font-medium">Degree</th>
                <th className="py-1 font-medium">Corr.</th>
              </tr>
            </thead>
            <tbody>
              {entities.map((entity) => (
                <tr key={entity.id} className="border-t" style={{ borderColor: "var(--border)" }} data-testid="briefing-entity-row">
                  <td className="py-1.5 pr-2">
                    {onSelectEntity ? (
                      <button type="button" className="text-left hover:underline" onClick={() => onSelectEntity(entity.id)}>
                        {entity.name}
                      </button>
                    ) : (
                      entity.name
                    )}
                  </td>
                  <td className="py-1.5 pr-2 mono">{entity.kind}</td>
                  <td className="py-1.5 pr-2">
                    <ProvenanceBadge provenance={entity.provenance} />
                  </td>
                  <td className="py-1.5 pr-2">
                    <MarkingPill marking={entity.marking} />
                  </td>
                  <td className="py-1.5 pr-2">
                    <ConfidencePill confidence={entity.confidence} />
                  </td>
                  <td className="py-1.5 pr-2 mono">{entity.degree}</td>
                  <td className="py-1.5 mono">{entity.corroborated_count}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </section>
      ) : null}

      {ach ? (
        <section className="mt-6" data-testid="briefing-ach">
          <h2 className="text-[10px] font-semibold uppercase tracking-[0.14em]" style={{ color: "var(--text-faint)" }}>
            Competing Hypotheses
          </h2>
          <ol className="mt-2 space-y-2">
            {ach.hypotheses.map((hypothesis) => (
              <li
                key={hypothesis.hypothesis_id}
                className="rounded-[3px] border px-3 py-2"
                style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
                data-testid="briefing-ach-row"
              >
                <div className="flex flex-wrap items-center justify-between gap-2 text-[12px]">
                  <span className="font-medium">
                    {hypothesis.rank}. {hypothesis.title}
                  </span>
                  <span className="mono text-[10px]" style={{ color: "var(--text-muted)" }}>
                    {hypothesis.status}
                  </span>
                </div>
                <div className="mt-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
                  inconsistency {hypothesis.inconsistency_score} · support {hypothesis.support_score} · supports{" "}
                  {hypothesis.supports_count} · refutes {hypothesis.refutes_count}
                </div>
              </li>
            ))}
          </ol>
          {ach.diagnostic_evidence.length > 0 ? (
            <ul className="mt-2 space-y-1 text-[11px]" data-testid="briefing-ach-diagnostic">
              {ach.diagnostic_evidence.map((row) => (
                <li key={`${row.evidence_kind}:${row.evidence_id}`}>
                  {row.evidence_kind} <span className="mono">{row.evidence_id}</span> · diagnosticity{" "}
                  {row.diagnosticity_score}
                </li>
              ))}
            </ul>
          ) : null}
        </section>
      ) : null}

      {corroboration ? (
        <section className="mt-6" data-testid="briefing-corroboration">
          <h2 className="text-[10px] font-semibold uppercase tracking-[0.14em]" style={{ color: "var(--text-faint)" }}>
            Corroboration & Conflicts
          </h2>
          <div className="mt-2 grid gap-2 sm:grid-cols-4">
            <KpiTile label="Corroborated" value={corroboration.corroborated} testId="briefing-corr-corroborated" />
            <KpiTile label="Single-origin" value={corroboration.single_origin_echo} testId="briefing-corr-echo" />
            <KpiTile label="Uncorroborated" value={corroboration.uncorroborated} testId="briefing-corr-uncorroborated" />
            <KpiTile label="Circular" value={corroboration.circular_warning_count} testId="briefing-corr-circular" />
          </div>
          <div className="mt-3 flex flex-wrap gap-2" data-testid="briefing-admiralty">
            {corroboration.admiralty_distribution.map((bucket) => (
              <div
                key={bucket.grade}
                className="rounded-[3px] border px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
                data-testid="briefing-admiralty-card"
              >
                <span className="mono font-semibold">{bucket.grade}</span>
                <span className="ml-2" style={{ color: "var(--text-muted)" }}>
                  {bucket.count}
                </span>
              </div>
            ))}
          </div>
          <div className="mt-3 space-y-2" data-testid="briefing-conflicts">
            {corroboration.open_conflicts.map((conflict) => (
              <div
                key={`${conflict.entity_id}:${conflict.key}`}
                className="rounded-[3px] border px-3 py-2 text-[11px]"
                style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
                data-testid="briefing-conflict-card"
              >
                <div className="font-medium">{conflict.entity_name}</div>
                <div style={{ color: "var(--text-muted)" }}>
                  <span className="mono">{conflict.key}</span> · {conflict.distinct_values} values /{" "}
                  {conflict.assertion_count} assertions
                </div>
              </div>
            ))}
          </div>
        </section>
      ) : null}

      {preview.timeline ? (
        <section className="mt-6" data-testid="briefing-timeline">
          <h2 className="text-[10px] font-semibold uppercase tracking-[0.14em]" style={{ color: "var(--text-faint)" }}>
            Timeline
          </h2>
          <ol className="mt-2 space-y-1.5 text-[11px]">
            {timeline.map((event, index) => (
              <li key={`${event.occurred_at}:${event.kind}:${index}`} data-testid="briefing-timeline-row">
                <span className="mono" style={{ color: "var(--text-muted)" }}>
                  {formatTimestamp(event.occurred_at)}
                </span>
                {" · "}
                <span className="mono">{event.kind}</span>
                {" · "}
                {event.summary}
                {" "}
                <span style={{ color: "var(--text-faint)" }}>({event.marking})</span>
              </li>
            ))}
          </ol>
        </section>
      ) : null}

      {custody ? (
        <footer
          className="mt-8 rounded-[3px] border px-3 py-3 mono text-[11px]"
          style={{ borderColor: "var(--border)", background: "var(--bg-1)", color: "var(--text-muted)" }}
          data-testid="briefing-custody-footer"
          data-status={custody.chain_valid ? "VALID" : "BROKEN"}
        >
          SHA-256 custody:{" "}
          <span style={{ color: custody.chain_valid ? "var(--ok)" : "var(--danger)" }}>
            {custody.chain_valid ? "VALID" : "BROKEN"}
          </span>
          {" · "}
          entries {custody.audit_entry_count}
          {" · genesis "}
          {formatHash(custody.genesis_hash, 16)}
          {" · head "}
          {formatHash(custody.head_hash, 16)}
          {custody.dossier_sha256 ? ` · dossier ${formatHash(custody.dossier_sha256, 16)}` : ""}
        </footer>
      ) : null}
    </article>
  );
}

export function BriefingStudioView({
  client,
  caseId,
  caseName,
  caseMarking,
  entities,
  onSelectEntity,
}: Props) {
  const [state, setState] = useState<BriefingStudioState>(() =>
    createInitialBriefingState(caseMarking, caseName),
  );
  const [preview, setPreview] = useState<IntelligenceDossierView | null>(null);
  const [lastExport, setLastExport] = useState<DossierExportView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [previewBusy, setPreviewBusy] = useState(false);
  const [exportBusy, setExportBusy] = useState(false);

  const patch = (partial: Partial<BriefingStudioState>) => {
    setState((current) => ({ ...current, ...partial }));
  };

  const previewRequest = useMemo(
    () => buildDossierPreviewRequest(state),
    [state.title, state.ceiling, state.sections, state.focusEntityIds, state.maxTimelineEvents],
  );

  useEffect(() => {
    if (!canPreviewBriefing({ sections: state.sections, busy: false })) {
      setPreview(null);
      return;
    }
    const controller = new AbortController();
    const timer = window.setTimeout(() => {
      void (async () => {
        setPreviewBusy(true);
        setError(null);
        try {
          const view = await client.previewDossier(caseId, previewRequest, controller.signal);
          if (!controller.signal.aborted) {
            setPreview(view);
          }
        } catch (err) {
          if (controller.signal.aborted) {
            return;
          }
          setPreview(null);
          setError(err instanceof Error ? err.message : "dossier preview failed");
        } finally {
          if (!controller.signal.aborted) {
            setPreviewBusy(false);
          }
        }
      })();
    }, BRIEFING_PREVIEW_DEBOUNCE_MS);
    return () => {
      controller.abort();
      window.clearTimeout(timer);
    };
  }, [client, caseId, previewRequest, state.sections]);

  const exportEnabled = canExportBriefing({
    sections: state.sections,
    reason: state.reason,
    busy: exportBusy || previewBusy,
    preview,
  });

  const onExport = async (format: DossierFormat) => {
    if (!exportEnabled) {
      return;
    }
    setExportBusy(true);
    setError(null);
    setMessage(null);
    try {
      const exported = await client.exportDossier(caseId, buildDossierExportRequest(state, format));
      downloadBriefingExport(exported);
      setLastExport(exported);
      setMessage(`Downloaded ${exported.filename}`);
    } catch (err) {
      setError(err instanceof Error ? err.message : "dossier export failed");
    } finally {
      setExportBusy(false);
    }
  };

  return (
    <div className="flex h-full min-h-0 flex-col animate-fade-rise" data-testid="briefing-studio">
      <header
        className="flex flex-wrap items-end justify-between gap-3 border-b px-4 py-3"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      >
        <div>
          <div className="text-[10px] font-semibold uppercase tracking-[0.16em]" style={{ color: "var(--text-faint)" }}>
            Briefing Studio
          </div>
          <h2 className="text-[15px] font-semibold tracking-tight">Executive Intelligence Dossier</h2>
          <p className="mt-0.5 text-[12px]" style={{ color: "var(--text-muted)" }}>
            Server-composed briefing with TLP ceiling, ACH scorecard, and SHA-256 custody attestation.
          </p>
        </div>
        {previewBusy ? (
          <span className="text-[11px]" style={{ color: "var(--text-muted)" }} data-testid="briefing-preview-busy">
            Refreshing preview…
          </span>
        ) : null}
      </header>

      {error ? (
        <div
          className="border-b px-4 py-2 text-[12px]"
          style={{ borderColor: "var(--border)", color: "var(--danger)" }}
          data-testid="briefing-error"
        >
          {error}
        </div>
      ) : null}
      {message ? (
        <div
          className="border-b px-4 py-2 text-[12px]"
          style={{ borderColor: "var(--border)", background: "var(--accent-soft)" }}
          data-testid="briefing-message"
        >
          {message}
        </div>
      ) : null}

      <div className="grid min-h-0 flex-1 lg:grid-cols-[minmax(320px,420px)_1fr]">
        <aside
          className="scroll-thin flex min-h-0 flex-col overflow-auto border-b lg:border-b-0 lg:border-r"
          style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
          data-testid="briefing-config"
        >
          <div className="space-y-3 px-4 py-3">
            <label className="block">
              <span className="text-[10px] font-semibold uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
                Brief Title
              </span>
              <input
                value={state.title}
                onChange={(event) => patch({ title: event.target.value })}
                className="mt-1 w-full rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px] outline-none"
                style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                data-testid="briefing-title"
              />
            </label>
            <label className="block">
              <span className="text-[10px] font-semibold uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
                TLP Ceiling
              </span>
              <div className="mt-1 flex items-center gap-2">
                <select
                  value={state.ceiling}
                  onChange={(event) => patch({ ceiling: event.target.value as Marking | "" })}
                  className="flex-1 rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px] outline-none"
                  style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                  data-testid="briefing-ceiling"
                >
                  <option value="">No ceiling</option>
                  {BRIEFING_CEILING_OPTIONS.map((marking) => (
                    <option key={marking} value={marking}>
                      {marking.toUpperCase()}
                    </option>
                  ))}
                </select>
                {state.ceiling ? <MarkingPill marking={state.ceiling} /> : null}
              </div>
            </label>
            <fieldset>
              <legend className="text-[10px] font-semibold uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
                Sections
              </legend>
              <div className="mt-1 space-y-1">
                {BRIEFING_SECTIONS.map((section) => (
                  <label key={section.id} className="flex items-center gap-2 text-[12px]">
                    <input
                      type="checkbox"
                      checked={state.sections.includes(section.id)}
                      onChange={() => patch({ sections: toggleSection(state.sections, section.id) })}
                      data-testid={`briefing-section-${section.id}`}
                    />
                    {section.label}
                  </label>
                ))}
              </div>
            </fieldset>
            <div>
              <div className="text-[10px] font-semibold uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
                Focus Entities
              </div>
              <div className="mt-1 flex flex-wrap gap-1.5" data-testid="briefing-focus-chips">
                {entities.map((entity) => {
                  const selected = state.focusEntityIds.includes(entity.id);
                  return (
                    <button
                      key={entity.id}
                      type="button"
                      aria-pressed={selected}
                      className="rounded-[3px] px-2 py-1 text-[11px]"
                      style={{
                        border: "1px solid var(--border)",
                        background: selected ? "var(--accent-soft)" : "transparent",
                        color: selected ? "var(--text)" : "var(--text-muted)",
                      }}
                      onClick={() => patch({ focusEntityIds: toggleFocusEntity(state.focusEntityIds, entity.id) })}
                      data-testid={`briefing-focus-${entity.id}`}
                    >
                      {entityDisplay(entity)}
                    </button>
                  );
                })}
              </div>
            </div>
            <label className="block">
              <span className="text-[10px] font-semibold uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
                Analyst reason (required for export)
              </span>
              <textarea
                value={state.reason}
                onChange={(event) => patch({ reason: event.target.value })}
                className="mt-1 min-h-[64px] w-full rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px] outline-none"
                style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                data-testid="briefing-reason"
              />
            </label>
            <div className="flex flex-wrap gap-2">
              <button
                type="button"
                className="rounded-[3px] px-2.5 py-1.5 text-[11px]"
                style={{ border: "1px solid var(--border)" }}
                disabled={!exportEnabled}
                onClick={() => void onExport("markdown")}
                data-testid="briefing-export-md"
              >
                Export Markdown
              </button>
              <button
                type="button"
                className="rounded-[3px] px-2.5 py-1.5 text-[11px]"
                style={{ border: "1px solid var(--accent)", color: "var(--accent)" }}
                disabled={!exportEnabled}
                onClick={() => void onExport("html")}
                data-testid="briefing-export-html"
              >
                Export Printable HTML
              </button>
            </div>
            {lastExport ? (
              <div
                className="rounded-[3px] border px-3 py-2 text-[11px]"
                style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                data-testid="briefing-export-manifest"
              >
                <div className="font-semibold uppercase tracking-wider">Export digest</div>
                <div className="mt-1 flex justify-between gap-2">
                  <span style={{ color: "var(--text-muted)" }}>SHA-256</span>
                  <span className="mono" data-testid="briefing-payload-sha256">
                    {lastExport.payload_sha256}
                  </span>
                </div>
              </div>
            ) : null}
          </div>
        </aside>
        <div className="scroll-thin min-h-0 overflow-auto" style={{ background: "var(--bg-0)" }}>
          {preview ? (
            <BriefingPreview preview={preview} onSelectEntity={onSelectEntity} />
          ) : (
            <p className="px-5 py-8 text-center text-[12px]" style={{ color: "var(--text-faint)" }} data-testid="briefing-preview-empty">
              Configure the briefing to load a live server preview.
            </p>
          )}
        </div>
      </div>
    </div>
  );
}
