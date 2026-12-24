import { useCallback, useEffect, useMemo, useState, type ComponentProps } from "react";
import type { ApiClient } from "../../api/client";
import type {
  Entity,
  Marking,
  PlaybookCatalogEntry,
  PlaybookPlanReport,
  PlaybookRunHistoryItem,
  PlaybookRunReport,
} from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import { formatTimestamp } from "../../lib/format";
import {
  PLAYBOOK_CEILING_OPTIONS,
  buildPlaybookPlanExportRows,
  canExecutePassivePlaybook,
  catalogStepSafetyBadge,
  clearEntityTargetSelection,
  collectCatalogTargetKinds,
  collectRunHistoryStatuses,
  createInitialPlaybookUiState,
  downloadPlaybookPlanExport,
  entitiesMatchingPlaybook,
  filterPlaybookCatalog,
  filterPlaybookRunHistory,
  formatPlaybookPlanCsv,
  formatPlaybookPlanJson,
  groupSkipReasons,
  passiveSafetyBadge,
  patchPlaybookUiState,
  playbookPlanExportFilename,
  resolvePlannerEntityIds,
  selectAllMatchingEntityTargets,
  selectPlaybook,
  summarizePlaybookPlan,
  stepEligibilityLabel,
  toggleEntityTargetSelection,
  type PlaybookUiState,
} from "./playbookState";

type Props = {
  client: ApiClient;
  caseId: string;
  entities: Entity[];
  caseMarking?: Marking;
  onSelectEntity: (entityId: string) => void;
  onOpenInGraph?: (entityId: string) => void;
};

export function PlaybookStudio({
  client,
  caseId,
  entities,
  caseMarking = "unmarked",
  onSelectEntity,
  onOpenInGraph,
}: Props) {
  const [ui, setUi] = useState<PlaybookUiState>(() =>
    createInitialPlaybookUiState(caseMarking),
  );
  const [catalog, setCatalog] = useState<PlaybookCatalogEntry[]>([]);
  const [history, setHistory] = useState<PlaybookRunHistoryItem[]>([]);
  const [plan, setPlan] = useState<PlaybookPlanReport | null>(null);
  const [runReport, setRunReport] = useState<PlaybookRunReport | null>(null);
  const [busy, setBusy] = useState(false);
  const [planBusy, setPlanBusy] = useState(false);
  const [runBusy, setRunBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [confirmExecute, setConfirmExecute] = useState(false);

  const patch = useCallback((partial: Partial<PlaybookUiState>) => {
    setUi((current) => patchPlaybookUiState(current, partial));
  }, []);

  const reloadCatalog = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const page = await client.listInvestigationPlaybooks(caseId);
      setCatalog(page.playbooks);
    } catch (err) {
      setCatalog([]);
      setError(err instanceof Error ? err.message : "failed to load playbooks");
    } finally {
      setBusy(false);
    }
  }, [caseId, client]);

  const reloadHistory = useCallback(async () => {
    try {
      const page = await client.listPlaybookRuns(caseId, {
        maxMarking: ui.maxMarking || undefined,
      });
      setHistory(page.playbook_runs);
    } catch (err) {
      setHistory([]);
      setError(err instanceof Error ? err.message : "failed to load run history");
    }
  }, [caseId, client, ui.maxMarking]);

  useEffect(() => {
    void reloadCatalog();
  }, [reloadCatalog]);

  useEffect(() => {
    void reloadHistory();
  }, [reloadHistory]);

  const visibleCatalog = useMemo(
    () => filterPlaybookCatalog(catalog, ui.catalogSearch, ui.targetKindFilter),
    [catalog, ui.catalogSearch, ui.targetKindFilter],
  );
  const kindPills = useMemo(() => collectCatalogTargetKinds(catalog), [catalog]);
  const selectedEntry = useMemo(
    () => catalog.find((entry) => entry.id === ui.selectedPlaybookId) ?? null,
    [catalog, ui.selectedPlaybookId],
  );

  const matchingEntities = useMemo(
    () =>
      selectedEntry
        ? entitiesMatchingPlaybook(entities, selectedEntry.target_kinds)
        : [],
    [entities, selectedEntry],
  );

  const planSummary = useMemo(
    () => (plan ? summarizePlaybookPlan(plan) : null),
    [plan],
  );

  const filteredRuns = useMemo(
    () =>
      filterPlaybookRunHistory(history, {
        search: ui.runHistorySearch,
        status: ui.runHistoryStatus,
      }),
    [history, ui.runHistorySearch, ui.runHistoryStatus],
  );
  const runStatuses = useMemo(() => collectRunHistoryStatuses(history), [history]);

  const onSelectPlaybook = (entry: PlaybookCatalogEntry) => {
    setPlan(null);
    setRunReport(null);
    setConfirmExecute(false);
    setUi((current) => selectPlaybook(current, entry.id));
  };

  const runDryPlan = useCallback(async () => {
    if (!selectedEntry) {
      setError("Select a playbook first.");
      return;
    }
    setPlanBusy(true);
    setError(null);
    setConfirmExecute(false);
    try {
      const entityIds = resolvePlannerEntityIds(ui, entities, selectedEntry.target_kinds);
      const report = await client.planPlaybook(caseId, selectedEntry.id, {
        entityIds,
        maxMarking: ui.maxMarking || undefined,
      });
      setPlan(report);
      setRunReport(null);
    } catch (err) {
      setPlan(null);
      setError(err instanceof Error ? err.message : "dry-run plan failed");
    } finally {
      setPlanBusy(false);
    }
  }, [caseId, client, entities, selectedEntry, ui]);

  const executePassiveRun = useCallback(async () => {
    if (!selectedEntry || !plan) {
      return;
    }
    if (!canExecutePassivePlaybook(plan, selectedEntry)) {
      setError("Playbook is not eligible for passive execution.");
      return;
    }
    setRunBusy(true);
    setError(null);
    try {
      const entityIds = resolvePlannerEntityIds(ui, entities, selectedEntry.target_kinds);
      const report = await client.runPlaybook(caseId, selectedEntry.id, {
        entityIds,
        maxMarking: ui.maxMarking || undefined,
        dryRun: true,
      });
      setRunReport(report);
      setPlan(report.plan);
      setConfirmExecute(false);
      await reloadHistory();
    } catch (err) {
      setError(err instanceof Error ? err.message : "passive run failed");
    } finally {
      setRunBusy(false);
    }
  }, [caseId, client, entities, plan, reloadHistory, selectedEntry, ui]);

  const exportPlan = (format: "csv" | "json") => {
    if (!plan || !selectedEntry) {
      return;
    }
    const filename = playbookPlanExportFilename(caseId, selectedEntry.id, format);
    if (format === "csv") {
      const rows = buildPlaybookPlanExportRows(plan);
      downloadPlaybookPlanExport(
        formatPlaybookPlanCsv(rows),
        filename,
        "text/csv;charset=utf-8",
      );
      return;
    }
    downloadPlaybookPlanExport(
      formatPlaybookPlanJson(plan),
      filename,
      "application/json;charset=utf-8",
    );
  };

  const safetyBadge = plan ? passiveSafetyBadge(plan.passive_safety) : null;
  const executeReady = canExecutePassivePlaybook(plan, selectedEntry);

  return (
    <div
      className="flex h-full min-h-0 flex-col animate-fade-rise"
      data-testid="playbook-studio"
    >
      <header
        className="flex flex-wrap items-end justify-between gap-3 border-b px-4 py-3"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      >
        <div>
          <div
            className="text-[10px] font-semibold uppercase tracking-[0.16em]"
            style={{ color: "var(--text-faint)" }}
          >
            Passive Collection
          </div>
          <h2 className="text-[15px] font-semibold tracking-tight">
            Playbook & Collection Orchestration Studio
          </h2>
          <p className="mt-0.5 text-[12px]" style={{ color: "var(--text-muted)" }}>
            Catalog passive playbooks, dry-run against case entities, and review
            collection history — zero writeback over HTTP.
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <label
            className="flex flex-col gap-0.5 text-[10px]"
            style={{ color: "var(--text-faint)" }}
          >
            TLP ceiling
            <select
              className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
              style={{ borderColor: "var(--border)", color: "var(--text)" }}
              value={ui.maxMarking}
              onChange={(event) =>
                patch({ maxMarking: event.target.value as Marking | "" })
              }
              data-testid="playbook-ceiling"
            >
              <option value="">Case default</option>
              {PLAYBOOK_CEILING_OPTIONS.map((marking) => (
                <option key={marking} value={marking}>
                  {marking.toUpperCase()}
                </option>
              ))}
            </select>
          </label>
          <button
            type="button"
            className="rounded-[3px] border px-2.5 py-1.5 text-[11px]"
            style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
            onClick={() => {
              void reloadCatalog();
              void reloadHistory();
            }}
            disabled={busy}
            data-testid="playbook-reload"
          >
            {busy ? "Loading…" : "Reload"}
          </button>
        </div>
      </header>

      <div
        className="border-b px-4 py-2 text-[11px]"
        style={{
          borderColor: "var(--border)",
          background: "rgba(35, 133, 81, 0.08)",
          color: "var(--text-muted)",
        }}
        data-testid="playbook-passive-banner"
        role="status"
      >
        PASSIVE ONLY · dry-run planner is pure · HTTP run endpoint requires{" "}
        <span className="mono">dry_run: true</span> · live execution refused ·
        zero_writeback guarantee on every plan
      </div>

      {error ? (
        <div
          className="border-b px-4 py-2 text-[11px]"
          style={{
            borderColor: "var(--danger)",
            color: "var(--danger)",
            background: "rgba(200, 72, 72, 0.08)",
          }}
          data-testid="playbook-error"
          role="alert"
        >
          {error}
        </div>
      ) : null}

      <div className="flex min-h-0 flex-1 flex-col lg:flex-row">
        <aside
          className="flex w-full min-h-0 flex-col border-b lg:w-[280px] lg:border-b-0 lg:border-r"
          style={{ borderColor: "var(--border)", background: "var(--bg-0)" }}
          data-testid="playbook-catalog-rail"
        >
          <div className="border-b px-3 py-2" style={{ borderColor: "var(--border)" }}>
            <div
              className="text-[10px] font-semibold uppercase tracking-[0.14em]"
              style={{ color: "var(--text-faint)" }}
            >
              Playbook catalog
            </div>
            <input
              type="search"
              className="mt-2 w-full rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
              style={{ borderColor: "var(--border)", color: "var(--text)" }}
              placeholder="Filter playbooks…"
              value={ui.catalogSearch}
              onChange={(event) => patch({ catalogSearch: event.target.value })}
              data-testid="playbook-catalog-search"
            />
            <div className="mt-2 flex flex-wrap gap-1">
              <KindPill
                label="all kinds"
                active={ui.targetKindFilter === ""}
                onClick={() => patch({ targetKindFilter: "" })}
              />
              {kindPills.map((kind) => (
                <KindPill
                  key={kind}
                  label={kind}
                  active={ui.targetKindFilter === kind}
                  onClick={() => patch({ targetKindFilter: kind })}
                />
              ))}
            </div>
          </div>
          <ul className="min-h-0 flex-1 overflow-y-auto p-2">
            {visibleCatalog.map((entry) => {
              const active = entry.id === ui.selectedPlaybookId;
              return (
                <li key={entry.id}>
                  <button
                    type="button"
                    onClick={() => onSelectPlaybook(entry)}
                    className="mb-1 w-full rounded-[3px] border px-2 py-2 text-left"
                    style={{
                      borderColor: active ? "var(--accent)" : "var(--border)",
                      background: active ? "var(--accent-soft)" : "var(--bg-1)",
                    }}
                    data-testid={`playbook-catalog-${entry.id}`}
                  >
                    <div className="flex items-start justify-between gap-2">
                      <span className="text-[12px] font-medium">{entry.name}</span>
                      <PassiveOnlyBadge />
                    </div>
                    <p
                      className="mt-1 line-clamp-2 text-[10px]"
                      style={{ color: "var(--text-muted)" }}
                    >
                      {entry.description}
                    </p>
                    <div className="mt-2 flex flex-wrap items-center gap-1">
                      {entry.target_kinds.map((kind) => (
                        <span
                          key={kind}
                          className="rounded-[2px] border px-1 py-[1px] text-[9px] mono"
                          style={{ borderColor: "var(--border)", color: "var(--text-faint)" }}
                        >
                          {kind}
                        </span>
                      ))}
                      <span
                        className="text-[9px] mono"
                        style={{ color: "var(--text-faint)" }}
                      >
                        {entry.step_count} steps
                      </span>
                      {!entry.executable ? (
                        <span
                          className="rounded-[2px] border px-1 py-[1px] text-[9px] font-semibold"
                          style={{
                            borderColor: "var(--danger)",
                            color: "var(--danger)",
                          }}
                        >
                          BLOCKED
                        </span>
                      ) : null}
                    </div>
                  </button>
                </li>
              );
            })}
            {visibleCatalog.length === 0 ? (
              <li
                className="px-2 py-4 text-center text-[11px]"
                style={{ color: "var(--text-faint)" }}
              >
                No playbooks match filters.
              </li>
            ) : null}
          </ul>
        </aside>

        <div className="flex min-h-0 flex-1 flex-col overflow-y-auto">
          {selectedEntry ? (
            <>
              <section
                className="border-b px-4 py-3"
                style={{ borderColor: "var(--border)" }}
                data-testid="playbook-pipeline"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div>
                    <h3 className="text-[13px] font-semibold">{selectedEntry.name}</h3>
                    <p className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                      {selectedEntry.id} · {selectedEntry.origin}
                    </p>
                  </div>
                  {selectedEntry.blocked_reason ? (
                    <span
                      className="text-[10px]"
                      style={{ color: "var(--danger)" }}
                      data-testid="playbook-blocked-reason"
                    >
                      {selectedEntry.blocked_reason}
                    </span>
                  ) : null}
                </div>
                <ol className="mt-3 space-y-2">
                  {selectedEntry.steps.map((step) => {
                    const badge = catalogStepSafetyBadge(step.safety, step.blocked_reason);
                    return (
                      <li
                        key={step.index}
                        className="rounded-[3px] border px-3 py-2"
                        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
                        data-testid={`playbook-step-${step.index}`}
                      >
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                            #{step.index + 1}
                          </span>
                          <span className="text-[12px] font-medium">{step.kind}</span>
                          {step.collector_or_tool ? (
                            <span className="mono text-[10px]" style={{ color: "var(--text-muted)" }}>
                              {step.collector_or_tool}
                            </span>
                          ) : null}
                          <span
                            className="rounded-[2px] border px-1 py-[1px] text-[9px] uppercase tracking-wide"
                            style={{ borderColor: "var(--border)", color: "var(--text-faint)" }}
                          >
                            {step.mode}
                          </span>
                          {step.expected_provenance ? (
                            <ProvenanceBadge provenance={step.expected_provenance} />
                          ) : null}
                          <SafetyPill badge={badge} testId={`step-safety-${step.index}`} />
                          {step.requires_network ? (
                            <span className="text-[9px]" style={{ color: "var(--warn)" }}>
                              network
                            </span>
                          ) : null}
                        </div>
                        <p className="mt-1 text-[10px]" style={{ color: "var(--text-muted)" }}>
                          Inputs: {step.required_inputs.join(", ") || "—"}
                        </p>
                        <p className="mt-0.5 text-[10px]" style={{ color: "var(--text-faint)" }}>
                          {step.detail}
                        </p>
                      </li>
                    );
                  })}
                </ol>
              </section>

              <section
                className="border-b px-4 py-3"
                style={{ borderColor: "var(--border)" }}
                data-testid="playbook-planner"
              >
                <Block
                  className="text-[10px] font-semibold uppercase tracking-[0.14em]"
                  style={{ color: "var(--text-faint)" }}
                >
                  Dry-run planner & target selector
                </Block>
                <Block className="mt-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
                  {matchingEntities.length} entities match target kinds{" "}
                  {selectedEntry.target_kinds.join(", ") || "—"}
                </Block>
                <Block className="mt-3 flex flex-wrap gap-2">
                  <button
                    type="button"
                    className="rounded-[3px] border px-2 py-1 text-[11px]"
                    style={{
                      borderColor: ui.allMatchingTargets ? "var(--accent)" : "var(--border)",
                      color: "var(--text)",
                    }}
                    onClick={() =>
                      patch({
                        allMatchingTargets: true,
                        selectedEntityIds: selectAllMatchingEntityTargets(
                          entities,
                          selectedEntry.target_kinds,
                        ),
                      })
                    }
                    data-testid="playbook-select-all-matching"
                  >
                    All matching
                  </button>
                  <button
                    type="button"
                    className="rounded-[3px] border px-2 py-1 text-[11px]"
                    style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
                    onClick={() =>
                      patch({
                        allMatchingTargets: false,
                        selectedEntityIds: clearEntityTargetSelection(),
                      })
                    }
                    data-testid="playbook-clear-targets"
                  >
                    Clear selection
                  </button>
                  <button
                    type="button"
                    className="rounded-[3px] px-3 py-1 text-[11px] font-medium"
                    style={{
                      background: "var(--accent)",
                      color: "#f4f8ff",
                    }}
                    disabled={planBusy}
                    onClick={() => void runDryPlan()}
                    data-testid="playbook-run-dry-plan"
                  >
                    {planBusy ? "Planning…" : "Run dry-run plan"}
                  </button>
                </Block>
                <Block className="mt-3 max-h-40 overflow-y-auto rounded-[3px] border" style={{ borderColor: "var(--border)" }}>
                  <table className="w-full text-left text-[10px]">
                    <thead style={{ background: "var(--bg-1)" }}>
                      <tr>
                        <th className="px-2 py-1 font-medium">Pick</th>
                        <th className="px-2 py-1 font-medium">Entity</th>
                        <th className="px-2 py-1 font-medium">Kind</th>
                      </tr>
                    </thead>
                    <tbody>
                      {matchingEntities.map((entity) => {
                        const checked =
                          ui.allMatchingTargets ||
                          ui.selectedEntityIds.includes(entity.id);
                        return (
                          <tr
                            key={entity.id}
                            style={{ borderTop: "1px solid var(--border)" }}
                          >
                            <td className="px-2 py-1">
                              <input
                                type="checkbox"
                                checked={checked}
                                onChange={() => {
                                  patch({
                                    allMatchingTargets: false,
                                    selectedEntityIds: toggleEntityTargetSelection(
                                      ui.selectedEntityIds,
                                      entity.id,
                                    ),
                                  });
                                }}
                                data-testid={`playbook-target-${entity.id}`}
                              />
                            </td>
                            <td className="px-2 py-1">
                              <button
                                type="button"
                                className="text-left underline-offset-2 hover:underline"
                                onClick={() => onSelectEntity(entity.id)}
                              >
                                {entity.label || entity.value}
                              </button>
                            </td>
                            <td className="px-2 py-1 mono">{String(entity.kind)}</td>
                          </tr>
                        );
                      })}
                    </tbody>
                  </table>
                </Block>

                {plan ? (
                  <Block className="mt-4 space-y-2" data-testid="playbook-plan-report">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="text-[12px] font-semibold">Dry-run plan</span>
                      {safetyBadge ? <SafetyPill badge={safetyBadge} testId="plan-passive-safety" /> : null}
                      <span
                        className="rounded-[2px] border px-1.5 py-[1px] text-[9px] font-semibold tracking-wide"
                        style={{
                          borderColor: "rgba(35, 133, 81, 0.45)",
                          color: "var(--col)",
                        }}
                        data-testid="plan-zero-writeback"
                      >
                        zero_writeback={String(plan.zero_writeback)}
                      </span>
                      {plan.max_marking ? (
                        <MarkingPill marking={plan.max_marking as Marking} />
                      ) : null}
                    </div>
                    {planSummary ? (
                      <div
                        className="grid gap-2 sm:grid-cols-4 text-[10px]"
                        data-testid="playbook-plan-summary"
                      >
                        <SummaryChip label="Matched entities" value={String(plan.matched_entity_count)} />
                        <SummaryChip
                          label="Step matches"
                          value={String(planSummary.totalStepMatches)}
                        />
                        <SummaryChip
                          label="Step skips"
                          value={String(planSummary.totalStepSkips)}
                        />
                        <SummaryChip
                          label="Eligible steps"
                          value={String(planSummary.eligibleStepCount)}
                        />
                      </div>
                    ) : null}
                    <ol className="space-y-2">
                      {plan.steps.map((step) => (
                        <li
                          key={step.index}
                          className="rounded-[3px] border px-2 py-2"
                          style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
                          data-testid={`plan-step-${step.index}`}
                        >
                          <div className="flex flex-wrap items-center gap-2 text-[11px]">
                            <span className="font-medium">Step {step.index + 1}</span>
                            <span style={{ color: "var(--text-muted)" }}>
                              {step.matched_entities.length} matched · {step.skipped.length} skipped
                            </span>
                            <span style={{ color: "var(--text-faint)" }}>
                              {stepEligibilityLabel(step)}
                            </span>
                          </div>
                          {step.skipped.length > 0 ? (
                            <ul className="mt-1 text-[10px]" style={{ color: "var(--text-muted)" }}>
                              {groupSkipReasons(step.skipped).map((group) => (
                                <li key={group.reason}>
                                  {group.reason}: {group.count}
                                </li>
                              ))}
                            </ul>
                          ) : null}
                        </li>
                      ))}
                    </ol>
                    {plan.skipped_entities.length > 0 ? (
                      <Block className="text-[10px]" style={{ color: "var(--text-muted)" }} data-testid="playbook-skipped-entities">
                        Playbook-level skips:{" "}
                        {groupSkipReasons(plan.skipped_entities)
                          .map((group) => `${group.reason} (${group.count})`)
                          .join(" · ")}
                      </Block>
                    ) : null}
                    {plan.warnings.length > 0 ? (
                      <ul className="text-[10px]" style={{ color: "var(--warn)" }}>
                        {plan.warnings.map((warning) => (
                          <li key={warning}>{warning}</li>
                        ))}
                      </ul>
                    ) : null}
                    <div className="flex flex-wrap gap-2 pt-1">
                      <button
                        type="button"
                        className="rounded-[3px] border px-2 py-1 text-[10px]"
                        style={{ borderColor: "var(--border)" }}
                        onClick={() => exportPlan("csv")}
                        data-testid="playbook-export-csv"
                      >
                        Export plan CSV
                      </button>
                      <button
                        type="button"
                        className="rounded-[3px] border px-2 py-1 text-[10px]"
                        style={{ borderColor: "var(--border)" }}
                        onClick={() => exportPlan("json")}
                        data-testid="playbook-export-json"
                      >
                        Export plan JSON
                      </button>
                      <button
                        type="button"
                        className="rounded-[3px] px-3 py-1 text-[11px] font-medium"
                        style={{
                          background: executeReady ? "var(--col)" : "var(--bg-2)",
                          color: executeReady ? "#f4f8ff" : "var(--text-faint)",
                        }}
                        disabled={!executeReady || runBusy}
                        onClick={() => setConfirmExecute(true)}
                        data-testid="playbook-execute-open"
                      >
                        Execute passive playbook
                      </button>
                    </div>
                    {runReport ? (
                      <div
                        className="rounded-[3px] border px-2 py-2 text-[10px]"
                        style={{ borderColor: "var(--border)", background: "var(--bg-0)" }}
                        data-testid="playbook-run-report"
                      >
                        Run gate: dry_run={String(runReport.dry_run)} · executed=
                        {String(runReport.executed)}
                        {runReport.message ? ` · ${runReport.message}` : ""}
                      </div>
                    ) : null}
                  </Block>
                ) : null}
              </section>
            </>
          ) : (
            <Block
              className="flex flex-1 items-center justify-center px-4 text-[12px]"
              style={{ color: "var(--text-faint)" }}
              data-testid="playbook-select-prompt"
            >
              Select a playbook from the catalog to inspect its pipeline and plan a dry-run.
            </Block>
          )}

          <section className="px-4 py-3" data-testid="playbook-run-history">
            <div className="flex flex-wrap items-end justify-between gap-2">
              <div>
                <h3 className="text-[12px] font-semibold">Collection run history</h3>
                <p className="text-[10px]" style={{ color: "var(--text-muted)" }}>
                  Newest playbook runs with quick jumps to entities and graph.
                </p>
              </div>
              <div className="flex flex-wrap gap-2">
                <input
                  type="search"
                  className="rounded-[3px] border bg-transparent px-2 py-1 text-[10px]"
                  style={{ borderColor: "var(--border)", color: "var(--text)" }}
                  placeholder="Filter runs…"
                  value={ui.runHistorySearch}
                  onChange={(event) => patch({ runHistorySearch: event.target.value })}
                  data-testid="playbook-history-search"
                />
                <select
                  className="rounded-[3px] border bg-transparent px-2 py-1 text-[10px]"
                  style={{ borderColor: "var(--border)", color: "var(--text)" }}
                  value={ui.runHistoryStatus}
                  onChange={(event) => patch({ runHistoryStatus: event.target.value })}
                  data-testid="playbook-history-status"
                >
                  <option value="">All statuses</option>
                  {runStatuses.map((status) => (
                    <option key={status} value={status}>
                      {status}
                    </option>
                  ))}
                </select>
              </div>
            </div>
            <div className="mt-2 overflow-x-auto rounded-[3px] border" style={{ borderColor: "var(--border)" }}>
              <table className="w-full min-w-[640px] text-left text-[10px]">
                <thead style={{ background: "var(--bg-1)" }}>
                  <tr>
                    <th className="px-2 py-1.5 font-medium">When</th>
                    <th className="px-2 py-1.5 font-medium">Playbook</th>
                    <th className="px-2 py-1.5 font-medium">Seed</th>
                    <th className="px-2 py-1.5 font-medium">Status</th>
                    <th className="px-2 py-1.5 font-medium">Actions</th>
                  </tr>
                </thead>
                <tbody>
                  {filteredRuns.map((run) => {
                    const primaryEntityId = run.target_entity_ids[0] ?? null;
                    return (
                    <tr
                      key={run.id}
                      style={{ borderTop: "1px solid var(--border)" }}
                      data-testid={`playbook-run-${run.id}`}
                    >
                      <td className="px-2 py-1.5 whitespace-nowrap">
                        {formatTimestamp(run.created_at)}
                      </td>
                      <td className="px-2 py-1.5">
                        <div className="font-medium">{run.playbook_name}</div>
                        <div className="mono" style={{ color: "var(--text-faint)" }}>
                          {run.playbook_id}
                          {run.dry_run ? " · dry-run" : ""}
                        </div>
                      </td>
                      <td className="px-2 py-1.5 mono">
                        {run.seed_kind}:{run.seed_value}
                      </td>
                      <td className="px-2 py-1.5">
                        <span>{run.status}</span>
                        <ProvenanceBadge provenance={run.provenance} />
                      </td>
                      <td className="px-2 py-1.5">
                        <div className="flex flex-wrap gap-1">
                          {primaryEntityId ? (
                            <button
                              type="button"
                              className="rounded-[2px] border px-1.5 py-[1px]"
                              style={{ borderColor: "var(--border)" }}
                              onClick={() => onSelectEntity(primaryEntityId)}
                              data-testid={`playbook-run-inspect-${run.id}`}
                            >
                              Inspect entity
                            </button>
                          ) : null}
                          {primaryEntityId && onOpenInGraph ? (
                            <button
                              type="button"
                              className="rounded-[2px] border px-1.5 py-[1px]"
                              style={{ borderColor: "var(--border)" }}
                              onClick={() => onOpenInGraph(primaryEntityId)}
                              data-testid={`playbook-run-graph-${run.id}`}
                            >
                              Open in graph
                            </button>
                          ) : null}
                        </div>
                      </td>
                    </tr>
                    );
                  })}
                </tbody>
              </table>
              {filteredRuns.length === 0 ? (
                <p
                  className="px-3 py-4 text-center text-[11px]"
                  style={{ color: "var(--text-faint)" }}
                >
                  No playbook runs recorded for this case.
                </p>
              ) : null}
            </div>
          </section>
        </div>
      </div>

      {confirmExecute ? (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center p-4"
          style={{ background: "rgba(8, 12, 18, 0.72)" }}
          role="dialog"
          aria-modal="true"
          data-testid="playbook-execute-dialog"
        >
          <div
            className="w-full max-w-md rounded-[4px] border px-4 py-4"
            style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
          >
            <h4 className="text-[13px] font-semibold">Execute passive playbook?</h4>
            <p className="mt-2 text-[11px]" style={{ color: "var(--text-muted)" }}>
              This calls the run endpoint with <span className="mono">dry_run: true</span> only.
              Live HTTP execution is refused. A fresh dry-run plan must have succeeded first.
            </p>
            <div className="mt-4 flex justify-end gap-2">
              <button
                type="button"
                className="rounded-[3px] border px-3 py-1.5 text-[11px]"
                style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
                onClick={() => setConfirmExecute(false)}
                data-testid="playbook-execute-cancel"
              >
                Cancel
              </button>
              <button
                type="button"
                className="rounded-[3px] px-3 py-1.5 text-[11px] font-medium"
                style={{ background: "var(--col)", color: "#f4f8ff" }}
                disabled={runBusy}
                onClick={() => void executePassiveRun()}
                data-testid="playbook-execute-confirm"
              >
                {runBusy ? "Running…" : "Confirm dry-run gate"}
              </button>
            </div>
          </div>
        </div>
      ) : null}
    </div>
  );
}

function Block(props: ComponentProps<"div">) {
  return <div {...props} />;
}

function PassiveOnlyBadge() {
  return (
    <span
      className="shrink-0 rounded-[2px] border px-1 py-[1px] text-[8px] font-semibold tracking-wide"
      style={{
        borderColor: "rgba(35, 133, 81, 0.45)",
        color: "var(--col)",
        background: "rgba(35, 133, 81, 0.12)",
      }}
    >
      PASSIVE ONLY
    </span>
  );
}

function KindPill({
  label,
  active,
  onClick,
}: {
  label: string;
  active: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="rounded-[2px] border px-1.5 py-[2px] text-[9px] capitalize"
      style={{
        borderColor: active ? "var(--accent)" : "var(--border)",
        background: active ? "var(--accent-soft)" : "transparent",
        color: active ? "var(--text)" : "var(--text-faint)",
      }}
    >
      {label}
    </button>
  );
}

function SafetyPill({
  badge,
  testId,
}: {
  badge: { label: string; tone: "ok" | "refused"; detail: string | null };
  testId?: string;
}) {
  const refused = badge.tone === "refused";
  return (
    <span
      className="rounded-[2px] border px-1.5 py-[1px] text-[9px] font-semibold tracking-wide"
      style={{
        borderColor: refused ? "var(--danger)" : "rgba(35, 133, 81, 0.45)",
        color: refused ? "var(--danger)" : "var(--col)",
        background: refused ? "rgba(200, 72, 72, 0.1)" : "rgba(35, 133, 81, 0.12)",
      }}
      title={badge.detail ?? undefined}
      data-testid={testId}
    >
      {badge.label}
    </span>
  );
}

function SummaryChip({ label, value }: { label: string; value: string }) {
  return (
    <Block className="rounded-[3px] border px-2 py-1" style={{ borderColor: "var(--border)" }}>
      <div style={{ color: "var(--text-faint)" }}>{label}</div>
      <div className="text-[12px] font-semibold">{value}</div>
    </Block>
  );
}