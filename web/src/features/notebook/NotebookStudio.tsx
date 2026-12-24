import { useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import type {
  Entity,
  Finding,
  Hypothesis,
  Marking,
  Relationship,
  Source,
} from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import { entityDisplay } from "../../lib/format";
import {
  NOTEBOOK_PREVIEW_DEBOUNCE_MS,
  NOTEBOOK_TEMPLATES,
  addNotebookSection,
  applyNotebookTemplate,
  buildNotebookExportRequest,
  buildNotebookPreviewRequest,
  canPreviewNotebook,
  createInitialNotebookState,
  insertCitationIntoActiveTarget,
  moveNotebookSection,
  removeNotebookSection,
  updateNotebookSection,
  type NotebookCitationKind,
  type NotebookComposerState,
  type NotebookTemplateId,
} from "./notebookState";

type Props = {
  client: ApiClient;
  caseId: string;
  caseName: string;
  caseMarking: Marking;
  asOf?: string;
  knownAt?: string;
  entities: Entity[];
  relationships: Relationship[];
  findings: Finding[];
  sources: Source[];
  selectedEntityId: string | null;
  onSelectEntity?: (entityId: string) => void;
};

type CiteItem = {
  id: string;
  kind: NotebookCitationKind;
  label: string;
  provenance: string;
};

function KpiTile({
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
      <div
        className="text-[10px] font-semibold uppercase tracking-wider"
        style={{ color: "var(--text-faint)" }}
      >
        {label}
      </div>
      <div className="mt-1 mono text-[16px] font-semibold">{value}</div>
    </div>
  );
}

function renderCitedPreview(
  text: string,
  citations: Array<{
    index: number;
    status: string;
    label?: string | null;
    provenance?: string | null;
    admiralty?: string | null;
    focus_entity_id?: string | null;
  }>,
  onSelectEntity?: (entityId: string) => void,
) {
  const parts = text.split(/(\[#\d+:[^\]]+\]|\[REDACTED:[^\]]+\]|\[UNRESOLVED:[^\]]+\])/g);
  return parts.map((part, index) => {
    const resolved = part.match(/^\[#(\d+):/);
    if (resolved) {
      const citation = citations.find((item) => item.index === Number(resolved[1]));
      return (
        <button
          key={`${part}-${index}`}
          type="button"
          className="mx-0.5 inline-flex items-center gap-1 rounded-[2px] border px-1 py-[1px] text-[11px]"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
          data-testid={`notebook-citation-chip-${resolved[1]}`}
          onClick={() => {
            if (citation?.focus_entity_id && onSelectEntity) {
              onSelectEntity(citation.focus_entity_id);
            }
          }}
        >
          <span>{part}</span>
          {citation?.provenance ? <ProvenanceBadge provenance={citation.provenance} /> : null}
          {citation?.admiralty ? (
            <span className="mono text-[10px]" style={{ color: "var(--text-muted)" }}>
              {citation.admiralty}
            </span>
          ) : null}
        </button>
      );
    }
    if (part.startsWith("[REDACTED:")) {
      return (
        <span
          key={`${part}-${index}`}
          className="mx-0.5 rounded-[2px] px-1 text-[11px] font-semibold"
          style={{ color: "#c45c5c", background: "rgba(196, 92, 92, 0.12)" }}
          data-testid="notebook-redacted-chip"
        >
          {part}
        </span>
      );
    }
    if (part.startsWith("[UNRESOLVED:")) {
      return (
        <span
          key={`${part}-${index}`}
          className="mx-0.5 rounded-[2px] px-1 text-[11px] font-semibold"
          style={{ color: "#c87619", background: "rgba(200, 118, 25, 0.12)" }}
          data-testid="notebook-unresolved-chip"
        >
          {part}
        </span>
      );
    }
    return <span key={`${part}-${index}`}>{part}</span>;
  });
}

export function NotebookStudio({
  client,
  caseId,
  caseName,
  caseMarking,
  asOf = "",
  knownAt = "",
  entities,
  relationships,
  findings,
  sources,
  selectedEntityId,
  onSelectEntity,
}: Props) {
  const [state, setState] = useState<NotebookComposerState>(() =>
    createInitialNotebookState(caseName),
  );
  const [hypotheses, setHypotheses] = useState<Hypothesis[]>([]);
  const [preview, setPreview] = useState<Awaited<
    ReturnType<ApiClient["previewNotebook"]>
  > | null>(null);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [exportDigest, setExportDigest] = useState<string | null>(null);
  const [exportError, setExportError] = useState<string | null>(null);
  const [citeOpen, setCiteOpen] = useState(true);

  useEffect(() => {
    setState(createInitialNotebookState(caseName));
    setPreview(null);
    setExportDigest(null);
  }, [caseId, caseName]);

  useEffect(() => {
    let cancelled = false;
    void client
      .listHypotheses(caseId, { maxMarking: caseMarking })
      .then((payload) => {
        if (!cancelled) {
          setHypotheses(payload.hypotheses);
        }
      })
      .catch(() => {
        if (!cancelled) {
          setHypotheses([]);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [caseId, caseMarking, client]);

  const citeItems = useMemo<CiteItem[]>(() => {
    const items: CiteItem[] = [
      ...entities.map((entity) => ({
        id: entity.id,
        kind: "entity" as const,
        label: entityDisplay(entity),
        provenance: entity.provenance,
      })),
      ...findings.map((finding) => ({
        id: finding.id,
        kind: "evidence" as const,
        label: finding.title,
        provenance: finding.provenance,
      })),
      ...sources.map((source) => ({
        id: source.id,
        kind: "evidence" as const,
        label: source.title,
        provenance: source.provenance,
      })),
      ...hypotheses.map((hypothesis) => ({
        id: hypothesis.id,
        kind: "hypothesis" as const,
        label: hypothesis.title,
        provenance: hypothesis.provenance,
      })),
      ...relationships.map((relationship) => ({
        id: relationship.id,
        kind: "link" as const,
        label: relationship.kind,
        provenance: relationship.provenance,
      })),
    ];
    const query = state.citeFilter.trim().toLowerCase();
    return items.filter((item) => {
      if (state.citeKind !== "all" && item.kind !== state.citeKind) {
        return false;
      }
      if (!query) {
        return true;
      }
      return (
        item.label.toLowerCase().includes(query) ||
        item.id.toLowerCase().includes(query) ||
        item.kind.includes(query)
      );
    });
  }, [
    entities,
    findings,
    hypotheses,
    relationships,
    sources,
    state.citeFilter,
    state.citeKind,
  ]);

  const refreshPreview = async () => {
    if (!canPreviewNotebook(state)) {
      return;
    }
    setBusy(true);
    setPreviewError(null);
    try {
      const next = await client.previewNotebook(
        caseId,
        buildNotebookPreviewRequest(state, {
          maxMarking: caseMarking,
          asOf,
          knownAt,
        }),
      );
      setPreview(next);
    } catch (error) {
      setPreviewError(error instanceof Error ? error.message : "preview failed");
    } finally {
      setBusy(false);
    }
  };

  useEffect(() => {
    if (!canPreviewNotebook(state)) {
      return;
    }
    const timer = window.setTimeout(() => {
      void refreshPreview();
    }, NOTEBOOK_PREVIEW_DEBOUNCE_MS);
    return () => window.clearTimeout(timer);
    // Preview depends on authored text plus global TLP / bi-temporal context.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [
    asOf,
    caseId,
    caseMarking,
    knownAt,
    state.author,
    state.executiveSummary,
    state.sections,
    state.title,
  ]);

  const exportNotebook = async (format: "markdown" | "html" | "json") => {
    setExportError(null);
    try {
      const exported = await client.exportNotebook(
        caseId,
        buildNotebookExportRequest(state, format, {
          maxMarking: caseMarking,
          asOf,
          knownAt,
        }),
      );
      client.downloadNotebookExportFile(exported);
      setExportDigest(exported.sha256);
    } catch (error) {
      setExportError(error instanceof Error ? error.message : "export failed");
    }
  };

  const citeSelected = () => {
    if (!selectedEntityId) {
      return;
    }
    setState((current) => insertCitationIntoActiveTarget(current, "entity", selectedEntityId));
  };

  return (
    <div className="flex h-full min-h-0 flex-col" data-testid="notebook-studio">
      <div
        className="flex flex-wrap items-center gap-2 border-b px-4 py-3"
        style={{ borderColor: "var(--border)" }}
        data-testid="notebook-kpi-bar"
      >
        <KpiTile
          label="Resolved"
          value={preview?.citation_summary.resolved_count ?? 0}
          testId="notebook-kpi-resolved"
        />
        <KpiTile
          label="Redacted"
          value={preview?.citation_summary.redacted_count ?? 0}
          testId="notebook-kpi-redacted"
        />
        <KpiTile
          label="Unresolved"
          value={preview?.citation_summary.unresolved_count ?? 0}
          testId="notebook-kpi-unresolved"
        />
        <div className="flex items-center gap-1" data-testid="notebook-provenance-mix">
          <span className="text-[10px] uppercase" style={{ color: "var(--text-faint)" }}>
            COL {preview?.citation_summary.provenance_mix.collected ?? 0}
          </span>
          <span className="text-[10px] uppercase" style={{ color: "var(--text-faint)" }}>
            EXT {preview?.citation_summary.provenance_mix.extracted ?? 0}
          </span>
          <span className="text-[10px] uppercase" style={{ color: "var(--text-faint)" }}>
            ANL {preview?.citation_summary.provenance_mix.analyst ?? 0}
          </span>
          <span className="text-[10px] uppercase" style={{ color: "var(--text-faint)" }}>
            AI {preview?.citation_summary.provenance_mix.ai ?? 0}
          </span>
        </div>
        <MarkingPill marking={preview?.effective_marking ?? caseMarking} />
        <span
          className="mono rounded-[2px] border px-2 py-1 text-[10px]"
          style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
          data-testid="notebook-sha-preview"
        >
          SHA-256 {preview?.sha256_preview?.slice(0, 12) ?? "pending"}
        </span>
        <button
          type="button"
          className="rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          onClick={() => void refreshPreview()}
          data-testid="notebook-refresh-preview"
        >
          Refresh Preview
        </button>
      </div>
      {preview?.citation_summary.ai_citation_warning ? (
        <div
          className="border-b px-4 py-2 text-[12px] font-semibold"
          style={{
            borderColor: "var(--border)",
            background: "rgba(200, 118, 25, 0.16)",
            color: "#c87619",
          }}
          data-testid="notebook-ai-warning"
        >
          Contains AI-inferred citations — review before release
        </div>
      ) : null}
      <div className="grid min-h-0 flex-1 grid-cols-1 gap-0 lg:grid-cols-2">
        <section
          className="scroll-thin min-h-0 overflow-auto border-r p-4"
          style={{ borderColor: "var(--border)" }}
          data-testid="notebook-authoring-pane"
        >
          <div className="mb-3 text-[11px] font-semibold uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
            Investigator Notebook
          </div>
          <label className="mb-2 block text-[11px]" style={{ color: "var(--text-muted)" }}>
            Title
            <input
              className="mt-1 w-full rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
              style={{ borderColor: "var(--border)" }}
              value={state.title}
              onChange={(event) =>
                setState((current) => ({ ...current, title: event.target.value }))
              }
              data-testid="notebook-title"
            />
          </label>
          <label className="mb-2 block text-[11px]" style={{ color: "var(--text-muted)" }}>
            Author
            <input
              className="mt-1 w-full rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
              style={{ borderColor: "var(--border)" }}
              value={state.author}
              onChange={(event) =>
                setState((current) => ({ ...current, author: event.target.value }))
              }
              data-testid="notebook-author"
            />
          </label>
          <label className="mb-2 block text-[11px]" style={{ color: "var(--text-muted)" }}>
            Starter template
            <select
              className="mt-1 w-full rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
              style={{ borderColor: "var(--border)" }}
              defaultValue=""
              onChange={(event) => {
                const value = event.target.value as NotebookTemplateId | "";
                if (!value) {
                  return;
                }
                setState((current) => applyNotebookTemplate(current, value, caseName));
              }}
              data-testid="notebook-template"
            >
              <option value="">Choose a template…</option>
              {NOTEBOOK_TEMPLATES.map((template) => (
                <option key={template.id} value={template.id}>
                  {template.label}
                </option>
              ))}
            </select>
          </label>
          <label className="mb-3 block text-[11px]" style={{ color: "var(--text-muted)" }}>
            Executive summary
            <textarea
              className="mt-1 min-h-[88px] w-full rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
              style={{ borderColor: "var(--border)" }}
              value={state.executiveSummary}
              onFocus={() => setState((current) => ({ ...current, activeSectionId: null }))}
              onChange={(event) =>
                setState((current) => ({
                  ...current,
                  executiveSummary: event.target.value,
                }))
              }
              data-testid="notebook-summary"
            />
          </label>
          <div className="mb-2 flex items-center justify-between">
            <div className="text-[11px] font-semibold uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
              Sections
            </div>
            <button
              type="button"
              className="rounded-[3px] border px-2 py-1 text-[11px]"
              style={{ borderColor: "var(--border)" }}
              onClick={() => setState((current) => addNotebookSection(current))}
              data-testid="notebook-add-section"
            >
              Add section
            </button>
          </div>
          {state.sections.map((section, index) => (
            <article
              key={section.id}
              className="mb-3 rounded-[3px] border p-3"
              style={{
                borderColor:
                  state.activeSectionId === section.id ? "var(--accent)" : "var(--border)",
                background: "var(--bg-1)",
              }}
              data-testid={`notebook-section-${section.id}`}
            >
              <div className="mb-2 flex items-center gap-1">
                <input
                  className="flex-1 rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
                  style={{ borderColor: "var(--border)" }}
                  value={section.heading}
                  onFocus={() =>
                    setState((current) => ({ ...current, activeSectionId: section.id }))
                  }
                  onChange={(event) =>
                    setState((current) =>
                      updateNotebookSection(current, section.id, {
                        heading: event.target.value,
                      }),
                    )
                  }
                />
                <button
                  type="button"
                  className="rounded-[3px] border px-1.5 py-1 text-[10px]"
                  style={{ borderColor: "var(--border)" }}
                  onClick={() =>
                    setState((current) => moveNotebookSection(current, section.id, "up"))
                  }
                  disabled={index === 0}
                >
                  Up
                </button>
                <button
                  type="button"
                  className="rounded-[3px] border px-1.5 py-1 text-[10px]"
                  style={{ borderColor: "var(--border)" }}
                  onClick={() =>
                    setState((current) => moveNotebookSection(current, section.id, "down"))
                  }
                  disabled={index === state.sections.length - 1}
                >
                  Down
                </button>
                <button
                  type="button"
                  className="rounded-[3px] border px-1.5 py-1 text-[10px]"
                  style={{ borderColor: "var(--border)" }}
                  onClick={() =>
                    setState((current) => removeNotebookSection(current, section.id))
                  }
                >
                  Delete
                </button>
              </div>
              <textarea
                className="min-h-[96px] w-full rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
                style={{ borderColor: "var(--border)" }}
                value={section.body}
                onFocus={() =>
                  setState((current) => ({ ...current, activeSectionId: section.id }))
                }
                onChange={(event) =>
                  setState((current) =>
                    updateNotebookSection(current, section.id, { body: event.target.value }),
                  )
                }
              />
            </article>
          ))}
          <div
            className="rounded-[3px] border p-3"
            style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
            data-testid="notebook-cite-drawer"
          >
            <div className="mb-2 flex items-center justify-between">
              <div className="text-[11px] font-semibold uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
                Cite from Case
              </div>
              <button
                type="button"
                className="text-[11px]"
                onClick={() => setCiteOpen((open) => !open)}
              >
                {citeOpen ? "Hide" : "Show"}
              </button>
            </div>
            {citeOpen ? (
              <>
                <div className="mb-2 flex flex-wrap gap-2">
                  <input
                    className="flex-1 rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
                    style={{ borderColor: "var(--border)" }}
                    placeholder="Filter entities, evidence, hypotheses, links"
                    value={state.citeFilter}
                    onChange={(event) =>
                      setState((current) => ({ ...current, citeFilter: event.target.value }))
                    }
                    data-testid="notebook-cite-filter"
                  />
                  <select
                    className="rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
                    style={{ borderColor: "var(--border)" }}
                    value={state.citeKind}
                    onChange={(event) =>
                      setState((current) => ({
                        ...current,
                        citeKind: event.target.value as NotebookComposerState["citeKind"],
                      }))
                    }
                  >
                    <option value="all">All</option>
                    <option value="entity">Entities</option>
                    <option value="evidence">Evidence</option>
                    <option value="hypothesis">Hypotheses</option>
                    <option value="link">Links</option>
                  </select>
                  <button
                    type="button"
                    className="rounded-[3px] border px-2 py-1 text-[11px]"
                    style={{ borderColor: "var(--accent)", color: "var(--accent)" }}
                    onClick={citeSelected}
                    disabled={!selectedEntityId}
                    data-testid="notebook-cite-selected"
                  >
                    Cite selected entity
                  </button>
                </div>
                <ul className="max-h-48 overflow-auto scroll-thin">
                  {citeItems.slice(0, 40).map((item) => (
                    <li key={`${item.kind}-${item.id}`}>
                      <button
                        type="button"
                        className="flex w-full items-center gap-2 px-1 py-1 text-left text-[12px]"
                        onClick={() =>
                          setState((current) =>
                            insertCitationIntoActiveTarget(current, item.kind, item.id),
                          )
                        }
                        data-testid={`notebook-cite-${item.kind}-${item.id}`}
                      >
                        <span className="uppercase text-[10px]" style={{ color: "var(--text-faint)" }}>
                          {item.kind}
                        </span>
                        <span className="flex-1 truncate">{item.label}</span>
                        <ProvenanceBadge provenance={item.provenance} />
                      </button>
                    </li>
                  ))}
                </ul>
              </>
            ) : null}
          </div>
        </section>
        <section
          className="scroll-thin min-h-0 overflow-auto p-4"
          data-testid="notebook-preview-pane"
        >
          <div className="mb-3 text-[11px] font-semibold uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
            Live TLP-redacted preview
          </div>
          {previewError ? (
            <div className="mb-3 text-[12px]" style={{ color: "var(--danger)" }} data-testid="notebook-preview-error">
              {previewError}
            </div>
          ) : null}
          {busy && !preview ? (
            <div className="text-[12px]" style={{ color: "var(--text-muted)" }}>
              Resolving citations…
            </div>
          ) : null}
          {preview ? (
            <article data-testid="notebook-preview">
              <h2 className="text-[18px] font-semibold">{preview.title}</h2>
              <p className="mt-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
                {preview.case_name}
              </p>
              <div className="mt-3 text-[13px] leading-6" data-testid="notebook-preview-summary">
                {renderCitedPreview(
                  preview.rendered_summary,
                  preview.citations,
                  onSelectEntity,
                )}
              </div>
              {preview.rendered_sections.map((section) => (
                <div key={section.id} className="mt-4">
                  <h3 className="text-[14px] font-semibold">{section.heading}</h3>
                  <div className="mt-1 text-[13px] leading-6">
                    {renderCitedPreview(
                      section.rendered_body,
                      preview.citations,
                      onSelectEntity,
                    )}
                  </div>
                </div>
              ))}
              <div className="mt-5" data-testid="notebook-citation-ledger">
                <div className="mb-2 text-[11px] font-semibold uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
                  Evidence & Citation Footnotes Ledger
                </div>
                <ol className="space-y-1 text-[12px]">
                  {preview.citations.map((citation) => (
                    <li key={`${citation.citation_kind}-${citation.id}`}>
                      <button
                        type="button"
                        className="text-left"
                        onClick={() => {
                          if (citation.focus_entity_id && onSelectEntity) {
                            onSelectEntity(citation.focus_entity_id);
                          }
                        }}
                      >
                        #{citation.index}{" "}
                        {citation.status === "resolved"
                          ? `${citation.label ?? "cited"} (${citation.provenance ?? "ANL"})`
                          : citation.status === "redacted"
                            ? "[REDACTED]"
                            : "[UNRESOLVED]"}
                        {citation.admiralty ? ` · ${citation.admiralty}` : ""}
                      </button>
                    </li>
                  ))}
                </ol>
              </div>
              {preview.warnings.length > 0 ? (
                <ul className="mt-3 text-[11px]" style={{ color: "var(--text-muted)" }}>
                  {preview.warnings.map((warning) => (
                    <li key={warning}>{warning}</li>
                  ))}
                </ul>
              ) : null}
            </article>
          ) : null}
        </section>
      </div>
      <div
        className="flex flex-wrap items-center gap-2 border-t px-4 py-3"
        style={{ borderColor: "var(--border)" }}
        data-testid="notebook-export-bar"
      >
        <button
          type="button"
          className="rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          onClick={() => void exportNotebook("markdown")}
          data-testid="notebook-export-md"
        >
          Export Markdown
        </button>
        <button
          type="button"
          className="rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          onClick={() => void exportNotebook("html")}
          data-testid="notebook-export-html"
        >
          Export HTML
        </button>
        <button
          type="button"
          className="rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          onClick={() => void exportNotebook("json")}
          data-testid="notebook-export-json"
        >
          Export JSON
        </button>
        {exportDigest ? (
          <span
            className="mono rounded-[2px] border px-2 py-1 text-[10px]"
            style={{ borderColor: "var(--ok)", color: "var(--ok)" }}
            data-testid="notebook-export-digest"
          >
            Audited SHA-256 {exportDigest}
          </span>
        ) : null}
        {exportError ? (
          <span className="text-[11px]" style={{ color: "var(--danger)" }}>
            {exportError}
          </span>
        ) : null}
      </div>
    </div>
  );
}
