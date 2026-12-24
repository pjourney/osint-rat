import { AdmiraltyBadge } from "../../components/AdmiraltyBadge";
import { MarkingPill } from "../../components/MarkingPill";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import { formatHash } from "../../lib/format";
import type { ComposedDossier, DossierSectionKind } from "./dossierBuilder";
import { includedBySection, markingLabel, sectionLabel } from "./dossierBuilder";

type Props = {
  dossier: ComposedDossier;
  showRedactionTable: boolean;
  onToggleRedactionTable: () => void;
  onSelectEntity: (entityId: string) => void;
};

const SECTION_ORDER: DossierSectionKind[] = [
  "entity",
  "finding",
  "hypothesis",
  "event",
];

export function DossierPreview({
  dossier,
  showRedactionTable,
  onToggleRedactionTable,
  onSelectEntity,
}: Props) {
  const sections = includedBySection(dossier);

  return (
    <div
      className="flex h-full min-h-0 flex-col overflow-auto scroll-thin"
      data-testid="dossier-preview"
      style={{ background: "var(--bg-0)" }}
    >
      <article className="mx-auto w-full max-w-3xl px-5 py-5">
        <header className="border-b pb-4" style={{ borderColor: "var(--border)" }}>
          <div
            className="text-[10px] font-semibold uppercase tracking-[0.16em]"
            style={{ color: "var(--text-faint)" }}
          >
            Intelligence Dossier
          </div>
          <h1
            className="mt-1 text-[20px] font-semibold tracking-tight"
            data-testid="preview-title"
          >
            {dossier.title}
          </h1>
          <div
            className="mt-2 flex flex-wrap items-center gap-2 text-[11px]"
            style={{ color: "var(--text-muted)" }}
          >
            <MarkingPill marking={dossier.ceiling} />
            <span>ceiling</span>
            <span>·</span>
            <span>{dossier.caseName}</span>
            <span className="mono">{dossier.generatedAt}</span>
          </div>
        </header>

        {dossier.summary.trim() !== "" && (
          <section className="mt-4" data-testid="preview-summary">
            <h2
              className="text-[10px] font-semibold uppercase tracking-[0.14em]"
              style={{ color: "var(--text-faint)" }}
            >
              Executive Summary
            </h2>
            <p
              className="mt-2 whitespace-pre-wrap text-[13px] leading-relaxed"
              style={{ color: "var(--text)" }}
            >
              {dossier.summary}
            </p>
          </section>
        )}

        {dossier.redacted.length > 0 && (
          <section
            className="mt-4 rounded-[3px] border px-3 py-2.5"
            style={{
              borderColor: "var(--marking)",
              background: "rgba(166, 99, 33, 0.12)",
            }}
            data-testid="redaction-banner"
          >
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="text-[12px]">
                <strong data-testid="redaction-count">{dossier.redacted.length}</strong>
                {" "}pinned item
                {dossier.redacted.length === 1 ? "" : "s"} excluded — marking exceeds{" "}
                <span className="mono">{markingLabel(dossier.ceiling)}</span>. Bodies omitted.
              </div>
              <button
                type="button"
                className="rounded-[3px] px-2 py-1 text-[11px]"
                style={{ border: "1px solid var(--border)" }}
                onClick={onToggleRedactionTable}
                data-testid="toggle-redaction-table"
              >
                {showRedactionTable ? "Hide" : "Show"} summary
              </button>
            </div>
            {showRedactionTable && (
              <table
                className="mt-2 w-full text-left text-[11px]"
                data-testid="redaction-table"
              >
                <thead>
                  <tr style={{ color: "var(--text-faint)" }}>
                    <th className="py-1 pr-2 font-medium">Kind</th>
                    <th className="py-1 pr-2 font-medium">Ref</th>
                    <th className="py-1 font-medium">Reason</th>
                  </tr>
                </thead>
                <tbody>
                  {dossier.redacted.map((entry) => (
                    <tr key={`${entry.kind}:${entry.id}`} data-testid="redaction-row">
                      <td className="py-1 pr-2 mono">{entry.kind}</td>
                      <td className="py-1 pr-2 mono">{entry.shortRef}</td>
                      <td className="py-1" style={{ color: "var(--text-muted)" }}>
                        {entry.reason}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </section>
        )}

        {SECTION_ORDER.map((kind) => {
          const items = sections[kind];
          if (items.length === 0) {
            return null;
          }
          return (
            <section key={kind} className="mt-6" data-testid={`preview-section-${kind}`}>
              <h2
                className="text-[10px] font-semibold uppercase tracking-[0.14em]"
                style={{ color: "var(--text-faint)" }}
              >
                {sectionLabel(kind)}
              </h2>
              <ul className="mt-2 space-y-2">
                {items.map((item) => (
                  <li
                    key={item.id}
                    className="rounded-[3px] border px-3 py-2.5"
                    style={{
                      borderColor: "var(--border)",
                      background: "var(--bg-1)",
                    }}
                    data-testid={`preview-item-${item.kind}`}
                    data-id={item.id}
                  >
                    <div className="flex flex-wrap items-start justify-between gap-2">
                      <div className="min-w-0">
                        <div className="text-[13px] font-medium">
                          <span className="mono" style={{ color: "var(--text-muted)" }}>
                            {item.shortRef}
                          </span>{" "}
                          {kind === "entity" ? (
                            <button
                              type="button"
                              className="text-left hover:underline"
                              onClick={() => onSelectEntity(item.id)}
                              data-testid="preview-open-entity"
                            >
                              {item.title}
                            </button>
                          ) : (
                            item.title
                          )}
                        </div>
                        {item.body.trim() !== "" && (
                          <p
                            className="mt-1 whitespace-pre-wrap text-[12px]"
                            style={{ color: "var(--text-muted)" }}
                          >
                            {item.body}
                          </p>
                        )}
                        {item.achSummary && (
                          <p
                            className="mt-1 mono text-[10px]"
                            style={{ color: "var(--text-faint)" }}
                          >
                            {item.achSummary}
                          </p>
                        )}
                      </div>
                      <div className="flex flex-wrap items-center gap-1.5">
                        <ProvenanceBadge provenance={item.provenance} />
                        <MarkingPill marking={item.marking} />
                        <AdmiraltyBadge grade={item.admiralty} />
                      </div>
                    </div>
                  </li>
                ))}
              </ul>
            </section>
          );
        })}

        {dossier.included.length === 0 && dossier.redacted.length === 0 && (
          <p
            className="mt-8 text-center text-[12px]"
            style={{ color: "var(--text-faint)" }}
            data-testid="preview-empty"
          >
            Pin entities, findings, hypotheses, or timeline events to compose this brief.
          </p>
        )}

        <footer
          className="mt-8 border-t pt-3 mono text-[11px]"
          style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
          data-testid="custody-footer"
          data-status={dossier.auditStatus}
        >
          SHA-256 audit chain:{" "}
          <span
            style={{
              color:
                dossier.auditStatus === "VERIFIED"
                  ? "var(--ok)"
                  : dossier.auditStatus === "TAMPERED"
                    ? "var(--danger)"
                    : "var(--text-muted)",
            }}
          >
            {dossier.auditStatus}
          </span>
          {" · "}
          entries {dossier.auditEntryCount}
          {dossier.auditHeadHash
            ? ` · head ${formatHash(dossier.auditHeadHash)}`
            : ""}
        </footer>
      </article>
    </div>
  );
}
