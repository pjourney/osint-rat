import { useCallback, useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import type {
  CoOccurrenceReport,
  Entity,
  Marking,
  PatternOfLifeReport,
  PivotReport,
} from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import { formatTimestamp } from "../../lib/format";
import {
  BridgeMatrixPanel,
  type BridgeJumpTarget,
} from "../pivot/BridgeMatrixPanel";
import { ActivityHeatmap } from "./Heatmap";

type Props = {
  client: ApiClient;
  caseId: string;
  entities: Entity[];
  caseMarking?: Marking;
  onSelectEntity: (entityId: string) => void;
  onJumpToEntity?: (target: BridgeJumpTarget) => void;
};

type IntelTab = "pattern" | "cooccur" | "pivot" | "matrix";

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
}: Props) {
  const [tab, setTab] = useState<IntelTab>("pattern");
  const [entityFilter, setEntityFilter] = useState("");
  const [pol, setPol] = useState<PatternOfLifeReport | null>(null);
  const [cooccur, setCooccur] = useState<CoOccurrenceReport | null>(null);
  const [pivot, setPivot] = useState<PivotReport | null>(null);
  const [ceiling, setCeiling] = useState<Marking>(caseMarking === "unmarked" ? "tlp:clear" : caseMarking);
  const [kindFilter, setKindFilter] = useState("");
  const [hover, setHover] = useState<string | null>(null);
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

  const entityById = useMemo(() => {
    const map = new Map<string, Entity>();
    for (const entity of entities) {
      map.set(entity.id, entity);
    }
    return map;
  }, [entities]);

  const entityLabel = useCallback(
    (id: string) => {
      const entity = entityById.get(id);
      if (!entity) {
        return id.slice(0, 8);
      }
      return entity.label?.trim() || entity.value;
    },
    [entityById],
  );

  const loadPattern = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const report = await client.patternOfLife(caseId, {
        entityId: entityFilter || undefined,
      });
      setPol(report);
    } catch (err) {
      setError(err instanceof Error ? err.message : "pattern-of-life failed");
    } finally {
      setBusy(false);
    }
  }, [caseId, client, entityFilter]);

  const loadCooccur = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const report = await client.coOccurrence(caseId, { limit: 25 });
      setCooccur(report);
    } catch (err) {
      setError(err instanceof Error ? err.message : "co-occurrence failed");
    } finally {
      setBusy(false);
    }
  }, [caseId, client]);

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
    if (tab === "pattern") {
      void loadPattern();
    } else if (tab === "cooccur") {
      void loadCooccur();
    } else if (tab === "pivot") {
      void loadPivot();
    }
  }, [loadCooccur, loadPattern, loadPivot, tab]);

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
          <h1 className="text-[15px] font-semibold tracking-tight">Pattern-of-Life & Cross-Case Pivot</h1>
          <p className="mt-0.5 text-[11px]" style={{ color: "var(--text-muted)" }}>
            Cadence, dormancy, co-occurrence, and marking-ceiling pivot — never auto-links.
          </p>
        </div>
        <div className="flex gap-1" data-testid="intel-tabs">
          {(
            [
              ["pattern", "Pattern-of-Life"],
              ["cooccur", "Co-Occurrence"],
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
        {tab === "pattern" && (
          <section data-testid="intel-pattern-pane">
            <div className="mb-3 flex flex-wrap items-center gap-2">
              <label className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                Entity filter
              </label>
              <select
                value={entityFilter}
                onChange={(event) => setEntityFilter(event.target.value)}
                className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--border)", minWidth: 220 }}
                data-testid="pol-entity-filter"
              >
                <option value="">All entities</option>
                {entities.map((entity) => (
                  <option key={entity.id} value={entity.id}>
                    E-{entity.seq} · {entity.label || entity.value}
                  </option>
                ))}
              </select>
              <button
                type="button"
                className="rounded-[3px] border px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--border)" }}
                onClick={() => void loadPattern()}
                disabled={busy}
              >
                Refresh
              </button>
              {hover && (
                <span className="mono text-[11px]" style={{ color: "var(--text-muted)" }} data-testid="pol-hover">
                  {hover}
                </span>
              )}
            </div>

            {pol && (
              <>
                <div
                  className="rounded-[3px] border p-3"
                  style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
                >
                  <ActivityHeatmap
                    hourOfWeek={pol.hour_of_week}
                    onHover={(day, hour, count) =>
                      setHover(`Day ${day} · ${String(hour).padStart(2, "0")}:00 UTC · ${count}`)
                    }
                  />
                  <div className="mt-2 flex flex-wrap gap-3 text-[11px]" style={{ color: "var(--text-muted)" }}>
                    <span>Observations: {pol.observation_count}</span>
                    <span>Entropy: {pol.cadence_entropy_bits.toFixed(2)} bits</span>
                    {pol.active_span && (
                      <span>
                        Span: {formatTimestamp(pol.active_span.first)} → {formatTimestamp(pol.active_span.last)}
                      </span>
                    )}
                  </div>
                </div>

                <div className="mt-4 grid gap-4 lg:grid-cols-2">
                  <div>
                    <h2 className="mb-2 text-[11px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
                      Bursts
                    </h2>
                    <ul className="space-y-2" data-testid="pol-bursts">
                      {pol.bursts.length === 0 && (
                        <li className="text-[12px]" style={{ color: "var(--text-muted)" }}>
                          No bursts detected.
                        </li>
                      )}
                      {pol.bursts.map((burst) => (
                        <li
                          key={`${burst.bucket_start}-${burst.bucket_end}`}
                          className="rounded-[3px] border px-3 py-2"
                          style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
                        >
                          <div className="text-[12px] font-medium">
                            {formatTimestamp(burst.bucket_start)} → {formatTimestamp(burst.bucket_end)}
                          </div>
                          <div className="mono mt-1 text-[10px]" style={{ color: "var(--text-muted)" }}>
                            count={burst.count} · z={burst.z_score.toFixed(2)} · baseline=
                            {burst.baseline_mean.toFixed(2)}
                          </div>
                          <div className="mt-1 flex flex-wrap gap-1">
                            {burst.entity_ids.slice(0, 6).map((id) => (
                              <button
                                key={id}
                                type="button"
                                className="text-[10px] hover:underline"
                                style={{ color: "var(--accent)" }}
                                onClick={() => onSelectEntity(id)}
                              >
                                {entityLabel(id)}
                              </button>
                            ))}
                          </div>
                        </li>
                      ))}
                    </ul>
                  </div>
                  <div>
                    <h2 className="mb-2 text-[11px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
                      Dormancy gaps
                    </h2>
                    <ul className="space-y-2" data-testid="pol-gaps">
                      {pol.quiet_gaps.length === 0 && (
                        <li className="text-[12px]" style={{ color: "var(--text-muted)" }}>
                          No dormancy gaps detected.
                        </li>
                      )}
                      {pol.quiet_gaps.map((gap) => (
                        <li
                          key={`${gap.start}-${gap.end}`}
                          className="rounded-[3px] border px-3 py-2"
                          style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
                        >
                          <div className="text-[12px] font-medium">
                            {formatTimestamp(gap.start)} → {formatTimestamp(gap.end)}
                          </div>
                          <div className="mono mt-1 text-[10px]" style={{ color: "var(--text-muted)" }}>
                            duration={gap.duration_secs}s
                          </div>
                        </li>
                      ))}
                    </ul>
                  </div>
                </div>
              </>
            )}
          </section>
        )}

        {tab === "cooccur" && (
          <section data-testid="intel-cooccur-pane">
            <p className="mb-3 text-[11px]" style={{ color: "var(--text-muted)" }}>
              Temporal co-occurrence leads only — never auto-link, never identity merge.
            </p>
            <div className="grid gap-2" data-testid="cooccur-leads">
              {(cooccur?.pairs ?? []).length === 0 && (
                <div className="text-[12px]" style={{ color: "var(--text-muted)" }}>
                  {busy ? "Loading…" : "No co-occurrence pairs above threshold."}
                </div>
              )}
              {(cooccur?.pairs ?? []).map((pair) => (
                <article
                  key={`${pair.entity_a}:${pair.entity_b}`}
                  className="rounded-[3px] border px-3 py-3"
                  style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
                  data-testid={`cooccur-pair-${pair.entity_a}-${pair.entity_b}`}
                >
                  <div className="flex flex-wrap items-baseline justify-between gap-2">
                    <div className="text-[13px] font-medium">
                      <button
                        type="button"
                        className="hover:underline"
                        onClick={() => onSelectEntity(pair.entity_a)}
                      >
                        {entityLabel(pair.entity_a)}
                      </button>
                      <span style={{ color: "var(--text-faint)" }}> × </span>
                      <button
                        type="button"
                        className="hover:underline"
                        onClick={() => onSelectEntity(pair.entity_b)}
                      >
                        {entityLabel(pair.entity_b)}
                      </button>
                    </div>
                    <div className="mono text-[11px]" style={{ color: "var(--text-muted)" }}>
                      windows={pair.co_occurrence_count} · jaccard={pair.jaccard.toFixed(3)}
                    </div>
                  </div>
                  <div className="mono mt-1 text-[10px]" style={{ color: "var(--text-faint)" }}>
                    first={formatTimestamp(pair.first_co_occurrence)} · last=
                    {formatTimestamp(pair.last_co_occurrence)} · minΔ={pair.min_delta_secs}s
                  </div>
                </article>
              ))}
            </div>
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
