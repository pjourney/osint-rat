import { useCallback, useEffect, useState } from "react";
import type { ApiClient } from "../../api/client";
import type { Entity, Marking, PivotReport } from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import { GraphAnalyticsStudio } from "../analytics";
import {
  BridgeMatrixPanel,
  type BridgeJumpTarget,
} from "../pivot/BridgeMatrixPanel";
import { PatternOfLifeStudio } from "../pol";
import { LinkPredictionStudio } from "../predictions";

type Props = {
  client: ApiClient;
  caseId: string;
  entities: Entity[];
  caseMarking?: Marking;
  onSelectEntity: (entityId: string) => void;
  onJumpToEntity?: (target: BridgeJumpTarget) => void;
  onOpenInGraph?: (entityId: string) => void;
  onHighlightInGraph?: (entityIds: string[]) => void;
  onOpenHypotheses?: () => void;
};

type IntelTab = "pattern" | "cooccur" | "predict" | "structure" | "pivot" | "matrix";

const MARKING_OPTIONS: Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];

export function IntelWorkbench({
  client,
  caseId,
  entities,
  caseMarking = "tlp:clear",
  onSelectEntity,
  onJumpToEntity,
  onOpenInGraph,
  onHighlightInGraph,
  onOpenHypotheses,
}: Props) {
  const [tab, setTab] = useState<IntelTab>("pattern");
  const [pivot, setPivot] = useState<PivotReport | null>(null);
  const [ceiling, setCeiling] = useState<Marking>(
    caseMarking === "unmarked" ? "tlp:clear" : caseMarking,
  );
  const [kindFilter, setKindFilter] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const handleJump = useCallback(
    (target: BridgeJumpTarget) => {
      if (onJumpToEntity) {
        onJumpToEntity(target);
        return;
      }
      if (target.investigationId === caseId) {
        onSelectEntity(target.entityId);
      }
    },
    [caseId, onJumpToEntity, onSelectEntity],
  );

  const loadPivot = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const report = await client.pivotOverlaps({
        caseId,
        kind: kindFilter || undefined,
        maxMarking: ceiling,
        minCases: 2,
        limit: 50,
      });
      setPivot(report);
    } catch (err) {
      setError(err instanceof Error ? err.message : "pivot failed");
    } finally {
      setBusy(false);
    }
  }, [caseId, ceiling, client, kindFilter]);

  useEffect(() => {
    if (tab === "pivot") {
      void loadPivot();
    }
  }, [loadPivot, tab]);

  const showPolStudio = tab === "pattern" || tab === "cooccur";

  return (
    <div className="flex h-full min-h-0 flex-col animate-fade-rise" data-testid="intel-workbench">
      <header
        className="flex flex-wrap items-end justify-between gap-3 border-b px-4 py-3"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      >
        <div>
          <div className="text-[10px] uppercase tracking-[0.14em]" style={{ color: "var(--text-faint)" }}>
            Analytical leads only
          </div>
          <h1 className="text-[15px] font-semibold tracking-tight">
            Pattern-of-Life, Structure & Cross-Case Pivot
          </h1>
          <p className="mt-0.5 text-[11px]" style={{ color: "var(--text-muted)" }}>
            Cadence, structural analytics, missing-edge leads, and marking-ceiling pivot — never
            auto-links.
          </p>
        </div>
        <div className="flex flex-wrap gap-1" data-testid="intel-tabs">
          {(
            [
              ["pattern", "Pattern-of-Life"],
              ["cooccur", "Co-Occurrence"],
              ["predict", "Link Discovery"],
              ["structure", "Network Analytics"],
              ["pivot", "Cross-Case Pivot"],
              ["matrix", "Bridge Matrix"],
            ] as Array<[IntelTab, string]>
          ).map(([id, label]) => (
            <button
              key={id}
              type="button"
              className="rounded-[3px] border px-3 py-1.5 text-[11px]"
              style={{
                borderColor: tab === id ? "var(--accent)" : "var(--border)",
                background: tab === id ? "var(--accent-soft)" : "transparent",
              }}
              onClick={() => setTab(id)}
              data-testid={`intel-tab-${id}`}
            >
              {label}
            </button>
          ))}
        </div>
      </header>

      {error && (
        <div className="border-b px-4 py-2 text-[12px]" style={{ borderColor: "var(--border)", color: "var(--danger)" }}>
          {error}
        </div>
      )}

      <div className="min-h-0 flex-1 overflow-auto scroll-thin p-4">
        {showPolStudio && (
          <section
            data-testid={tab === "pattern" ? "intel-pattern-pane" : "intel-cooccur-pane"}
          >
            <PatternOfLifeStudio
              client={client}
              caseId={caseId}
              entities={entities}
              onSelectEntity={onSelectEntity}
              onOpenInGraph={onOpenInGraph}
            />
          </section>
        )}

        {tab === "predict" && (
          <section data-testid="intel-predict-pane">
            <LinkPredictionStudio
              client={client}
              caseId={caseId}
              entities={entities}
              caseMarking={caseMarking}
              onSelectEntity={onSelectEntity}
              onHighlightInGraph={onHighlightInGraph}
              onOpenHypotheses={onOpenHypotheses}
            />
          </section>
        )}

        {tab === "structure" && (
          <section data-testid="intel-structure-pane">
            <GraphAnalyticsStudio
              client={client}
              caseId={caseId}
              entities={entities}
              caseMarking={caseMarking}
              onSelectEntity={onSelectEntity}
              onOpenInGraph={onOpenInGraph}
              onHighlightInGraph={onHighlightInGraph}
            />
          </section>
        )}

        {tab === "pivot" && (
          <section data-testid="intel-pivot-pane">
            <div className="mb-3 flex flex-wrap items-center gap-2">
              <label className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                Marking ceiling
              </label>
              <select
                value={ceiling}
                onChange={(event) => setCeiling(event.target.value as Marking)}
                className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--border)" }}
                data-testid="pivot-ceiling"
              >
                {MARKING_OPTIONS.map((marking) => (
                  <option key={marking} value={marking}>
                    {marking.toUpperCase()}
                  </option>
                ))}
              </select>
              <label className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                Kind
              </label>
              <input
                value={kindFilter}
                onChange={(event) => setKindFilter(event.target.value)}
                placeholder="domain, ip, …"
                className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--border)", width: 140 }}
                data-testid="pivot-kind"
              />
              <button
                type="button"
                className="rounded-[3px] border px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--border)" }}
                onClick={() => void loadPivot()}
                disabled={busy}
                data-testid="pivot-refresh"
              >
                Refresh
              </button>
              <MarkingPill marking={ceiling} />
            </div>
            <p className="mb-3 text-[11px]" style={{ color: "var(--text-muted)" }}>
              Above-ceiling cases never appear. Shared keys: {pivot?.shared_keys ?? 0}
            </p>
            <div className="space-y-2" data-testid="pivot-clusters">
              {(pivot?.clusters ?? []).length === 0 && (
                <div className="text-[12px]" style={{ color: "var(--text-muted)" }}>
                  {busy ? "Loading…" : "No cross-case overlaps under this ceiling."}
                </div>
              )}
              {(pivot?.clusters ?? []).map((cluster) => (
                <article
                  key={`${cluster.kind}:${cluster.normalized_value}`}
                  className="rounded-[3px] border px-3 py-3"
                  style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
                  data-testid={`pivot-cluster-${cluster.normalized_value}`}
                >
                  <div className="flex flex-wrap items-baseline justify-between gap-2">
                    <div>
                      <span className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                        {cluster.kind}
                      </span>
                      <div className="text-[13px] font-medium">{cluster.normalized_value}</div>
                    </div>
                    <div className="mono text-[11px]" style={{ color: "var(--text-muted)" }}>
                      cases={cluster.case_count}
                    </div>
                  </div>
                  <ul className="mt-2 space-y-1">
                    {cluster.occurrences.map((occurrence) => {
                      const isLocal = occurrence.investigation_id === caseId;
                      return (
                        <li
                          key={`${occurrence.investigation_id}:${occurrence.entity_id}`}
                          className="flex flex-wrap items-center gap-2 text-[11px]"
                        >
                          <span className="mono" style={{ color: "var(--text-faint)" }}>
                            {occurrence.investigation_name}
                          </span>
                          <span>
                            E-{occurrence.entity_seq} · {occurrence.entity_label || occurrence.entity_value}
                          </span>
                          {isLocal && (
                            <button
                              type="button"
                              className="hover:underline"
                              style={{ color: "var(--accent)" }}
                              onClick={() => onSelectEntity(occurrence.entity_id)}
                              data-testid={`pivot-local-${occurrence.entity_id}`}
                            >
                              Inspect local
                            </button>
                          )}
                        </li>
                      );
                    })}
                  </ul>
                </article>
              ))}
            </div>
          </section>
        )}

        {tab === "matrix" && (
          <BridgeMatrixPanel
            client={client}
            initialCeiling={caseMarking === "unmarked" ? "all" : caseMarking}
            onJumpToEntity={handleJump}
          />
        )}
      </div>
    </div>
  );
}
