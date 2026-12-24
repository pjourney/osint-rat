import { useMemo, useState } from "react";
import type { AuditEntry, AuditVerifyReport } from "../api/types";
import { formatHash, formatTimestamp } from "../lib/format";

type Props = {
  entries: AuditEntry[];
  verify: AuditVerifyReport | null;
  onVerify: () => Promise<void>;
};

export function AuditView({ entries, verify, onVerify }: Props) {
  const [query, setQuery] = useState("");
  const [kind, setKind] = useState("all");
  const [busy, setBusy] = useState(false);
  const [selectedId, setSelectedId] = useState<string | null>(null);

  const kinds = useMemo(() => {
    const set = new Set(entries.map((entry) => entry.kind));
    return ["all", ...[...set].sort()];
  }, [entries]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return [...entries]
      .sort((a, b) => b.seq - a.seq)
      .filter((entry) => {
        if (kind !== "all" && entry.kind !== kind) {
          return false;
        }
        if (!q) {
          return true;
        }
        return (
          entry.summary.toLowerCase().includes(q) ||
          entry.kind.toLowerCase().includes(q) ||
          entry.actor.toLowerCase().includes(q) ||
          entry.hash.toLowerCase().includes(q)
        );
      });
  }, [entries, kind, query]);

  const selected = entries.find((entry) => entry.id === selectedId) ?? filtered[0] ?? null;

  return (
    <div className="flex h-full flex-col animate-fade-rise" data-testid="audit-view">
      <div className="flex flex-wrap items-center gap-3 border-b px-4 py-3" style={{ borderColor: "var(--border)" }}>
        <div className="min-w-0 flex-1">
          <div className="text-[10px] uppercase tracking-[0.16em]" style={{ color: "var(--text-faint)" }}>
            Audit & Custody Log
          </div>
          <div className="mt-1 flex flex-wrap items-center gap-2">
            <IntegrityBadge verify={verify} />
            <span className="mono text-[11px]" style={{ color: "var(--text-muted)" }}>
              {verify?.entry_count ?? entries.length} entries
            </span>
          </div>
        </div>
        <button
          type="button"
          disabled={busy}
          onClick={() => {
            setBusy(true);
            void onVerify().finally(() => setBusy(false));
          }}
          className="rounded-[3px] border px-3 py-1.5 text-[11px]"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
        >
          {busy ? "Verifying…" : "Verify chain"}
        </button>
      </div>

      <div className="flex flex-wrap items-center gap-2 border-b px-4 py-2" style={{ borderColor: "var(--border)" }}>
        <input
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          placeholder="Filter by summary, actor, kind, hash…"
          className="min-w-[220px] flex-1 rounded-[3px] border bg-transparent px-3 py-1.5 text-[12px] outline-none"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
          data-testid="audit-search"
        />
        <select
          value={kind}
          onChange={(event) => setKind(event.target.value)}
          className="rounded-[3px] border bg-transparent px-2 py-1.5 text-[11px] outline-none"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
        >
          {kinds.map((option) => (
            <option key={option} value={option}>
              {option}
            </option>
          ))}
        </select>
      </div>

      <div className="grid min-h-0 flex-1 lg:grid-cols-[1.4fr_1fr]">
        <div className="scroll-thin overflow-auto border-r" style={{ borderColor: "var(--border)" }}>
          <table className="w-full text-left text-[12px]" data-testid="audit-table">
            <thead className="sticky top-0" style={{ background: "var(--bg-1)" }}>
              <tr style={{ color: "var(--text-faint)" }}>
                <th className="px-3 py-2 font-medium">Seq</th>
                <th className="px-3 py-2 font-medium">Kind</th>
                <th className="px-3 py-2 font-medium">Summary</th>
                <th className="px-3 py-2 font-medium">When</th>
                <th className="px-3 py-2 font-medium">Hash</th>
              </tr>
            </thead>
            <tbody>
              {filtered.map((entry) => {
                const active = selected?.id === entry.id;
                return (
                  <tr
                    key={entry.id}
                    className="cursor-pointer border-t"
                    style={{
                      borderColor: "var(--border)",
                      background: active ? "var(--accent-soft)" : "transparent",
                    }}
                    onClick={() => setSelectedId(entry.id)}
                  >
                    <td className="mono px-3 py-2 text-[11px]">A-{entry.seq}</td>
                    <td className="mono px-3 py-2 text-[11px]" style={{ color: "var(--text-muted)" }}>
                      {entry.kind}
                    </td>
                    <td className="px-3 py-2">{entry.summary}</td>
                    <td className="mono px-3 py-2 text-[10px]" style={{ color: "var(--text-faint)" }}>
                      {formatTimestamp(entry.occurred_at)}
                    </td>
                    <td className="mono px-3 py-2 text-[10px]" style={{ color: "var(--text-faint)" }}>
                      {formatHash(entry.hash, 10)}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>

        <div className="scroll-thin overflow-auto p-4" style={{ background: "var(--bg-1)" }}>
          {selected ? (
            <div data-testid="audit-detail">
              <div className="text-[10px] uppercase tracking-[0.14em]" style={{ color: "var(--text-faint)" }}>
                Sequence Inspection
              </div>
              <h2 className="mt-1 text-[14px] font-semibold">{selected.summary}</h2>
              <dl className="mt-3 grid grid-cols-[auto_1fr] gap-x-3 gap-y-2 text-[11px]">
                <dt style={{ color: "var(--text-faint)" }}>Seq</dt>
                <dd className="mono">{selected.seq}</dd>
                <dt style={{ color: "var(--text-faint)" }}>Kind</dt>
                <dd className="mono">{selected.kind}</dd>
                <dt style={{ color: "var(--text-faint)" }}>Actor</dt>
                <dd className="mono">{selected.actor}</dd>
                <dt style={{ color: "var(--text-faint)" }}>Machine</dt>
                <dd className="mono">{selected.machine}</dd>
                <dt style={{ color: "var(--text-faint)" }}>Occurred</dt>
                <dd className="mono">{formatTimestamp(selected.occurred_at)}</dd>
                <dt style={{ color: "var(--text-faint)" }}>Prev</dt>
                <dd className="mono break-all">{selected.prev_hash || "—"}</dd>
                <dt style={{ color: "var(--text-faint)" }}>Hash</dt>
                <dd className="mono break-all">{selected.hash || "—"}</dd>
              </dl>
            </div>
          ) : (
            <div className="text-[11px]" style={{ color: "var(--text-faint)" }}>
              No audit entries.
            </div>
          )}
        </div>
      </div>
    </div>
  );
}

function IntegrityBadge({ verify }: { verify: AuditVerifyReport | null }) {
  if (!verify) {
    return (
      <span
        className="rounded-[3px] border px-2 py-0.5 text-[10px] uppercase tracking-wider"
        style={{ borderColor: "var(--border)", color: "var(--text-faint)" }}
      >
        unchecked
      </span>
    );
  }
  return (
    <span
      className="rounded-[3px] border px-2 py-0.5 text-[10px] uppercase tracking-wider"
      style={{
        borderColor: verify.valid ? "rgba(35,133,81,0.45)" : "rgba(205,66,70,0.45)",
        color: verify.valid ? "var(--ok)" : "var(--danger)",
        background: verify.valid ? "rgba(35,133,81,0.08)" : "rgba(205,66,70,0.08)",
      }}
      data-testid="audit-integrity"
    >
      {verify.valid ? "chain intact" : "chain broken"}
    </span>
  );
}
