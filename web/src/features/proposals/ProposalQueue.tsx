import { useCallback, useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import type { Proposal } from "../../api/types";
import {
  actionKind,
  actionPayloadLines,
  actionSummary,
  pendingCount,
  proposalActor,
  proposalProvenanceLabel,
} from "./proposalSummary";

type Props = {
  client: ApiClient;
  caseId: string;
  refreshToken?: number;
  onChanged?: () => void;
};

export function ProposalQueue({ client, caseId, refreshToken = 0, onChanged }: Props) {
  const [proposals, setProposals] = useState<Proposal[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);

  const reload = useCallback(async () => {
    setError(null);
    try {
      const listed = await client.listProposals(caseId);
      setProposals(listed);
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to load proposals");
    }
  }, [caseId, client]);

  useEffect(() => {
    void reload();
  }, [reload, refreshToken]);

  const pending = useMemo(
    () => proposals.filter((item) => item.status === "pending"),
    [proposals],
  );
  const decided = useMemo(
    () => proposals.filter((item) => item.status !== "pending"),
    [proposals],
  );

  async function approve(proposal: Proposal) {
    const ok = window.confirm(
      `Approve & apply ${actionKind(proposal.action)}?\n\n${actionSummary(proposal.action)}\n\nAI proposals never auto-apply.`,
    );
    if (!ok) {
      return;
    }
    setBusyId(proposal.id);
    setError(null);
    try {
      await client.approveProposal(caseId, proposal.id);
      await reload();
      onChanged?.();
    } catch (err) {
      setError(err instanceof Error ? err.message : "approve failed");
    } finally {
      setBusyId(null);
    }
  }

  async function reject(proposal: Proposal) {
    const ok = window.confirm(
      `Reject ${actionKind(proposal.action)} without applying?\n\n${actionSummary(proposal.action)}`,
    );
    if (!ok) {
      return;
    }
    setBusyId(proposal.id);
    setError(null);
    try {
      await client.rejectProposal(caseId, proposal.id);
      await reload();
      onChanged?.();
    } catch (err) {
      setError(err instanceof Error ? err.message : "reject failed");
    } finally {
      setBusyId(null);
    }
  }

  return (
    <div className="scroll-thin h-full overflow-auto p-4 animate-fade-rise" data-testid="proposal-queue">
      <div className="mb-3">
        <div className="text-[10px] uppercase tracking-[0.16em]" style={{ color: "var(--text-faint)" }}>
          Proposal Review Queue
        </div>
        <h1 className="mt-1 text-[20px] font-semibold tracking-tight">Human-in-the-loop Actions</h1>
        <p className="mt-1 max-w-2xl text-[12px]" style={{ color: "var(--text-muted)" }}>
          Pending AI/analytical proposals wait here. Approve applies with agent provenance; Reject
          records the decision without writeback.
        </p>
      </div>

      {error && (
        <div className="mb-3 text-[12px]" style={{ color: "var(--danger)" }} data-testid="proposal-error">
          {error}
        </div>
      )}

      <div className="mb-3 text-[12px]" style={{ color: "var(--text-muted)" }} data-testid="proposal-pending-count">
        {pendingCount(proposals)} pending
      </div>

      <section className="space-y-2">
        {pending.length === 0 && (
          <div className="text-[12px]" style={{ color: "var(--text-faint)" }}>
            No pending proposals.
          </div>
        )}
        {pending.map((proposal) => (
          <article
            key={proposal.id}
            className="rounded-[3px] border px-3 py-2"
            style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
            data-testid={`proposal-${proposal.id}`}
          >
            <div className="flex flex-wrap items-center gap-2">
              <span className="mono text-[11px] font-semibold">{actionKind(proposal.action)}</span>
              <span
                className="rounded-[2px] border px-1.5 py-0.5 text-[10px] mono"
                style={{ borderColor: "var(--border)", color: "var(--ai)" }}
              >
                {proposalProvenanceLabel(proposal)}
              </span>
              <span className="text-[10px]" style={{ color: "var(--text-faint)" }}>
                actor {proposalActor(proposal)}
              </span>
            </div>
            <div className="mt-1 text-[12px]">{actionSummary(proposal.action)}</div>
            <pre
              className="mt-2 max-h-40 overflow-auto rounded-[2px] border p-2 text-[10px] mono"
              style={{ borderColor: "var(--border)", background: "var(--bg-2)", color: "var(--text-muted)" }}
              data-testid={`proposal-payload-${proposal.id}`}
            >
              {actionPayloadLines(proposal.action).join("\n")}
            </pre>
            <div className="mt-2 flex flex-wrap gap-2">
              <button
                type="button"
                className="rounded-[3px] border px-2 py-1 text-[11px]"
                style={{ borderColor: "rgba(35,133,81,0.55)", color: "var(--ok)" }}
                disabled={busyId === proposal.id}
                onClick={() => void approve(proposal)}
                data-testid={`approve-${proposal.id}`}
              >
                Approve & Apply
              </button>
              <button
                type="button"
                className="rounded-[3px] border px-2 py-1 text-[11px]"
                style={{ borderColor: "rgba(205,66,70,0.55)", color: "var(--danger)" }}
                disabled={busyId === proposal.id}
                onClick={() => void reject(proposal)}
                data-testid={`reject-${proposal.id}`}
              >
                Reject
              </button>
            </div>
          </article>
        ))}
      </section>

      {decided.length > 0 && (
        <section className="mt-6">
          <h2 className="mb-2 text-[11px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
            Decided
          </h2>
          <ul className="space-y-1">
            {decided.map((proposal) => (
              <li
                key={proposal.id}
                className="rounded-[3px] border px-2 py-1.5 text-[11px]"
                style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
              >
                <span className="mono">{proposal.status}</span>
                {" · "}
                {actionSummary(proposal.action)}
              </li>
            ))}
          </ul>
        </section>
      )}
    </div>
  );
}
