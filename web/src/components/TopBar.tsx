import { CheckCircle2, Command, Inbox, Link2, Loader2, Plus, ShieldAlert } from "lucide-react";
import type { AuditVerifyReport, InvestigationSummary } from "../api/types";
import { MarkingPill } from "./MarkingPill";

type Props = {
  cases: InvestigationSummary[];
  activeCaseId: string | null;
  onCaseChange: (id: string) => void;
  audit: AuditVerifyReport | null;
  apiOk: boolean | null;
  onOpenPalette: () => void;
  pendingProposalCount?: number;
  onOpenProposals?: () => void;
  onNewCase?: () => void;
  onAddEntity?: () => void;
  onAddFinding?: () => void;
  /** Subtle pending g-chord indicator (e.g. `g …`). */
  pendingChord?: string | null;
  onOpenShortcutHelp?: () => void;
};

export function TopBar({
  cases,
  activeCaseId,
  onCaseChange,
  audit,
  apiOk,
  onOpenPalette,
  pendingProposalCount = 0,
  onOpenProposals,
  onNewCase,
  onAddEntity,
  onAddFinding,
  pendingChord = null,
  onOpenShortcutHelp,
}: Props) {
  const active = cases.find((item) => item.investigation.id === activeCaseId);
  return (
    <header
      className="flex items-center gap-3 border-b px-3"
      style={{
        height: "var(--topbar-height)",
        background: "rgba(17, 22, 29, 0.92)",
        borderColor: "var(--border)",
        backdropFilter: "blur(8px)",
      }}
    >
      <label className="flex min-w-0 items-center gap-2">
        <span className="text-[10px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
          Case
        </span>
        <select
          className="max-w-[240px] rounded-[3px] border bg-transparent px-2 py-1 text-[12px] outline-none"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
          value={activeCaseId ?? ""}
          onChange={(event) => onCaseChange(event.target.value)}
          data-testid="case-switcher"
        >
          {cases.length === 0 && <option value="">No cases</option>}
          {cases.map((item) => (
            <option key={item.investigation.id} value={item.investigation.id}>
              {item.investigation.name}
            </option>
          ))}
        </select>
      </label>
      {onNewCase && (
        <button
          type="button"
          onClick={onNewCase}
          className="inline-flex items-center gap-1 rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
          data-testid="new-case-button"
          title="Create case"
        >
          <Plus size={12} />
          New Case
        </button>
      )}

      {active && <MarkingPill marking={active.investigation.marking} />}

      <div className="ml-auto flex items-center gap-2">
        {pendingChord && (
          <div
            className="mono inline-flex items-center rounded-[3px] border px-2 py-1 text-[11px]"
            style={{
              borderColor: "var(--accent)",
              color: "var(--accent)",
              background: "var(--accent-soft)",
            }}
            data-testid="pending-chord"
            title="Chord mode — press the second key, or Esc to cancel"
          >
            {pendingChord}
          </div>
        )}
        {onOpenShortcutHelp && (
          <button
            type="button"
            onClick={onOpenShortcutHelp}
            className="inline-flex items-center rounded-[3px] border px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
            title="Keyboard shortcuts (?)"
            data-testid="open-shortcut-help"
          >
            ?
          </button>
        )}
        {onAddEntity && (
          <button
            type="button"
            onClick={onAddEntity}
            className="inline-flex items-center gap-1 rounded-[3px] border px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
            data-testid="add-entity-button"
          >
            <Plus size={12} />
            Entity
          </button>
        )}
        {onAddFinding && (
          <button
            type="button"
            onClick={onAddFinding}
            className="inline-flex items-center gap-1 rounded-[3px] border px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
            data-testid="add-finding-button"
          >
            <Plus size={12} />
            Finding
          </button>
        )}
        {onOpenProposals && (
          <button
            type="button"
            onClick={onOpenProposals}
            className="inline-flex items-center gap-1.5 rounded-[3px] border px-2 py-1 text-[11px]"
            style={{
              borderColor: pendingProposalCount > 0 ? "var(--accent)" : "var(--border)",
              color: pendingProposalCount > 0 ? "var(--accent)" : "var(--text-muted)",
              background: pendingProposalCount > 0 ? "var(--accent-soft)" : "transparent",
            }}
            data-testid="proposal-badge"
            title="Proposal review queue"
          >
            <Inbox size={12} />
            <span>{pendingProposalCount}</span>
          </button>
        )}
        <AuditChip audit={audit} />
        <button
          type="button"
          onClick={onOpenPalette}
          className="inline-flex items-center gap-1.5 rounded-[3px] border px-2 py-1 text-[11px] transition-colors hover:border-[var(--border-strong)]"
          style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
          title="Command palette (Ctrl/Cmd+K)"
          data-testid="open-palette"
        >
          <Command size={12} />
          <span className="mono">Ctrl+K</span>
        </button>
        <div
          className="inline-flex items-center gap-1.5 rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
          data-testid="api-status"
        >
          {apiOk === null ? (
            <Loader2 size={12} className="animate-spin" />
          ) : apiOk ? (
            <Link2 size={12} style={{ color: "var(--ok)" }} />
          ) : (
            <ShieldAlert size={12} style={{ color: "var(--danger)" }} />
          )}
          <span>{apiOk === null ? "Connecting" : apiOk ? "API live" : "API down"}</span>
        </div>
      </div>
    </header>
  );
}

function AuditChip({ audit }: { audit: AuditVerifyReport | null }) {
  if (!audit) {
    return (
      <div
        className="inline-flex items-center gap-1.5 rounded-[3px] border px-2 py-1 text-[11px]"
        style={{ borderColor: "var(--border)", color: "var(--text-faint)" }}
      >
        <Loader2 size={12} className="animate-spin" />
        Audit
      </div>
    );
  }
  const ok = audit.valid;
  return (
    <div
      className="inline-flex items-center gap-1.5 rounded-[3px] border px-2 py-1 text-[11px]"
      style={{
        borderColor: ok ? "rgba(35,133,81,0.45)" : "rgba(205,66,70,0.45)",
        color: ok ? "var(--ok)" : "var(--danger)",
        background: ok ? "rgba(35,133,81,0.08)" : "rgba(205,66,70,0.08)",
      }}
      title={audit.head_hash ?? undefined}
      data-testid="audit-chip"
    >
      <CheckCircle2 size={12} />
      <span className="mono">
        chain {audit.entry_count}
        {ok ? " · ok" : " · broken"}
      </span>
    </div>
  );
}
