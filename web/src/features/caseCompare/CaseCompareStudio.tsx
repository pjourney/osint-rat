import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { ApiClient } from "../../api/client";
import type {
  CaseCompareView,
  InvestigationSummary,
  Marking,
} from "../../api/types";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import {
  CASE_COMPARE_MATCH_MODES,
  CASE_COMPARE_TABS,
  CASE_COMPARE_TAB_LABELS,
  callerCompareCeiling,
  caseCompareExportFilename,
  createInitialCaseCompareState,
  defaultOtherCaseId,
  downloadCaseCompareExport,
  formatCaseCompareCsv,
  formatCaseCompareJson,
  formatCaseCompareMarkdown,
  jaccardBarWidth,
  pairKey,
  patchCaseCompareState,
  toCaseCompareQuery,
  visibleCompareTargets,
  type CaseCompareTab,
  type CaseCompareUiState,
} from "./caseCompareState";

type Props = {
  client: ApiClient;
  caseId: string;
  cases: InvestigationSummary[];
  caseMarking?: Marking;
  onSelectEntity: (entityId: string) => void;
  onOpenDossier360: (entityId: string) => void;
  onOpenGraph: (entityId: string) => void;
  onOpenBridge: () => void;
};

const CONTROL = "rounded-[3px] border px-2 py-1 text-[12px]";
const ENTITY_KINDS = [
  "person",
  "organization",
  "domain",
  "hostname",
  "ip",
  "email",
  "username",
  "url",
  "repository",
  "file",
  "location",
  "phone",
  "asn",
  "certificate",
];

export function CaseCompareStudio({
  client,
  caseId,
  cases,
  caseMarking = "tlp:clear",
  onSelectEntity,
  onOpenDossier360,
  onOpenGraph,
  onOpenBridge,
}: Props) {
  const ceiling = callerCompareCeiling(caseMarking);
  const targets = useMemo(
    () => visibleCompareTargets(cases, caseId, ceiling),
    [caseId, cases, ceiling],
  );
  const [ui, setUi] = useState<CaseCompareUiState>(() =>
    createInitialCaseCompareState(defaultOtherCaseId(targets)),
  );
  const [view, setView] = useState<CaseCompareView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const loadGeneration = useRef(0);

  const patch = useCallback((partial: Partial<CaseCompareUiState>) => {
    setUi((current) => patchCaseCompareState(current, partial));
  }, []);

  useEffect(() => {
    if (!ui.otherCaseId && targets.length > 0) {
      patch({ otherCaseId: defaultOtherCaseId(targets) });
    }
    if (ui.otherCaseId && !targets.some((row) => row.investigation.id === ui.otherCaseId)) {
      patch({ otherCaseId: defaultOtherCaseId(targets) });
    }
  }, [patch, targets, ui.otherCaseId]);

  const load = useCallback(async () => {
    if (!ui.otherCaseId) {
      setView(null);
      setError(null);
      return;
    }
    const generation = loadGeneration.current + 1;
    loadGeneration.current = generation;
    setBusy(true);
    setError(null);
    try {
      const next = await client.getCaseCompareStudio(
        caseId,
        ui.otherCaseId,
        toCaseCompareQuery(ui, { markingCeiling: ceiling }),
      );
      if (loadGeneration.current !== generation) {
        return;
      }
      setView(next);
    } catch (caught) {
      if (loadGeneration.current !== generation) {
        return;
      }
      setView(null);
      setError(caught instanceof Error ? caught.message : "case compare studio failed");
    } finally {
      if (loadGeneration.current === generation) {
        setBusy(false);
      }
    }
  }, [caseId, ceiling, client, ui]);

  useEffect(() => {
    void load();
  }, [load]);

  if (targets.length === 0) {
    return (
      <div className="flex h-full flex-col" data-testid="case-compare-studio">
        <StudioHeader />
        <div
          className="flex flex-1 flex-col items-center justify-center gap-2 px-6 text-center text-[12px]"
          style={{ color: "var(--text-muted)" }}
          data-testid="case-compare-empty"
        >
          <div>Cross-case comparison needs a second visible investigation.</div>
          <div>Create or import another case, then return here to diff overlap and divergence.</div>
        </div>
      </div>
    );
  }

  return (
    <div className="flex h-full min-h-0 flex-col" data-testid="case-compare-studio">
      <header
        className="flex flex-wrap items-center gap-3 border-b px-4 py-3"
        style={{ borderColor: "var(--border)" }}
      >
        <StudioHeader />
        <label className="text-[12px]">
          Case B
          <select
            className="ml-2 rounded-[3px] border bg-transparent px-1 py-0.5"
            style={{ borderColor: "var(--border)" }}
            value={ui.otherCaseId}
            data-testid="case-compare-target"
            onChange={(event) => patch({ otherCaseId: event.target.value, expandedPairKey: null })}
          >
            {targets.map((row) => (
              <option key={row.investigation.id} value={row.investigation.id}>
                {row.investigation.name}
              </option>
            ))}
          </select>
        </label>
        <label className="text-[12px]">
          Match mode
          <select
            className="ml-2 rounded-[3px] border bg-transparent px-1 py-0.5"
            style={{ borderColor: "var(--border)" }}
            value={ui.matchMode}
            data-testid="case-compare-mode"
            onChange={(event) => {
              const next = CASE_COMPARE_MATCH_MODES.find((mode) => mode === event.target.value);
              if (next) {
                patch({ matchMode: next });
              }
            }}
          >
            {CASE_COMPARE_MATCH_MODES.map((mode) => (
              <option key={mode} value={mode}>
                {mode}
              </option>
            ))}
          </select>
        </label>
        <label className="text-[12px]">
          Kind
          <select
            className="ml-2 rounded-[3px] border bg-transparent px-1 py-0.5"
            style={{ borderColor: "var(--border)" }}
            value={ui.entityKind}
            data-testid="case-compare-kind"
            onChange={(event) => patch({ entityKind: event.target.value })}
          >
            <option value="">all</option>
            {ENTITY_KINDS.map((kind) => (
              <option key={kind} value={kind}>
                {kind}
              </option>
            ))}
          </select>
        </label>
        <input
          className={CONTROL}
          style={{ borderColor: "var(--border)" }}
          placeholder="Search visible labels"
          value={ui.query}
          data-testid="case-compare-search"
          onChange={(event) => patch({ query: event.target.value })}
        />
        <ExportButtons view={view} caseId={caseId} otherCaseId={ui.otherCaseId} />
      </header>
      {error && (
        <div className="px-4 py-2 text-[12px]" style={{ color: "var(--danger)" }} data-testid="case-compare-error">
          {error}
        </div>
      )}
      {busy && !view && (
        <div className="px-4 py-2 text-[12px]" style={{ color: "var(--text-muted)" }}>
          Comparing visible cases…
        </div>
      )}
      {view && (
        <>
          <KpiStrip view={view} />
          <div className="flex gap-2 border-b px-4 py-2" style={{ borderColor: "var(--border)" }}>
            {CASE_COMPARE_TABS.map((tab) => (
              <button
                key={tab}
                type="button"
                className={CONTROL}
                style={{
                  borderColor: ui.tab === tab ? "var(--accent)" : "var(--border)",
                  color: ui.tab === tab ? "var(--accent)" : "inherit",
                }}
                data-testid={`case-compare-tab-${tab}`}
                onClick={() => patch({ tab })}
              >
                {CASE_COMPARE_TAB_LABELS[tab]}
              </button>
            ))}
          </div>
          <div className="min-h-0 flex-1 overflow-auto px-4 py-3">
            <TabBody
              tab={ui.tab}
              view={view}
              expandedPairKey={ui.expandedPairKey}
              onTogglePair={(key) =>
                patch({ expandedPairKey: ui.expandedPairKey === key ? null : key })
              }
              onSelectEntity={onSelectEntity}
              onOpenDossier360={onOpenDossier360}
              onOpenGraph={onOpenGraph}
              onOpenBridge={onOpenBridge}
            />
          </div>
        </>
      )}
    </div>
  );
}

function StudioHeader() {
  return (
    <div>
      <div className="text-[11px] uppercase tracking-wide" style={{ color: "var(--text-muted)" }}>
        Case Diff
      </div>
      <div className="text-[15px] font-semibold">Cross-Case Comparison Studio</div>
    </div>
  );
}

function ExportButtons({
  view,
  caseId,
  otherCaseId,
}: {
  view: CaseCompareView | null;
  caseId: string;
  otherCaseId: string;
}) {
  return (
    <>
      <button
        type="button"
        className={CONTROL}
        style={{ borderColor: "var(--border)" }}
        data-testid="case-compare-export-json"
        disabled={!view}
        onClick={() => {
          if (!view) {
            return;
          }
          downloadCaseCompareExport(
            formatCaseCompareJson(view),
            caseCompareExportFilename(caseId, otherCaseId, "json"),
            "application/json",
          );
        }}
      >
        JSON
      </button>
      <button
        type="button"
        className={CONTROL}
        style={{ borderColor: "var(--border)" }}
        data-testid="case-compare-export-csv"
        disabled={!view}
        onClick={() => {
          if (!view) {
            return;
          }
          downloadCaseCompareExport(
            formatCaseCompareCsv(view),
            caseCompareExportFilename(caseId, otherCaseId, "csv"),
            "text/csv",
          );
        }}
      >
        CSV
      </button>
      <button
        type="button"
        className={CONTROL}
        style={{ borderColor: "var(--border)" }}
        data-testid="case-compare-export-md"
        disabled={!view}
        onClick={() => {
          if (!view) {
            return;
          }
          downloadCaseCompareExport(
            formatCaseCompareMarkdown(view),
            caseCompareExportFilename(caseId, otherCaseId, "md"),
            "text/markdown",
          );
        }}
      >
        Markdown
      </button>
    </>
  );
}

function KpiStrip({ view }: { view: CaseCompareView }) {
  return (
    <div className="border-b px-4 py-3" style={{ borderColor: "var(--border)" }} data-testid="case-compare-kpis">
      <div className="grid gap-3 md:grid-cols-4">
        <Kpi label="Left entities" value={view.kpis.left_entity_count} />
        <Kpi label="Right entities" value={view.kpis.right_entity_count} />
        <Kpi label="Shared entities" value={view.kpis.shared_entity_count} />
        <Kpi label="Divergent entities" value={view.kpis.divergent_entity_count} />
        <Kpi label="Left-only" value={view.kpis.left_only_entity_count} />
        <Kpi label="Right-only" value={view.kpis.right_only_entity_count} />
        <Kpi label="Attribute conflicts" value={view.kpis.total_attribute_conflicts} />
        <Kpi label="Shared evidence" value={view.kpis.shared_evidence_count} />
      </div>
      <JaccardBar label="Entity overlap" pct={view.kpis.entity_jaccard_pct} testId="case-compare-entity-jaccard" />
      <JaccardBar label="Evidence overlap" pct={view.kpis.evidence_jaccard_pct} testId="case-compare-evidence-jaccard" />
      <div className="mt-2 flex flex-wrap gap-2 text-[11px]" data-testid="case-compare-kind-breakdown">
        {view.kpis.kind_breakdown.map((row) => (
          <span key={row.kind} className="rounded-[3px] border px-2 py-0.5" style={{ borderColor: "var(--border)" }}>
            {row.kind}: {row.shared} shared / {row.left_only} L / {row.right_only} R
          </span>
        ))}
      </div>
    </div>
  );
}

function Kpi({ label, value }: { label: string; value: number }) {
  return (
    <div>
      <div className="text-[11px] uppercase tracking-wide" style={{ color: "var(--text-muted)" }}>
        {label}
      </div>
      <div className="text-[16px] font-semibold">{value}</div>
    </div>
  );
}

function JaccardBar({ label, pct, testId }: { label: string; pct: number; testId: string }) {
  return (
    <div className="mt-2" data-testid={testId}>
      <div className="mb-1 flex justify-between text-[11px]">
        <span>{label}</span>
        <span>{pct}%</span>
      </div>
      <div className="h-1.5 rounded-[2px]" style={{ background: "var(--border)" }}>
        <div className="h-1.5 rounded-[2px]" style={{ width: jaccardBarWidth(pct), background: "var(--accent)" }} />
      </div>
    </div>
  );
}

function TabBody({
  tab,
  view,
  expandedPairKey,
  onTogglePair,
  onSelectEntity,
  onOpenDossier360,
  onOpenGraph,
  onOpenBridge,
}: {
  tab: CaseCompareTab;
  view: CaseCompareView;
  expandedPairKey: string | null;
  onTogglePair: (key: string) => void;
  onSelectEntity: (entityId: string) => void;
  onOpenDossier360: (entityId: string) => void;
  onOpenGraph: (entityId: string) => void;
  onOpenBridge: () => void;
}) {
  if (tab === "matched") {
    if (view.matched.length === 0) {
      return <EmptyRow text="No matched entities under the current filters." />;
    }
    return (
      <div className="flex flex-col gap-2">
        {view.matched.map((pair) => {
          const key = pairKey(pair.left.id, pair.right.id);
          const expanded = expandedPairKey === key;
          return (
            <div
              key={key}
              className="rounded-[3px] border p-2"
              style={{ borderColor: "var(--border)" }}
              data-testid={`case-compare-pair-${pair.left.id}`}
            >
              <button
                type="button"
                className="flex w-full items-center justify-between text-left text-[12px]"
                data-testid={`case-compare-expand-${pair.left.id}`}
                onClick={() => onTogglePair(key)}
              >
                <span>
                  {pair.left.label} ↔ {pair.right.label} · {pair.match_reason}
                  {pair.divergent ? " · divergent" : ""}
                </span>
                <span>{expanded ? "Hide diffs" : "Show diffs"}</span>
              </button>
              <div className="mt-1 flex flex-wrap gap-2 text-[11px]">
                <ProvenanceBadge provenance={pair.left.provenance} />
                <ProvenanceBadge provenance={pair.right.provenance} />
                <span>L {pair.left.confidence}</span>
                <span>R {pair.right.confidence}</span>
                <span>L deg {pair.left.degree}</span>
                <span>R deg {pair.right.degree}</span>
                <PivotButtons
                  entityId={pair.left.id}
                  onSelectEntity={onSelectEntity}
                  onOpenDossier360={onOpenDossier360}
                  onOpenGraph={onOpenGraph}
                  onOpenBridge={onOpenBridge}
                />
              </div>
              {expanded && (
                <table className="mt-2 w-full text-[11px]" data-testid={`case-compare-diffs-${pair.left.id}`}>
                  <thead>
                    <tr>
                      <th className="text-left">Key</th>
                      <th className="text-left">Left</th>
                      <th className="text-left">Right</th>
                      <th className="text-left">Kind</th>
                    </tr>
                  </thead>
                  <tbody>
                    {pair.attribute_diffs.length === 0 && (
                      <tr>
                        <td colSpan={4}>No attribute diffs.</td>
                      </tr>
                    )}
                    {pair.attribute_diffs.map((diff) => (
                      <tr key={diff.key}>
                        <td>{diff.key}</td>
                        <td>{diff.left_value ?? "—"}</td>
                        <td>{diff.right_value ?? "—"}</td>
                        <td>{diff.diff_kind}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}
            </div>
          );
        })}
      </div>
    );
  }
  if (tab === "left_only" || tab === "right_only") {
    const rows = tab === "left_only" ? view.left_only : view.right_only;
    if (rows.length === 0) {
      return <EmptyRow text="No exclusive entities under the current filters." />;
    }
    return (
      <div className="flex flex-col gap-2">
        {rows.map((row) => (
          <div
            key={row.entity.id}
            className="flex flex-wrap items-center justify-between gap-2 rounded-[3px] border p-2 text-[12px]"
            style={{ borderColor: "var(--border)" }}
            data-testid={`case-compare-exclusive-${row.entity.id}`}
          >
            <span>
              {row.entity.label} · {row.entity.kind} · deg {row.entity.degree}
            </span>
            <PivotButtons
              entityId={row.entity.id}
              onSelectEntity={onSelectEntity}
              onOpenDossier360={onOpenDossier360}
              onOpenGraph={onOpenGraph}
              onOpenBridge={onOpenBridge}
            />
          </div>
        ))}
      </div>
    );
  }
  if (view.shared_evidence.length === 0) {
    return <EmptyRow text="No shared evidence under the current filters." />;
  }
  return (
    <div className="flex flex-col gap-2">
      {view.shared_evidence.map((row) => (
        <div
          key={`${row.left_id}:${row.right_id}`}
          className="rounded-[3px] border p-2 text-[12px]"
          style={{ borderColor: "var(--border)" }}
          data-testid={`case-compare-evidence-${row.left_id}`}
        >
          <div>
            {row.left_title} ↔ {row.right_title}
          </div>
          <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
            {row.match_kind}: {row.match_key} · {row.left_provenance_badge}/{row.right_provenance_badge}
            {row.left_nato_grade ? ` · L ${row.left_nato_grade}` : ""}
            {row.right_nato_grade ? ` · R ${row.right_nato_grade}` : ""}
          </div>
        </div>
      ))}
    </div>
  );
}

function PivotButtons({
  entityId,
  onSelectEntity,
  onOpenDossier360,
  onOpenGraph,
  onOpenBridge,
}: {
  entityId: string;
  onSelectEntity: (entityId: string) => void;
  onOpenDossier360: (entityId: string) => void;
  onOpenGraph: (entityId: string) => void;
  onOpenBridge: () => void;
}) {
  return (
    <span className="flex flex-wrap gap-1">
      <button type="button" className={CONTROL} style={{ borderColor: "var(--border)" }} onClick={() => onSelectEntity(entityId)}>
        Inspect
      </button>
      <button
        type="button"
        className={CONTROL}
        style={{ borderColor: "var(--border)" }}
        data-testid={`case-compare-dossier-${entityId}`}
        onClick={() => onOpenDossier360(entityId)}
      >
        Dossier 360
      </button>
      <button
        type="button"
        className={CONTROL}
        style={{ borderColor: "var(--border)" }}
        data-testid={`case-compare-graph-${entityId}`}
        onClick={() => onOpenGraph(entityId)}
      >
        Graph
      </button>
      <button
        type="button"
        className={CONTROL}
        style={{ borderColor: "var(--border)" }}
        data-testid="case-compare-bridge"
        onClick={onOpenBridge}
      >
        Cross-Case Bridge
      </button>
    </span>
  );
}

function EmptyRow({ text }: { text: string }) {
  return (
    <div className="text-[12px]" style={{ color: "var(--text-muted)" }}>
      {text}
    </div>
  );
}
