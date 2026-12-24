import { useCallback, useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import type { AuditStudioView, Marking } from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import {
  auditExportFilename,
  createInitialAuditStudioState,
  downloadAuditExport,
  formatAuditCertificateJson,
  formatAuditLedgerCsv,
  formatAuditMarkdownReport,
  maxBucketCount,
  patchAuditStudioState,
  prettyJson,
  selectedAuditEvent,
  shortHash,
  sortedCountEntries,
  toRfc3339End,
  toRfc3339Start,
  type AuditStudioUiState,
} from "./auditState";

type Props = {
  client: ApiClient;
  caseId: string;
  caseMarking?: Marking;
};

function TelemetryTile({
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
      <div className="mt-1 mono text-[15px] font-semibold">{value}</div>
    </div>
  );
}

function ActivityChart({ view }: { view: AuditStudioView }) {
  const buckets = view.summary.activity_buckets;
  const max = Math.max(1, maxBucketCount(view));
  const width = Math.max(240, buckets.length * 28);
  const height = 92;
  return (
    <svg
      role="img"
      aria-label="Daily audit activity"
      width="100%"
      height={height}
      viewBox={`0 0 ${width} ${height}`}
      data-testid="audit-activity-chart"
    >
      {buckets.map((bucket, index) => {
        const barHeight = Math.round((bucket.count / max) * 64);
        const x = 8 + index * 28;
        const y = 72 - barHeight;
        return (
          <g key={bucket.date}>
            <rect
              x={x}
              y={y}
              width={18}
              height={barHeight}
              rx={2}
              fill="var(--accent)"
            />
            <text
              x={x + 9}
              y={86}
              textAnchor="middle"
              fontSize="8"
              fill="var(--text-faint)"
            >
              {bucket.date.slice(5)}
            </text>
          </g>
        );
      })}
    </svg>
  );
}

export function AuditStudio({ client, caseId, caseMarking = "tlp:clear" }: Props) {
  const [ui, setUi] = useState<AuditStudioUiState>(() => createInitialAuditStudioState());
  const [studio, setStudio] = useState<AuditStudioView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const patch = useCallback((partial: Partial<AuditStudioUiState>) => {
    setUi((current) => patchAuditStudioState(current, partial));
  }, []);

  const reload = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const next = await client.getAuditStudio(caseId, {
        markingCeiling: caseMarking,
        eventKind: ui.eventKind === "all" ? undefined : ui.eventKind,
        actor: ui.actor === "all" ? undefined : ui.actor,
        q: ui.query.trim() || undefined,
        from: toRfc3339Start(ui.from),
        to: toRfc3339End(ui.to),
      });
      setStudio(next);
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to load audit studio");
    } finally {
      setBusy(false);
    }
  }, [caseId, caseMarking, client, ui.actor, ui.eventKind, ui.from, ui.query, ui.to]);

  useEffect(() => {
    void reload();
  }, [reload]);

  const selected = useMemo(
    () => selectedAuditEvent(studio, ui.selectedSeq),
    [studio, ui.selectedSeq],
  );
  const kindCounts = useMemo(
    () => sortedCountEntries(studio?.summary.event_kind_counts ?? {}),
    [studio],
  );
  const actorCounts = useMemo(
    () => sortedCountEntries(studio?.summary.actor_counts ?? {}),
    [studio],
  );
  const chainReady = studio !== null;
  const verified = studio?.chain_verification.verified ?? false;
  const bannerLabel = !chainReady
    ? "VERIFYING CHAIN…"
    : verified
      ? "CHAIN VERIFIED · SHA-256"
      : "CHAIN BREAK DETECTED";
  const bannerTone = !chainReady
    ? { background: "var(--bg-2)", color: "var(--text-muted)" }
    : verified
      ? { background: "rgba(61, 155, 106, 0.16)", color: "#3d9b6a" }
      : { background: "rgba(196, 72, 72, 0.16)", color: "var(--danger)" };

  return (
    <div className="flex h-full flex-col animate-fade-rise" data-testid="audit-studio">
      <div
        className="flex flex-wrap items-center gap-3 border-b px-4 py-3"
        style={{ borderColor: "var(--border)" }}
      >
        <div className="min-w-0 flex-1">
          <div
            className="text-[10px] uppercase tracking-[0.16em]"
            style={{ color: "var(--text-faint)" }}
          >
            Audit Chain Explorer
          </div>
          <div className="mt-1 flex flex-wrap items-center gap-2">
            <span
              className="rounded-[3px] px-2 py-0.5 text-[11px] font-semibold"
              style={bannerTone}
              data-testid="audit-chain-banner"
            >
              {bannerLabel}
            </span>
            <span className="mono text-[11px]" data-testid="audit-genesis-pill">
              {shortHash(studio?.chain_verification.genesis_hash ?? "GENESIS")}
            </span>
            <span style={{ color: "var(--text-faint)" }}>→</span>
            <span className="mono text-[11px]" data-testid="audit-tip-pill">
              {shortHash(studio?.chain_verification.tip_hash ?? "")}
            </span>
            <MarkingPill marking={caseMarking} />
          </div>
          {chainReady && !verified && studio && (
            <div className="mt-1 text-[11px]" style={{ color: "var(--danger)" }} data-testid="audit-break-reason">
              Sequence {studio.chain_verification.first_broken_seq ?? "?"} ·{" "}
              {studio.chain_verification.failure_reason ?? "hash chain verification failed"}
            </div>
          )}
        </div>
        <div className="flex flex-wrap gap-2">
          <button
            type="button"
            className="rounded-[3px] border px-3 py-1.5 text-[11px]"
            style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
            disabled={!studio}
            onClick={() => {
              if (!studio) {
                return;
              }
              downloadAuditExport(
                auditExportFilename(caseId, "certificate"),
                formatAuditCertificateJson(studio),
                "application/json",
              );
            }}
            data-testid="audit-export-json"
          >
            JSON Certificate
          </button>
          <button
            type="button"
            className="rounded-[3px] border px-3 py-1.5 text-[11px]"
            style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
            disabled={!studio}
            onClick={() => {
              if (!studio) {
                return;
              }
              downloadAuditExport(
                auditExportFilename(caseId, "ledger"),
                formatAuditLedgerCsv(studio),
                "text/csv;charset=utf-8",
              );
            }}
            data-testid="audit-export-csv"
          >
            CSV Ledger
          </button>
          <button
            type="button"
            className="rounded-[3px] border px-3 py-1.5 text-[11px]"
            style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
            disabled={!studio}
            onClick={() => {
              if (!studio) {
                return;
              }
              downloadAuditExport(
                auditExportFilename(caseId, "report"),
                formatAuditMarkdownReport(studio),
                "text/markdown;charset=utf-8",
              );
            }}
            data-testid="audit-export-md"
          >
            Markdown Report
          </button>
        </div>
      </div>

      {error && (
        <div className="border-b px-4 py-2 text-[12px]" style={{ color: "var(--danger)", borderColor: "var(--border)" }}>
          {error}
        </div>
      )}

      <div className="grid grid-cols-2 gap-2 border-b px-4 py-3 md:grid-cols-4" style={{ borderColor: "var(--border)" }}>
        <TelemetryTile
          label="Filtered events"
          value={studio?.summary.filtered_count ?? 0}
          testId="audit-kpi-filtered"
        />
        <TelemetryTile
          label="Unique actors"
          value={studio?.summary.unique_actors ?? 0}
          testId="audit-kpi-actors"
        />
        <TelemetryTile
          label="Sensitive actions"
          value={studio?.summary.sensitive_event_count ?? 0}
          testId="audit-kpi-sensitive"
        />
        <TelemetryTile
          label="Verified events"
          value={`${studio?.chain_verification.verified_events ?? 0}/${studio?.chain_verification.total_events ?? 0}`}
          testId="audit-kpi-verified"
        />
      </div>

      <div className="grid gap-3 border-b px-4 py-3 md:grid-cols-3" style={{ borderColor: "var(--border)" }}>
        <div>
          <div className="text-[10px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
            Event kinds
          </div>
          <ul className="mt-2 space-y-1 text-[11px]" data-testid="audit-kind-counts">
            {kindCounts.map((row) => (
              <li key={row.key} className="flex justify-between gap-2">
                <span>{row.key}</span>
                <span className="mono">{row.count}</span>
              </li>
            ))}
          </ul>
        </div>
        <div>
          <div className="text-[10px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
            Actors
          </div>
          <ul className="mt-2 space-y-1 text-[11px]" data-testid="audit-actor-counts">
            {actorCounts.map((row) => (
              <li key={row.key} className="flex justify-between gap-2">
                <span>{row.key}</span>
                <span className="mono">{row.count}</span>
              </li>
            ))}
          </ul>
        </div>
        <div>
          <div className="text-[10px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
            Daily activity
          </div>
          {studio ? <ActivityChart view={studio} /> : null}
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-2 border-b px-4 py-2" style={{ borderColor: "var(--border)" }}>
        <select
          value={ui.eventKind}
          onChange={(event) => patch({ eventKind: event.target.value, selectedSeq: null })}
          className="rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px]"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
          data-testid="audit-filter-kind"
        >
          <option value="all">All kinds</option>
          {(studio?.available_kinds ?? []).map((kind) => (
            <option key={kind} value={kind}>
              {kind}
            </option>
          ))}
        </select>
        <select
          value={ui.actor}
          onChange={(event) => patch({ actor: event.target.value, selectedSeq: null })}
          className="rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px]"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
          data-testid="audit-filter-actor"
        >
          <option value="all">All actors</option>
          {(studio?.available_actors ?? []).map((actor) => (
            <option key={actor} value={actor}>
              {actor}
            </option>
          ))}
        </select>
        <input
          type="date"
          value={ui.from}
          onChange={(event) => patch({ from: event.target.value, selectedSeq: null })}
          className="rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px]"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
          data-testid="audit-filter-from"
        />
        <input
          type="date"
          value={ui.to}
          onChange={(event) => patch({ to: event.target.value, selectedSeq: null })}
          className="rounded-[3px] border bg-transparent px-2 py-1.5 text-[12px]"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
          data-testid="audit-filter-to"
        />
        <input
          value={ui.query}
          onChange={(event) => patch({ query: event.target.value, selectedSeq: null })}
          placeholder="Search summary, reason, actor, details…"
          className="min-w-[220px] flex-1 rounded-[3px] border bg-transparent px-3 py-1.5 text-[12px] outline-none"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
          data-testid="audit-filter-q"
        />
        {busy && (
          <span className="text-[11px]" style={{ color: "var(--text-faint)" }}>
            Loading…
          </span>
        )}
      </div>

      <div className="grid min-h-0 flex-1 md:grid-cols-[minmax(0,1.4fr)_minmax(280px,0.8fr)]">
        <div className="min-h-0 overflow-auto">
          <table className="w-full text-left text-[12px]" data-testid="audit-ledger">
            <thead>
              <tr style={{ color: "var(--text-faint)" }}>
                <th className="px-4 py-2 font-medium">Seq</th>
                <th className="px-2 py-2 font-medium">Kind</th>
                <th className="px-2 py-2 font-medium">Actor</th>
                <th className="px-2 py-2 font-medium">Summary</th>
                <th className="px-2 py-2 font-medium">Chain</th>
              </tr>
            </thead>
            <tbody>
              {(studio?.events ?? []).map((event) => (
                <tr
                  key={event.seq}
                  onClick={() => patch({ selectedSeq: event.seq })}
                  className="cursor-pointer border-t"
                  style={{
                    borderColor: "var(--border)",
                    background: selected?.seq === event.seq ? "var(--accent-soft)" : "transparent",
                  }}
                  data-testid={`audit-row-${event.seq}`}
                >
                  <td className="mono px-4 py-2">L-{event.seq}</td>
                  <td className="px-2 py-2">{event.event_kind}</td>
                  <td className="px-2 py-2">{event.actor}</td>
                  <td className="px-2 py-2">
                    {event.summary}
                    {event.redacted_target && (
                      <span className="ml-2 text-[10px] uppercase" style={{ color: "var(--text-faint)" }}>
                        TLP
                      </span>
                    )}
                  </td>
                  <td className="px-2 py-2" style={{ color: event.chain_ok ? "#3d9b6a" : "var(--danger)" }}>
                    {event.chain_ok ? "ok" : "break"}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        <aside
          className="min-h-0 overflow-auto border-l px-4 py-3"
          style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
          data-testid="audit-inspector"
        >
          {selected ? (
            <div className="space-y-3 text-[12px]">
              <div className="text-[10px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
                Forensic detail · L-{selected.seq}
              </div>
              <div>
                <span className="mono">{shortHash(selected.prev_hash, 16)}</span>
                <span className="mx-2" style={{ color: "var(--text-faint)" }}>
                  →
                </span>
                <span className="mono">{shortHash(selected.event_hash, 16)}</span>
              </div>
              <div>Actor: {selected.actor}</div>
              <div>Reason: {selected.reason || "—"}</div>
              <div>Target: {selected.target_id ?? "—"}</div>
              {selected.redacted_target && (
                <div data-testid="audit-redacted-indicator" style={{ color: "var(--text-muted)" }}>
                  TLP redaction applied to this event
                </div>
              )}
              <pre
                className="overflow-auto rounded-[3px] border p-2 mono text-[11px]"
                style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                data-testid="audit-details-json"
              >
                {prettyJson({
                  seq: selected.seq,
                  timestamp: selected.timestamp,
                  event_kind: selected.event_kind,
                  actor: selected.actor,
                  reason: selected.reason,
                  target_id: selected.target_id,
                  prev_hash: selected.prev_hash,
                  event_hash: selected.event_hash,
                  chain_ok: selected.chain_ok,
                  redacted_target: selected.redacted_target,
                  summary: selected.summary,
                  details: selected.details,
                })}
              </pre>
            </div>
          ) : (
            <div style={{ color: "var(--text-faint)" }}>Select a ledger row to inspect hashes and payload.</div>
          )}
        </aside>
      </div>
    </div>
  );
}
