import { useState } from "react";
import type { ApiClient } from "../api/client";
import type {
  AuditEntry,
  AuditVerifyReport,
  Entity,
  Finding,
  Investigation,
  Relationship,
} from "../api/types";
import { ProvenanceBadge } from "../components/ProvenanceBadge";
import { MarkingPill } from "../components/MarkingPill";
import { countByProvenance, formatHash, formatTimestamp } from "../lib/format";

type Props = {
  client: ApiClient;
  investigation: Investigation;
  entities: Entity[];
  relationships: Relationship[];
  sourcesCount: number;
  findings: Finding[];
  eventsCount: number;
  hypothesesCount: number;
  audit: AuditEntry[];
  verify: AuditVerifyReport | null;
  onVerified: (report: AuditVerifyReport) => void;
  onOpenOntology: () => void;
  onOpenAudit: () => void;
};

export function OverviewView({
  client,
  investigation,
  entities,
  relationships,
  sourcesCount,
  findings,
  eventsCount,
  hypothesesCount,
  audit,
  verify,
  onVerified,
  onOpenOntology,
  onOpenAudit,
}: Props) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const provenance = countByProvenance(entities);
  const totalProv = Math.max(
    provenance.COL + provenance.EXT + provenance.ANL + provenance.AI,
    1,
  );
  const recent = [...audit].sort((a, b) => b.seq - a.seq).slice(0, 8);

  async function runVerify() {
    setBusy(true);
    setError(null);
    try {
      const report = await client.verifyAudit(investigation.id);
      onVerified(report);
    } catch (err) {
      setError(err instanceof Error ? err.message : "verify failed");
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="scroll-thin h-full overflow-auto p-4 animate-fade-rise" data-testid="overview-view">
      <div className="mb-4 flex flex-wrap items-start justify-between gap-3">
        <div>
          <div className="text-[10px] uppercase tracking-[0.16em]" style={{ color: "var(--text-faint)" }}>
            Workspace Overview
          </div>
          <h1 className="mt-1 text-[22px] font-semibold tracking-tight">{investigation.name}</h1>
          <p className="mt-1 max-w-2xl text-[12px]" style={{ color: "var(--text-muted)" }}>
            {investigation.description || "No description."}
          </p>
        </div>
        <MarkingPill marking={investigation.marking} />
      </div>

      <div
        className="mb-4 flex items-center gap-3 rounded-[3px] border px-3 py-2"
        style={{
          borderColor: "rgba(166,99,33,0.45)",
          background: "rgba(166,99,33,0.08)",
        }}
      >
        <span className="text-[10px] font-semibold uppercase tracking-wider" style={{ color: "var(--marking)" }}>
          Classification
        </span>
        <MarkingPill marking={investigation.marking} />
        <span className="text-[11px]" style={{ color: "var(--text-muted)" }}>
          Marking ceiling for this case. Release exports honor the ceiling.
        </span>
      </div>

      <div className="mb-4 grid grid-cols-2 gap-2 md:grid-cols-3 xl:grid-cols-6">
        <Kpi label="Entities" value={entities.length} onClick={onOpenOntology} />
        <Kpi label="Relationships" value={relationships.length} onClick={onOpenOntology} />
        <Kpi label="Sources" value={sourcesCount} />
        <Kpi label="Findings" value={findings.length} />
        <Kpi label="Events" value={eventsCount} />
        <Kpi label="Hypotheses" value={hypothesesCount} />
      </div>

      <div className="mb-4 grid gap-3 lg:grid-cols-[1.4fr_1fr]">
        <section className="rounded-[3px] border p-3" style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}>
          <h2 className="mb-3 text-[10px] font-semibold uppercase tracking-[0.14em]" style={{ color: "var(--text-faint)" }}>
            Provenance Breakdown
          </h2>
          <div className="mb-2 flex h-2 overflow-hidden rounded-[2px]" style={{ background: "var(--bg-3)" }}>
            <BarShare color="var(--col)" share={provenance.COL / totalProv} />
            <BarShare color="var(--ext)" share={provenance.EXT / totalProv} />
            <BarShare color="var(--anl)" share={provenance.ANL / totalProv} />
            <BarShare color="var(--ai)" share={provenance.AI / totalProv} />
          </div>
          <div className="flex flex-wrap gap-3 text-[11px]">
            <ProvStat badge="COL" count={provenance.COL} />
            <ProvStat badge="EXT" count={provenance.EXT} />
            <ProvStat badge="ANL" count={provenance.ANL} />
            <ProvStat badge="AI" count={provenance.AI} />
          </div>
        </section>

        <section className="rounded-[3px] border p-3" style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}>
          <div className="mb-3 flex items-center justify-between gap-2">
            <h2 className="text-[10px] font-semibold uppercase tracking-[0.14em]" style={{ color: "var(--text-faint)" }}>
              SHA-256 Audit Chain
            </h2>
            <button
              type="button"
              onClick={() => void runVerify()}
              disabled={busy}
              className="rounded-[3px] border px-2 py-1 text-[11px]"
              style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
              data-testid="verify-audit"
            >
              {busy ? "Verifying…" : "Verify"}
            </button>
          </div>
          {error && (
            <div className="mb-2 text-[11px]" style={{ color: "var(--danger)" }}>
              {error}
            </div>
          )}
          <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-[11px]">
            <dt style={{ color: "var(--text-faint)" }}>Status</dt>
            <dd style={{ color: verify?.valid ? "var(--ok)" : "var(--danger)" }}>
              {verify ? (verify.valid ? "VALID" : "BROKEN") : "—"}
            </dd>
            <dt style={{ color: "var(--text-faint)" }}>Length</dt>
            <dd className="mono">{verify?.entry_count ?? audit.length}</dd>
            <dt style={{ color: "var(--text-faint)" }}>Head</dt>
            <dd className="mono break-all">{formatHash(verify?.head_hash, 24)}</dd>
          </dl>
          <button
            type="button"
            className="mt-3 text-[11px] underline-offset-2 hover:underline"
            style={{ color: "var(--accent)" }}
            onClick={onOpenAudit}
          >
            Open custody log →
          </button>
        </section>
      </div>

      <section className="rounded-[3px] border p-3" style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}>
        <h2 className="mb-3 text-[10px] font-semibold uppercase tracking-[0.14em]" style={{ color: "var(--text-faint)" }}>
          Recent Activity
        </h2>
        {recent.length === 0 ? (
          <div className="text-[11px]" style={{ color: "var(--text-faint)" }}>
            No audit events yet.
          </div>
        ) : (
          <ul className="divide-y" style={{ borderColor: "var(--border)" }}>
            {recent.map((entry) => (
              <li key={entry.id} className="flex items-start gap-3 py-2" style={{ borderColor: "var(--border)" }}>
                <span className="mono w-10 text-[10px]" style={{ color: "var(--text-faint)" }}>
                  A-{entry.seq}
                </span>
                <div className="min-w-0 flex-1">
                  <div className="truncate text-[12px]">{entry.summary}</div>
                  <div className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                    {formatTimestamp(entry.occurred_at)} · {entry.kind}
                  </div>
                </div>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}

function Kpi({
  label,
  value,
  onClick,
}: {
  label: string;
  value: number;
  onClick?: () => void;
}) {
  if (onClick) {
    return (
      <button
        type="button"
        onClick={onClick}
        className="rounded-[3px] border px-3 py-3 text-left"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      >
        <div className="text-[10px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
          {label}
        </div>
        <div className="mono mt-1 text-[22px] font-semibold tabular-nums">{value}</div>
      </button>
    );
  }
  return (
    <div
      className="rounded-[3px] border px-3 py-3 text-left"
      style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
    >
      <div className="text-[10px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
        {label}
      </div>
      <div className="mono mt-1 text-[22px] font-semibold tabular-nums">{value}</div>
    </div>
  );
}

function BarShare({ color, share }: { color: string; share: number }) {
  if (share <= 0) {
    return null;
  }
  return <div style={{ width: `${share * 100}%`, background: color }} />;
}

function ProvStat({ badge, count }: { badge: "COL" | "EXT" | "ANL" | "AI"; count: number }) {
  const map = { COL: "collected", EXT: "external", ANL: "analyst", AI: "agent" } as const;
  return (
    <span className="inline-flex items-center gap-1.5">
      <ProvenanceBadge provenance={map[badge]} />
      <span className="mono">{count}</span>
    </span>
  );
}
