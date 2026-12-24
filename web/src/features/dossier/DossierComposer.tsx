import { useCallback, useEffect, useMemo, useState } from "react";
import {
  triggerBlobDownload,
  type ApiClient,
} from "../../api/client";
import type {
  AchMatrix,
  AuditVerifyReport,
  CaseEvent,
  Entity,
  Finding,
  Hypothesis,
  Marking,
  Source,
} from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import { entityDisplay } from "../../lib/format";
import { DossierPreview } from "./DossierPreview";
import {
  DOSSIER_CEILING_OPTIONS,
  EMPTY_PINS,
  buildComposedDossier,
  clearPins,
  isPinned,
  markingLabel,
  movePinned,
  pinAllVisible,
  pinItem,
  unpinItem,
  type DossierPinState,
  type DossierSectionKind,
} from "./dossierBuilder";
import {
  composedHtmlFilename,
  composedMarkdownFilename,
  downloadTextFile,
  renderComposedHtml,
  renderComposedMarkdown,
} from "./dossierExport";

type Props = {
  client: ApiClient;
  caseId: string;
  caseName: string;
  caseMarking: Marking;
  caseUpdatedAt: string;
  entities: Entity[];
  findings: Finding[];
  events: CaseEvent[];
  sources: Source[];
  verify: AuditVerifyReport | null;
  onSelectEntity: (entityId: string) => void;
};

type SectionDef = {
  kind: DossierSectionKind;
  label: string;
};

const SECTIONS: SectionDef[] = [
  { kind: "entity", label: "Entities" },
  { kind: "finding", label: "Findings" },
  { kind: "hypothesis", label: "Hypotheses" },
  { kind: "event", label: "Timeline" },
];

export function DossierComposer({
  client,
  caseId,
  caseName,
  caseMarking,
  caseUpdatedAt,
  entities,
  findings,
  events,
  sources,
  verify,
  onSelectEntity,
}: Props) {
  const [title, setTitle] = useState(`${caseName} — Intelligence Brief`);
  const [summary, setSummary] = useState("");
  const [ceiling, setCeiling] = useState<Marking>(
    caseMarking === "unmarked" ? "tlp:clear" : caseMarking === "tlp:amber+strict" ? "tlp:amber" : caseMarking,
  );
  const [pins, setPins] = useState<DossierPinState>(EMPTY_PINS);
  const [hypotheses, setHypotheses] = useState<Hypothesis[]>([]);
  const [ach, setAch] = useState<AchMatrix | null>(null);
  const [showRedactionTable, setShowRedactionTable] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [activeSection, setActiveSection] = useState<DossierSectionKind>("entity");

  useEffect(() => {
    setTitle(`${caseName} — Intelligence Brief`);
    setPins(EMPTY_PINS);
    setSummary("");
  }, [caseId, caseName]);

  useEffect(() => {
    let cancelled = false;
    void (async () => {
      try {
        const [hypoPage, matrix] = await Promise.all([
          client.listHypotheses(caseId),
          client.getAchMatrix(caseId).catch(() => null),
        ]);
        if (cancelled) {
          return;
        }
        setHypotheses(hypoPage.hypotheses);
        setAch(matrix);
      } catch (err) {
        if (!cancelled) {
          setError(err instanceof Error ? err.message : "failed to load hypotheses");
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [caseId, client]);

  const dossier = useMemo(
    () =>
      buildComposedDossier({
        title,
        summary,
        caseId,
        caseName,
        caseMarking,
        caseUpdatedAt,
        ceiling,
        pins,
        entities,
        findings,
        hypotheses,
        events,
        sources,
        ach,
        verify,
      }),
    [
      ach,
      caseId,
      caseMarking,
      caseName,
      caseUpdatedAt,
      ceiling,
      entities,
      events,
      findings,
      hypotheses,
      pins,
      sources,
      summary,
      title,
      verify,
    ],
  );

  const visibleIds = useMemo(() => {
    switch (activeSection) {
      case "entity":
        return entities.map((item) => item.id);
      case "finding":
        return findings.map((item) => item.id);
      case "hypothesis":
        return hypotheses.map((item) => item.id);
      case "event":
        return events.map((item) => item.id);
    }
  }, [activeSection, entities, events, findings, hypotheses]);

  const onTogglePin = useCallback((kind: DossierSectionKind, id: string) => {
    setPins((prev) =>
      isPinned(prev, kind, id) ? unpinItem(prev, kind, id) : pinItem(prev, kind, id),
    );
  }, []);

  const onExportMarkdown = () => {
    const body = renderComposedMarkdown(dossier);
    downloadTextFile(
      composedMarkdownFilename(dossier),
      body,
      "text/markdown;charset=utf-8",
    );
    setMessage(`Downloaded ${composedMarkdownFilename(dossier)}`);
  };

  const onExportHtml = () => {
    const body = renderComposedHtml(dossier);
    downloadTextFile(
      composedHtmlFilename(dossier),
      body,
      "text/html;charset=utf-8",
    );
    setMessage(`Downloaded ${composedHtmlFilename(dossier)}`);
  };

  const onCaseExport = async (format: "html" | "stix" | "graphml") => {
    setBusy(true);
    setError(null);
    setMessage(null);
    try {
      const download = await client.exportInvestigation(caseId, {
        format,
        maxMarking: ceiling,
      });
      triggerBlobDownload(download);
      setMessage(`Downloaded ${download.filename}`);
    } catch (err) {
      setError(err instanceof Error ? err.message : "export failed");
    } finally {
      setBusy(false);
    }
  };

  return (
    <div
      className="flex h-full min-h-0 flex-col animate-fade-rise"
      data-testid="dossier-composer"
    >
      <header
        className="flex flex-wrap items-end justify-between gap-3 border-b px-4 py-3"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      >
        <div>
          <div
            className="text-[10px] font-semibold uppercase tracking-[0.16em]"
            style={{ color: "var(--text-faint)" }}
          >
            Report Composer
          </div>
          <h2 className="text-[15px] font-semibold tracking-tight">
            Intelligence Dossier
          </h2>
          <p className="mt-0.5 text-[12px]" style={{ color: "var(--text-muted)" }}>
            Assemble, redact-preview, and export a publication-grade brief from live case data.
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            className="rounded-[3px] px-2.5 py-1.5 text-[11px]"
            style={{ border: "1px solid var(--border)" }}
            onClick={onExportMarkdown}
            data-testid="export-composed-md"
          >
            Export Markdown
          </button>
          <button
            type="button"
            className="rounded-[3px] px-2.5 py-1.5 text-[11px]"
            style={{ border: "1px solid var(--border)" }}
            onClick={onExportHtml}
            data-testid="export-composed-html"
          >
            Export Offline HTML
          </button>
          <button
            type="button"
            className="rounded-[3px] px-2.5 py-1.5 text-[11px]"
            style={{ border: "1px solid var(--accent)", color: "var(--accent)" }}
            disabled={busy}
            onClick={() => void onCaseExport("html")}
            data-testid="export-case-dossier"
          >
            Full Case HTML
          </button>
          <button
            type="button"
            className="rounded-[3px] px-2.5 py-1.5 text-[11px]"
            style={{ border: "1px solid var(--border)" }}
            disabled={busy}
            onClick={() => void onCaseExport("stix")}
            data-testid="export-case-stix"
          >
            STIX 2.1
          </button>
          <button
            type="button"
            className="rounded-[3px] px-2.5 py-1.5 text-[11px]"
            style={{ border: "1px solid var(--border)" }}
            disabled={busy}
            onClick={() => void onCaseExport("graphml")}
            data-testid="export-case-graphml"
          >
            GraphML
          </button>
        </div>
      </header>

      {error && (
        <div
          className="border-b px-4 py-2 text-[12px]"
          style={{ borderColor: "var(--border)", color: "var(--danger)" }}
          data-testid="dossier-error"
        >
          {error}
        </div>
      )}
      {message && (
        <div
          className="border-b px-4 py-2 text-[12px]"
          style={{
            borderColor: "var(--border)",
            background: "var(--accent-soft)",
          }}
          data-testid="dossier-message"
        >
          {message}
        </div>
      )}

      <div className="grid min-h-0 flex-1 lg:grid-cols-[minmax(320px,420px)_1fr]">
        <aside
          className="flex min-h-0 flex-col border-b lg:border-b-0 lg:border-r"
          style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
        >
          <div className="space-y-3 border-b px-4 py-3" style={{ borderColor: "var(--border)" }}>
            <label className="block">
              <span
                className="text-[10px] font-semibold uppercase tracking-wider"
                style={{ color: "var(--text-faint)" }}
              >
                Brief Title
              </span>
              <input
                value={title}
                onChange={(event) => setTitle(event.target.value)}
                className="mt-1 w-full rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px] outline-none"
                style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                data-testid="dossier-title"
              />
            </label>
            <label className="block">
              <span
                className="text-[10px] font-semibold uppercase tracking-wider"
                style={{ color: "var(--text-faint)" }}
              >
                Analyst Executive Summary
              </span>
              <textarea
                value={summary}
                onChange={(event) => setSummary(event.target.value)}
                rows={4}
                className="mt-1 w-full resize-y rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px] outline-none"
                style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                data-testid="dossier-summary"
              />
            </label>
            <label className="block">
              <span
                className="text-[10px] font-semibold uppercase tracking-wider"
                style={{ color: "var(--text-faint)" }}
              >
                Release Marking Ceiling
              </span>
              <div className="mt-1 flex items-center gap-2">
                <select
                  value={ceiling}
                  onChange={(event) => setCeiling(event.target.value as Marking)}
                  className="flex-1 rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px] outline-none"
                  style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                  data-testid="dossier-ceiling"
                >
                  {DOSSIER_CEILING_OPTIONS.map((option) => (
                    <option key={option} value={option}>
                      {markingLabel(option)}
                    </option>
                  ))}
                </select>
                <MarkingPill marking={ceiling} />
              </div>
            </label>
          </div>

          <div
            className="flex gap-1 border-b px-2 py-2"
            style={{ borderColor: "var(--border)" }}
            data-testid="section-tabs"
          >
            {SECTIONS.map((section) => (
              <button
                key={section.kind}
                type="button"
                className="rounded-[3px] px-2 py-1 text-[11px]"
                style={{
                  background:
                    activeSection === section.kind
                      ? "var(--accent-soft)"
                      : "transparent",
                  color:
                    activeSection === section.kind
                      ? "var(--text)"
                      : "var(--text-muted)",
                }}
                onClick={() => setActiveSection(section.kind)}
                data-testid={`section-tab-${section.kind}`}
              >
                {section.label}
              </button>
            ))}
          </div>

          <div
            className="flex items-center justify-between gap-2 border-b px-3 py-2"
            style={{ borderColor: "var(--border)" }}
          >
            <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
              {dossier.included.filter((item) => item.kind === activeSection).length} included
              {dossier.redacted.filter((item) => item.kind === activeSection).length > 0
                ? ` · ${dossier.redacted.filter((item) => item.kind === activeSection).length} redacted`
                : ""}
              {" · "}
              {sources.length} sources
            </div>
            <div className="flex gap-1">
              <button
                type="button"
                className="rounded-[3px] px-2 py-1 text-[10px]"
                style={{ border: "1px solid var(--border)" }}
                onClick={() =>
                  setPins((prev) => pinAllVisible(prev, activeSection, visibleIds))
                }
                data-testid="pin-all-visible"
              >
                Pin All Visible
              </button>
              <button
                type="button"
                className="rounded-[3px] px-2 py-1 text-[10px]"
                style={{ border: "1px solid var(--border)" }}
                onClick={() => setPins((prev) => clearPins(prev, activeSection))}
                data-testid="clear-section-pins"
              >
                Clear
              </button>
            </div>
          </div>

          <ul className="min-h-0 flex-1 overflow-auto scroll-thin p-2" data-testid="section-picker">
            {activeSection === "entity" &&
              entities.map((entity) => (
                <PickerRow
                  key={entity.id}
                  kind="entity"
                  id={entity.id}
                  title={entityDisplay(entity)}
                  subtitle={`E-${entity.seq}`}
                  provenance={entity.provenance}
                  pinned={isPinned(pins, "entity", entity.id)}
                  onToggle={() => onTogglePin("entity", entity.id)}
                  onMove={(direction) =>
                    setPins((prev) => movePinned(prev, "entity", entity.id, direction))
                  }
                  onOpen={() => onSelectEntity(entity.id)}
                />
              ))}
            {activeSection === "finding" &&
              findings.map((finding) => (
                <PickerRow
                  key={finding.id}
                  kind="finding"
                  id={finding.id}
                  title={finding.title}
                  subtitle={`F-${finding.seq}`}
                  provenance={finding.provenance}
                  pinned={isPinned(pins, "finding", finding.id)}
                  onToggle={() => onTogglePin("finding", finding.id)}
                  onMove={(direction) =>
                    setPins((prev) => movePinned(prev, "finding", finding.id, direction))
                  }
                />
              ))}
            {activeSection === "hypothesis" &&
              hypotheses.map((hypothesis) => (
                <PickerRow
                  key={hypothesis.id}
                  kind="hypothesis"
                  id={hypothesis.id}
                  title={hypothesis.title}
                  subtitle={`H-${hypothesis.seq}`}
                  provenance={hypothesis.provenance}
                  pinned={isPinned(pins, "hypothesis", hypothesis.id)}
                  onToggle={() => onTogglePin("hypothesis", hypothesis.id)}
                  onMove={(direction) =>
                    setPins((prev) =>
                      movePinned(prev, "hypothesis", hypothesis.id, direction),
                    )
                  }
                />
              ))}
            {activeSection === "event" &&
              events.map((event) => (
                <PickerRow
                  key={event.id}
                  kind="event"
                  id={event.id}
                  title={event.title}
                  subtitle={`C-${event.seq}`}
                  provenance={event.provenance}
                  pinned={isPinned(pins, "event", event.id)}
                  onToggle={() => onTogglePin("event", event.id)}
                  onMove={(direction) =>
                    setPins((prev) => movePinned(prev, "event", event.id, direction))
                  }
                />
              ))}
            {visibleIds.length === 0 && (
              <li
                className="px-2 py-4 text-center text-[11px]"
                style={{ color: "var(--text-faint)" }}
              >
                No items in this section.
              </li>
            )}
          </ul>
        </aside>

        <DossierPreview
          dossier={dossier}
          showRedactionTable={showRedactionTable}
          onToggleRedactionTable={() => setShowRedactionTable((value) => !value)}
          onSelectEntity={onSelectEntity}
        />
      </div>
    </div>
  );
}

type PickerRowProps = {
  kind: DossierSectionKind;
  id: string;
  title: string;
  subtitle: string;
  provenance: string;
  pinned: boolean;
  onToggle: () => void;
  onMove: (direction: "up" | "down") => void;
  onOpen?: () => void;
};

function PickerRow({
  kind,
  id,
  title,
  subtitle,
  provenance,
  pinned,
  onToggle,
  onMove,
  onOpen,
}: PickerRowProps) {
  return (
    <li
      className="mb-1 rounded-[3px] border px-2 py-1.5"
      style={{
        borderColor: pinned ? "var(--accent)" : "var(--border)",
        background: pinned ? "var(--accent-soft)" : "var(--bg-2)",
      }}
      data-testid={`picker-${kind}`}
      data-id={id}
      data-pinned={pinned ? "true" : "false"}
    >
      <div className="flex items-start gap-2">
        <button
          type="button"
          className="mt-0.5 rounded-[2px] px-1.5 py-0.5 text-[10px] font-semibold"
          style={{
            border: "1px solid var(--border)",
            color: pinned ? "var(--accent)" : "var(--text-muted)",
          }}
          onClick={onToggle}
          data-testid={`pin-toggle-${kind}`}
        >
          {pinned ? "Pinned" : "Pin"}
        </button>
        <div className="min-w-0 flex-1">
          {onOpen ? (
            <button
              type="button"
              className="block w-full truncate text-left text-[12px] hover:underline"
              onClick={onOpen}
            >
              {title}
            </button>
          ) : (
            <div className="truncate text-[12px]">{title}</div>
          )}
          <div
            className="mt-0.5 flex items-center gap-1.5 text-[10px]"
            style={{ color: "var(--text-faint)" }}
          >
            <span className="mono">{subtitle}</span>
            <ProvenanceBadge provenance={provenance} />
          </div>
        </div>
        {pinned && (
          <div className="flex flex-col gap-0.5">
            <button
              type="button"
              className="rounded-[2px] px-1 text-[10px]"
              style={{ border: "1px solid var(--border)" }}
              onClick={() => onMove("up")}
              data-testid={`pin-up-${kind}`}
              aria-label="Move up"
            >
              ↑
            </button>
            <button
              type="button"
              className="rounded-[2px] px-1 text-[10px]"
              style={{ border: "1px solid var(--border)" }}
              onClick={() => onMove("down")}
              data-testid={`pin-down-${kind}`}
              aria-label="Move down"
            >
              ↓
            </button>
          </div>
        )}
      </div>
    </li>
  );
}
