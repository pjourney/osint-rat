import { useCallback, useEffect, useState } from "react";
import {
  triggerBlobDownload,
  type ApiClient,
} from "../../api/client";
import type {
  AuditVerifyReport,
  ExportFormat,
  Marking,
  RedactionManifest,
} from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import { formatHash } from "../../lib/format";

type Props = {
  client: ApiClient;
  caseId: string;
  caseName?: string;
  caseMarking?: Marking;
};

const MARKING_OPTIONS: Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];

const EXPORT_FORMATS: Array<{ id: ExportFormat; label: string }> = [
  { id: "archive", label: "Redacted JSON archive" },
  { id: "stix", label: "STIX 2.1" },
  { id: "graphml", label: "GraphML" },
  { id: "csv_nodes", label: "CSV nodes" },
  { id: "csv_edges", label: "CSV edges" },
  { id: "html", label: "Offline HTML dossier" },
];

export function ReleaseTab({
  client,
  caseId,
  caseName,
  caseMarking = "tlp:clear",
}: Props) {
  const [verify, setVerify] = useState<AuditVerifyReport | null>(null);
  const [ceiling, setCeiling] = useState<Marking>(
    caseMarking === "unmarked" ? "tlp:clear" : caseMarking,
  );
  const [format, setFormat] = useState<ExportFormat>("archive");
  const [lastRedaction, setLastRedaction] = useState<RedactionManifest | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const reloadVerify = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const report = await client.verifyAudit(caseId);
      setVerify(report);
    } catch (err) {
      setError(err instanceof Error ? err.message : "audit verify failed");
    } finally {
      setBusy(false);
    }
  }, [caseId, client]);

  useEffect(() => {
    void reloadVerify();
  }, [reloadVerify]);

  const onExport = async () => {
    setBusy(true);
    setError(null);
    setMessage(null);
    try {
      const download = await client.exportInvestigation(caseId, {
        format,
        maxMarking: ceiling,
      });
      triggerBlobDownload(download);
      setLastRedaction(download.redaction ?? null);
      setMessage(
        `Downloaded ${download.filename} (${download.contentType})` +
          (download.redaction
            ? ` · redacted ${download.redaction.total_redacted}`
            : ""),
      );
    } catch (err) {
      setError(err instanceof Error ? err.message : "export failed");
    } finally {
      setBusy(false);
    }
  };

  const onReport = async () => {
    setBusy(true);
    setError(null);
    setMessage(null);
    try {
      const download = await client.downloadReport(caseId, {
        maxMarking: ceiling,
      });
      triggerBlobDownload(download);
      setMessage(`Downloaded ${download.filename}`);
    } catch (err) {
      setError(err instanceof Error ? err.message : "report failed");
    } finally {
      setBusy(false);
    }
  };

  const chainStatus = verify
    ? verify.valid
      ? "VERIFIED"
      : "TAMPERED"
    : "UNKNOWN";

  return (
    <div className="flex min-h-0 flex-1 flex-col" data-testid="release-tab">
      {error && (
        <div
          className="border-b px-4 py-2 text-[12px]"
          style={{ borderColor: "var(--border)", color: "var(--danger)" }}
          data-testid="release-error"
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
          data-testid="release-message"
        >
          {message}
        </div>
      )}
      <div className="grid min-h-0 flex-1 gap-0 lg:grid-cols-2">
        <section
          className="border-b px-4 py-4 lg:border-b-0 lg:border-r"
          style={{ borderColor: "var(--border)" }}
          data-testid="audit-verify-card"
        >
          <div className="flex items-start justify-between gap-2">
            <div>
              <h3 className="text-[12px] font-semibold uppercase tracking-wider">
                SHA-256 Audit Chain
              </h3>
              <p className="mt-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
                {caseName ?? caseId}
              </p>
            </div>
            <button
              type="button"
              className="rounded-[3px] px-2 py-1 text-[11px]"
              style={{ border: "1px solid var(--border)" }}
              onClick={() => void reloadVerify()}
              disabled={busy}
              data-testid="audit-reverify"
            >
              Re-verify
            </button>
          </div>
          <div
            className="mt-4 inline-flex items-center rounded-[3px] px-3 py-1.5 text-[13px] font-semibold tracking-wide"
            style={{
              background: verify?.valid
                ? "rgba(35, 133, 81, 0.16)"
                : "rgba(190, 55, 55, 0.18)",
              color: verify?.valid ? "var(--ok)" : "var(--danger)",
              border: "1px solid var(--border)",
            }}
            data-testid="audit-chain-status"
            data-status={chainStatus}
          >
            {chainStatus}
          </div>
          {verify && (
            <dl className="mt-4 space-y-2 text-[12px]">
              <div className="flex justify-between gap-4">
                <dt style={{ color: "var(--text-muted)" }}>Entry count</dt>
                <dd className="mono" data-testid="audit-entry-count">
                  {verify.entry_count}
                </dd>
              </div>
              <div className="flex justify-between gap-4">
                <dt style={{ color: "var(--text-muted)" }}>Head hash</dt>
                <dd className="mono truncate" data-testid="audit-head-hash">
                  {formatHash(verify.head_hash ?? "")}
                </dd>
              </div>
              {verify.first_broken_index !== null &&
                verify.first_broken_index !== undefined && (
                  <div className="flex justify-between gap-4">
                    <dt style={{ color: "var(--text-muted)" }}>First broken</dt>
                    <dd className="mono">{verify.first_broken_index}</dd>
                  </div>
                )}
              {verify.error && (
                <div className="text-[11px]" style={{ color: "var(--danger)" }}>
                  {verify.error}
                </div>
              )}
            </dl>
          )}
          <div
            className="mt-6 rounded-[3px] border px-3 py-3 text-[11px]"
            style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
            data-testid="custody-note"
          >
            Ed25519 release signing (`bastion release keygen|sign|verify`) remains
            CLI-only. This studio verifies the hash-chained audit log and exports
            under a marking ceiling; signed attestations are recorded as{" "}
            <span className="mono">release_signed</span> audit events when produced
            offline.
          </div>
        </section>
        <section className="flex min-h-0 flex-col px-4 py-4" data-testid="export-studio">
          <h3 className="text-[12px] font-semibold uppercase tracking-wider">
            Marking-Ceiling Release & Export
          </h3>
          <p className="mt-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
            One-click browser download via Blob — no external CDN.
          </p>
          <label className="mt-4 block text-[11px]" style={{ color: "var(--text-muted)" }}>
            Release marking ceiling
            <div className="mt-1 flex items-center gap-2">
              <select
                className="flex-1 rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px]"
                style={{ borderColor: "var(--border)" }}
                value={ceiling}
                onChange={(event) => setCeiling(event.target.value as Marking)}
                data-testid="export-ceiling"
              >
                {MARKING_OPTIONS.map((marking) => (
                  <option key={marking} value={marking}>
                    {marking.toUpperCase()}
                  </option>
                ))}
              </select>
              <MarkingPill marking={ceiling} />
            </div>
          </label>
          <label className="mt-3 block text-[11px]" style={{ color: "var(--text-muted)" }}>
            Format
            <select
              className="mt-1 w-full rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px]"
              style={{ borderColor: "var(--border)" }}
              value={format}
              onChange={(event) => setFormat(event.target.value as ExportFormat)}
              data-testid="export-format"
            >
              {EXPORT_FORMATS.map((item) => (
                <option key={item.id} value={item.id}>
                  {item.label}
                </option>
              ))}
            </select>
          </label>
          <div className="mt-4 flex flex-wrap gap-2">
            <button
              type="button"
              className="rounded-[3px] px-3 py-1.5 text-[12px] font-medium"
              style={{ background: "var(--accent)", color: "#f4f8ff" }}
              onClick={() => void onExport()}
              disabled={busy}
              data-testid="export-download"
            >
              Download Export
            </button>
            <button
              type="button"
              className="rounded-[3px] px-3 py-1.5 text-[12px]"
              style={{ border: "1px solid var(--border)" }}
              onClick={() => void onReport()}
              disabled={busy}
              data-testid="export-report"
            >
              Download Markdown Report
            </button>
          </div>
          {lastRedaction && (
            <div
              className="mt-4 rounded-[3px] border px-3 py-3"
              style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
              data-testid="redaction-manifest"
            >
              <div className="text-[11px] font-semibold uppercase tracking-wider">
                Redaction manifest
              </div>
              <div className="mt-2 flex flex-wrap gap-3 text-[12px]">
                <span>
                  Ceiling <MarkingPill marking={lastRedaction.max_marking} />
                </span>
                <span className="mono" data-testid="redaction-total">
                  total {lastRedaction.total_redacted}
                </span>
              </div>
              <dl className="mt-2 grid grid-cols-2 gap-x-4 gap-y-1 text-[11px]">
                {Object.entries(lastRedaction.counts).map(([key, value]) => (
                  <div key={key} className="flex justify-between gap-2">
                    <dt style={{ color: "var(--text-muted)" }}>{key}</dt>
                    <dd className="mono">{value}</dd>
                  </div>
                ))}
              </dl>
            </div>
          )}
        </section>
      </div>
    </div>
  );
}
