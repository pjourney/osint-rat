import { useCallback, useEffect, useRef, useState } from "react";
import type { ApiClient } from "../../api/client";
import type {
  CustodyAuditReportView,
  Marking,
  ReleaseExportView,
  ReleaseObjectCounts,
  ReleasePreviewView,
  SignatureVerifyView,
} from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import { formatHash, formatTimestamp } from "../../lib/format";
import {
  CUSTODY_FORMAT_OPTIONS,
  CUSTODY_MARKING_OPTIONS,
  acceptVerifyLocalFileName,
  buildCustodyExportRequest,
  buildCustodyReleaseRequest,
  buildCustodyVerifyRequest,
  canExportCustodyRelease,
  canPreviewCustodyRelease,
  chainStatusBadge,
  createInitialCustodyState,
  downloadCustodyReleaseBundle,
  filterAuditEntries,
  releaseCountsTotal,
  signatureVerifyStatus,
  type CustodyStudioState,
} from "./custodyState";

type Props = {
  client: ApiClient;
  caseId: string;
  caseMarking?: Marking;
};

function CountsTable({
  label,
  counts,
  testId,
}: {
  label: string;
  counts: ReleaseObjectCounts;
  testId: string;
}) {
  return (
    <div
      className="rounded-[3px] border px-3 py-2"
      style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
    >
      <div className="text-[10px] font-semibold uppercase tracking-wider">{label}</div>
      <dl className="mt-1 grid grid-cols-2 gap-x-3 gap-y-0.5 text-[11px]" data-testid={testId}>
        {(Object.keys(counts) as Array<keyof ReleaseObjectCounts>).map((key) => (
          <div key={key} className="flex justify-between gap-2">
            <dt style={{ color: "var(--text-muted)" }}>{key.replace(/_/g, " ")}</dt>
            <dd className="mono">{counts[key]}</dd>
          </div>
        ))}
        <div
          className="col-span-2 flex justify-between gap-2 border-t pt-1"
          style={{ borderColor: "var(--border)" }}
        >
          <dt style={{ color: "var(--text-muted)" }}>total</dt>
          <dd className="mono font-medium">{releaseCountsTotal(counts)}</dd>
        </div>
      </dl>
    </div>
  );
}

export function CustodyReleasePanel({
  client,
  caseId,
  caseMarking = "tlp:clear",
}: Props) {
  const [state, setState] = useState<CustodyStudioState>(() =>
    createInitialCustodyState(caseMarking),
  );
  const [audit, setAudit] = useState<CustodyAuditReportView | null>(null);
  const [preview, setPreview] = useState<ReleasePreviewView | null>(null);
  const [lastExport, setLastExport] = useState<ReleaseExportView | null>(null);
  const [verifyResult, setVerifyResult] = useState<SignatureVerifyView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const verifyFileRef = useRef<HTMLInputElement | null>(null);

  const patch = (partial: Partial<CustodyStudioState>) => {
    setState((current) => ({ ...current, ...partial }));
  };

  const reloadAudit = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const report = await client.getCustodyAudit(caseId, { limit: 200 });
      setAudit(report);
    } catch (err) {
      setError(err instanceof Error ? err.message : "custody audit failed");
      setAudit(null);
    } finally {
      setBusy(false);
    }
  }, [caseId, client]);

  useEffect(() => {
    void reloadAudit();
  }, [reloadAudit]);

  useEffect(() => {
    setState((current) => ({
      ...current,
      ceiling: caseMarking === "unmarked" ? "tlp:clear" : caseMarking,
    }));
  }, [caseMarking]);

  const chainStatus = chainStatusBadge(audit);
  const verifyStatus = signatureVerifyStatus(verifyResult);
  const visibleEntries = filterAuditEntries(audit?.entries ?? [], state.filter);
  const previewEnabled = canPreviewCustodyRelease({ audit, busy });
  const exportEnabled = canExportCustodyRelease({
    audit,
    preview,
    reason: state.reason,
    busy,
  });

  const onPreview = async () => {
    setBusy(true);
    setError(null);
    setMessage(null);
    setLastExport(null);
    try {
      const report = await client.previewCustodyRelease(
        caseId,
        buildCustodyReleaseRequest(state),
      );
      setPreview(report);
    } catch (err) {
      setPreview(null);
      setError(err instanceof Error ? err.message : "release preview failed");
    } finally {
      setBusy(false);
    }
  };

  const onExport = async () => {
    if (!exportEnabled) {
      return;
    }
    setBusy(true);
    setError(null);
    setMessage(null);
    try {
      const exported = await client.exportCustodyRelease(
        caseId,
        buildCustodyExportRequest(state),
      );
      setLastExport(exported);
      downloadCustodyReleaseBundle(exported);
      setMessage(
        `Downloaded ${exported.filename} · SHA-256 ${formatHash(exported.payload_sha256, 16)}`,
      );
      void reloadAudit();
    } catch (err) {
      setError(err instanceof Error ? err.message : "release export failed");
    } finally {
      setBusy(false);
    }
  };

  const onVerify = async () => {
    const built = buildCustodyVerifyRequest(state);
    if ("error" in built) {
      setError(built.error);
      setVerifyResult(null);
      return;
    }
    setBusy(true);
    setError(null);
    setMessage(null);
    setVerifyResult(null);
    try {
      const result = await client.verifyCustodySignature(built);
      setVerifyResult(result);
    } catch (err) {
      setError(err instanceof Error ? err.message : "signature verify failed");
    } finally {
      setBusy(false);
    }
  };

  const onVerifyFile = async (file: File | undefined) => {
    if (!file) {
      return;
    }
    if (!acceptVerifyLocalFileName(file.name)) {
      setError("Choose a local .json attestation file");
      return;
    }
    try {
      const text = await file.text();
      patch({ verifyPayload: text });
      setVerifyResult(null);
      setError(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : "could not read file");
    }
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col" data-testid="custody-release-panel">
      <div
        className="border-b px-4 py-3"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      >
        <div
          className="text-[10px] font-semibold uppercase tracking-[0.16em]"
          style={{ color: "var(--text-faint)" }}
        >
          Cryptographic Custody
        </div>
        <h3 className="text-[14px] font-semibold tracking-tight">
          Custody &amp; Marking-Ceiling Release Studio
        </h3>
        <p className="mt-0.5 text-[12px]" style={{ color: "var(--text-muted)" }}>
          Hash-chain inspector, TLP ceiling dry-run exports, and offline Ed25519 verification —
          keys never leave the analyst workstation except public key material.
        </p>
      </div>

      {error && (
        <div
          className="border-b px-4 py-2 text-[12px]"
          style={{ borderColor: "var(--border)", color: "var(--danger)" }}
          data-testid="custody-error"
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
          data-testid="custody-message"
        >
          {message}
        </div>
      )}

      <div className="min-h-0 flex-1 overflow-auto">
        <section
          className="border-b px-4 py-4"
          style={{ borderColor: "var(--border)" }}
          data-testid="custody-audit-inspector"
        >
          <div className="flex flex-wrap items-start justify-between gap-2">
            <div>
              <h4 className="text-[12px] font-semibold uppercase tracking-wider">
                Hash-Chain Custody Inspector
              </h4>
              <p className="mt-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
                Newest-first timeline linking <span className="mono">prev_hash</span> →{" "}
                <span className="mono">entry_hash</span>.
              </p>
            </div>
            <button
              type="button"
              className="rounded-[3px] px-2 py-1 text-[11px]"
              style={{ border: "1px solid var(--border)" }}
              onClick={() => void reloadAudit()}
              disabled={busy}
              data-testid="custody-audit-refresh"
            >
              Refresh chain
            </button>
          </div>
          <div
            className="mt-3 inline-flex items-center rounded-[3px] px-3 py-1.5 text-[13px] font-semibold tracking-wide"
            style={{
              background:
                chainStatus === "VERIFIED"
                  ? "rgba(35, 133, 81, 0.16)"
                  : chainStatus === "BROKEN"
                    ? "rgba(190, 55, 55, 0.18)"
                    : "var(--bg-1)",
              color:
                chainStatus === "VERIFIED"
                  ? "var(--ok)"
                  : chainStatus === "BROKEN"
                    ? "var(--danger)"
                    : "var(--text-muted)",
              border: "1px solid var(--border)",
            }}
            data-testid="custody-chain-status"
            data-status={chainStatus}
          >
            {chainStatus}
          </div>
          {audit && (
            <dl className="mt-3 flex flex-wrap gap-x-6 gap-y-1 text-[12px]">
              <div className="flex gap-2">
                <dt style={{ color: "var(--text-muted)" }}>Entries</dt>
                <dd className="mono" data-testid="custody-entry-count">
                  {audit.entry_count}
                </dd>
              </div>
              <div className="flex gap-2">
                <dt style={{ color: "var(--text-muted)" }}>Genesis</dt>
                <dd className="mono">{formatHash(audit.genesis_hash)}</dd>
              </div>
              <div className="flex gap-2">
                <dt style={{ color: "var(--text-muted)" }}>Head</dt>
                <dd className="mono" data-testid="custody-head-hash">
                  {formatHash(audit.head_hash)}
                </dd>
              </div>
              {audit.truncated && (
                <span className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                  Timeline truncated — increase limit to load older rows.
                </span>
              )}
            </dl>
          )}
          <label className="mt-3 block text-[11px]" style={{ color: "var(--text-muted)" }}>
            Filter timeline
            <input
              type="search"
              className="mt-1 w-full max-w-md rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px]"
              style={{ borderColor: "var(--border)" }}
              value={state.filter}
              onChange={(event) => patch({ filter: event.target.value })}
              placeholder="actor, action, hash…"
              data-testid="custody-audit-filter"
            />
          </label>
          <div
            className="mt-3 overflow-auto rounded-[3px] border"
            style={{ borderColor: "var(--border)", maxHeight: "220px" }}
            data-testid="custody-audit-timeline"
          >
            <table className="w-full text-left text-[11px]">
              <thead
                style={{
                  background: "var(--bg-1)",
                  color: "var(--text-muted)",
                  position: "sticky",
                  top: 0,
                }}
              >
                <tr>
                  <th className="px-2 py-1.5 font-medium">Seq</th>
                  <th className="px-2 py-1.5 font-medium">When</th>
                  <th className="px-2 py-1.5 font-medium">Actor</th>
                  <th className="px-2 py-1.5 font-medium">Action</th>
                  <th className="px-2 py-1.5 font-medium">Hash chain</th>
                </tr>
              </thead>
              <tbody>
                {visibleEntries.length === 0 ? (
                  <tr>
                    <td
                      colSpan={5}
                      className="px-2 py-4 text-center"
                      style={{ color: "var(--text-muted)" }}
                    >
                      {audit ? "No entries match filter" : "Loading…"}
                    </td>
                  </tr>
                ) : (
                  visibleEntries.map((entry) => (
                    <tr
                      key={entry.id}
                      className="border-t"
                      style={{ borderColor: "var(--border)" }}
                      data-testid={`custody-audit-row-${entry.seq}`}
                    >
                      <td className="mono px-2 py-1.5">{entry.seq}</td>
                      <td className="px-2 py-1.5 whitespace-nowrap">
                        {formatTimestamp(entry.timestamp)}
                      </td>
                      <td className="px-2 py-1.5">{entry.actor}</td>
                      <td className="px-2 py-1.5">
                        <div className="font-medium">{entry.action}</div>
                        <div style={{ color: "var(--text-muted)" }}>{entry.summary}</div>
                      </td>
                      <td className="mono px-2 py-1.5 text-[10px]">
                        {formatHash(entry.prev_hash, 8)} → {formatHash(entry.entry_hash, 8)}
                      </td>
                    </tr>
                  ))
                )}
              </tbody>
            </table>
          </div>
          {audit?.failure_reason && (
            <p className="mt-2 text-[11px]" style={{ color: "var(--danger)" }}>
              {audit.failure_reason}
            </p>
          )}
        </section>

        <div className="grid gap-0 lg:grid-cols-2">
          <section
            className="border-b px-4 py-4 lg:border-b-0 lg:border-r"
            style={{ borderColor: "var(--border)" }}
            data-testid="custody-release-builder"
          >
            <h4 className="text-[12px] font-semibold uppercase tracking-wider">
              TLP Release Builder
            </h4>
            <p className="mt-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
              Dry-run marking-ceiling redaction, then export an in-memory bundle with SHA-256
              manifest.
            </p>
            <label className="mt-3 block text-[11px]" style={{ color: "var(--text-muted)" }}>
              Ceiling
              <div className="mt-1 flex items-center gap-2">
                <select
                  className="flex-1 rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px]"
                  style={{ borderColor: "var(--border)" }}
                  value={state.ceiling}
                  onChange={(event) => {
                    patch({ ceiling: event.target.value as Marking });
                    setPreview(null);
                    setLastExport(null);
                  }}
                  data-testid="custody-ceiling"
                >
                  {CUSTODY_MARKING_OPTIONS.map((marking) => (
                    <option key={marking} value={marking}>
                      {marking.toUpperCase()}
                    </option>
                  ))}
                </select>
                <MarkingPill marking={state.ceiling} />
              </div>
            </label>
            <label className="mt-3 block text-[11px]" style={{ color: "var(--text-muted)" }}>
              Format
              <select
                className="mt-1 w-full rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px]"
                style={{ borderColor: "var(--border)" }}
                value={state.format}
                onChange={(event) => {
                  patch({ format: event.target.value as CustodyStudioState["format"] });
                  setPreview(null);
                  setLastExport(null);
                }}
                data-testid="custody-format"
              >
                {CUSTODY_FORMAT_OPTIONS.map((item) => (
                  <option key={item.id} value={item.id}>
                    {item.label}
                  </option>
                ))}
              </select>
            </label>
            <label className="mt-3 block text-[11px]" style={{ color: "var(--text-muted)" }}>
              Analyst rationale (required for export)
              <textarea
                className="mt-1 min-h-[64px] w-full rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px]"
                style={{ borderColor: "var(--border)" }}
                value={state.reason}
                onChange={(event) => patch({ reason: event.target.value })}
                data-testid="custody-reason"
              />
            </label>
            <div className="mt-3 flex flex-wrap gap-2">
              <button
                type="button"
                className="rounded-[3px] px-3 py-1.5 text-[12px]"
                style={{ border: "1px solid var(--border)" }}
                onClick={() => void onPreview()}
                disabled={!previewEnabled}
                data-testid="custody-preview-btn"
              >
                Preview redaction
              </button>
              <button
                type="button"
                className="rounded-[3px] px-3 py-1.5 text-[12px] font-medium"
                style={{ background: "var(--accent)", color: "#f4f8ff" }}
                onClick={() => void onExport()}
                disabled={!exportEnabled}
                data-testid="custody-export-btn"
              >
                Generate release bundle
              </button>
            </div>
            {preview && (
              <div className="mt-4 space-y-2" data-testid="custody-preview">
                {preview.case_exceeds_ceiling && (
                  <div
                    className="rounded-[3px] border px-3 py-2 text-[11px]"
                    style={{ borderColor: "var(--danger)", color: "var(--danger)" }}
                    data-testid="custody-ceiling-block"
                  >
                    Case marking exceeds selected ceiling — export blocked.
                    {preview.reason ? ` ${preview.reason}` : ""}
                  </div>
                )}
                <div className="flex flex-wrap items-center gap-2 text-[11px]">
                  <span style={{ color: "var(--text-muted)" }}>Case</span>
                  <MarkingPill marking={preview.case_marking} />
                  <span style={{ color: "var(--text-muted)" }}>· format</span>
                  <span className="mono">{preview.format}</span>
                </div>
                <div className="grid gap-2 sm:grid-cols-2">
                  <CountsTable label="Kept" counts={preview.kept} testId="custody-kept-counts" />
                  <CountsTable
                    label="Redacted"
                    counts={preview.redacted}
                    testId="custody-redacted-counts"
                  />
                </div>
              </div>
            )}
            {lastExport && (
              <div
                className="mt-4 rounded-[3px] border px-3 py-3 text-[11px]"
                style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
                data-testid="custody-export-manifest"
              >
                <div className="font-semibold uppercase tracking-wider">Release manifest</div>
                <dl className="mt-2 space-y-1">
                  <div className="flex justify-between gap-2">
                    <dt style={{ color: "var(--text-muted)" }}>SHA-256</dt>
                    <dd className="mono" data-testid="custody-payload-sha256">
                      {lastExport.payload_sha256}
                    </dd>
                  </div>
                  <div className="flex justify-between gap-2">
                    <dt style={{ color: "var(--text-muted)" }}>Bytes</dt>
                    <dd className="mono">{lastExport.byte_length}</dd>
                  </div>
                  <div className="flex justify-between gap-2">
                    <dt style={{ color: "var(--text-muted)" }}>Audit entry</dt>
                    <dd className="mono truncate">{lastExport.audit_entry_id}</dd>
                  </div>
                </dl>
              </div>
            )}
          </section>

          <section className="px-4 py-4" data-testid="custody-signature-verifier">
            <h4 className="text-[12px] font-semibold uppercase tracking-wider">
              Ed25519 Signature Verifier
            </h4>
            <p className="mt-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
              Paste signed JSON or load a local attestation file. Public key only — never private
              keys.
            </p>
            <label className="mt-3 block text-[11px]" style={{ color: "var(--text-muted)" }}>
              Signed payload / attestation JSON
              <textarea
                className="mt-1 min-h-[100px] w-full rounded-[3px] border bg-transparent px-2 py-1.5 font-mono text-[11px]"
                style={{ borderColor: "var(--border)" }}
                value={state.verifyPayload}
                onChange={(event) => {
                  patch({ verifyPayload: event.target.value });
                  setVerifyResult(null);
                }}
                data-testid="custody-verify-payload"
              />
            </label>
            <div className="mt-2 flex flex-wrap gap-2">
              <input
                ref={verifyFileRef}
                type="file"
                accept=".json,application/json"
                className="hidden"
                onChange={(event) => void onVerifyFile(event.target.files?.[0])}
                data-testid="custody-verify-file-input"
              />
              <button
                type="button"
                className="rounded-[3px] px-2 py-1 text-[11px]"
                style={{ border: "1px solid var(--border)" }}
                onClick={() => verifyFileRef.current?.click()}
                data-testid="custody-verify-file-btn"
              >
                Load local file
              </button>
            </div>
            <label className="mt-3 block text-[11px]" style={{ color: "var(--text-muted)" }}>
              Trusted public key (PEM or hex)
              <textarea
                className="mt-1 min-h-[56px] w-full rounded-[3px] border bg-transparent px-2 py-1.5 font-mono text-[11px]"
                style={{ borderColor: "var(--border)" }}
                value={state.verifyPublicKey}
                onChange={(event) => {
                  patch({ verifyPublicKey: event.target.value });
                  setVerifyResult(null);
                }}
                data-testid="custody-verify-public-key"
              />
            </label>
            <button
              type="button"
              className="mt-3 rounded-[3px] px-3 py-1.5 text-[12px] font-medium"
              style={{ background: "var(--accent)", color: "#f4f8ff" }}
              onClick={() => void onVerify()}
              disabled={busy}
              data-testid="custody-verify-btn"
            >
              Verify signature
            </button>
            <div
              className="mt-3 inline-flex items-center rounded-[3px] px-3 py-1.5 text-[13px] font-semibold tracking-wide"
              style={{
                background:
                  verifyStatus === "VERIFIED"
                    ? "rgba(35, 133, 81, 0.16)"
                    : verifyStatus === "INVALID"
                      ? "rgba(190, 55, 55, 0.18)"
                      : "var(--bg-1)",
                color:
                  verifyStatus === "VERIFIED"
                    ? "var(--ok)"
                    : verifyStatus === "INVALID"
                      ? "var(--danger)"
                      : "var(--text-muted)",
                border: "1px solid var(--border)",
              }}
              data-testid="custody-verify-status"
              data-status={verifyStatus}
            >
              {verifyStatus}
            </div>
            {verifyResult && (
              <dl
                className="mt-3 space-y-1 text-[11px]"
                data-testid="custody-verify-result"
              >
                <div className="flex justify-between gap-2">
                  <dt style={{ color: "var(--text-muted)" }}>Key fingerprint</dt>
                  <dd className="mono">{formatHash(verifyResult.key_fingerprint, 16)}</dd>
                </div>
                <div className="flex justify-between gap-2">
                  <dt style={{ color: "var(--text-muted)" }}>Payload SHA-256</dt>
                  <dd className="mono" data-testid="custody-verify-payload-sha">
                    {verifyResult.payload_sha256 || "—"}
                  </dd>
                </div>
                {verifyResult.reason && (
                  <div style={{ color: "var(--danger)" }}>{verifyResult.reason}</div>
                )}
              </dl>
            )}
          </section>
        </div>
      </div>
    </div>
  );
}