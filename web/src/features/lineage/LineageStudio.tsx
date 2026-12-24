import { useCallback, useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import type { LineageStudioView, Marking } from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import {
  LINEAGE_NODE_HEIGHT,
  LINEAGE_NODE_WIDTH,
  LINEAGE_RISK_FILTERS,
  admiraltyHeat,
  bezierPath,
  createInitialLineageState,
  downloadLineageExport,
  filterVulnerabilityRows,
  formatLineageCsv,
  formatLineageJson,
  highlightLineageChain,
  layoutLineageDag,
  lineageCanvasSize,
  lineageExportFilename,
  patchLineageState,
  provenanceColor,
  type LineageStudioTab,
  type LineageStudioUiState,
} from "./lineageState";

type Props = {
  client: ApiClient;
  caseId: string;
  caseMarking?: Marking;
  asOf?: string;
  knownAt?: string;
  selectedEntityId: string | null;
  onSelectEntity: (entityId: string) => void;
  onOpenInGraph: (entityId: string) => void;
  onOpenObjectExplorer?: (entityId: string) => void;
};

const TABS: Array<{ id: LineageStudioTab; label: string }> = [
  { id: "dag", label: "Provenance DAG" },
  { id: "triage", label: "Vulnerability & Corroboration Triage" },
  { id: "admiralty", label: "NATO Admiralty 6×6 Matrix & Sources" },
];

function TelemetryTile({
  label,
  value,
  testId,
  tone,
}: {
  label: string;
  value: string | number;
  testId: string;
  tone?: string;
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
      <div className="mt-1 mono text-[15px] font-semibold" style={{ color: tone ?? "var(--text)" }}>
        {value}
      </div>
    </div>
  );
}

export function LineageStudio({
  client,
  caseId,
  caseMarking = "tlp:clear",
  asOf = "",
  knownAt = "",
  selectedEntityId,
  onSelectEntity,
  onOpenInGraph,
  onOpenObjectExplorer,
}: Props) {
  const [ui, setUi] = useState<LineageStudioUiState>(() => createInitialLineageState());
  const [studio, setStudio] = useState<LineageStudioView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const patch = useCallback((partial: Partial<LineageStudioUiState>) => {
    setUi((current) => patchLineageState(current, partial));
  }, []);

  const reload = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const next = await client.getLineageStudio(caseId, {
        maxMarking: caseMarking,
        asOf: asOf.trim() || undefined,
        knownAt: knownAt.trim() || undefined,
        entityId: ui.focusSelected && selectedEntityId ? selectedEntityId : undefined,
      });
      setStudio(next);
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to load lineage studio");
    } finally {
      setBusy(false);
    }
  }, [asOf, caseId, caseMarking, client, knownAt, selectedEntityId, ui.focusSelected]);

  useEffect(() => {
    void reload();
  }, [reload]);

  const laidOut = useMemo(() => layoutLineageDag(studio?.dag ?? { nodes: [], edges: [] }), [studio]);
  const canvas = useMemo(() => lineageCanvasSize(laidOut), [laidOut]);
  const highlight = useMemo(
    () => highlightLineageChain(studio?.dag ?? { nodes: [], edges: [] }, ui.selectedNodeId),
    [studio, ui.selectedNodeId],
  );
  const visibleRisks = useMemo(
    () => filterVulnerabilityRows(studio?.vulnerabilities ?? [], ui.riskFilter, ui.query),
    [studio, ui.query, ui.riskFilter],
  );
  const maxAdmiralty = useMemo(() => {
    return (studio?.admiralty_matrix ?? []).reduce(
      (current, cell) => Math.max(current, cell.evidence_count),
      0,
    );
  }, [studio]);
  const nodeById = useMemo(() => {
    const map = new Map(laidOut.map((node) => [node.id, node]));
    return map;
  }, [laidOut]);

  const exportJson = () => {
    if (!studio) {
      return;
    }
    downloadLineageExport(
      formatLineageJson(studio),
      lineageExportFilename(caseId, "json"),
      "application/json",
    );
  };

  const exportCsv = () => {
    downloadLineageExport(
      formatLineageCsv(visibleRisks),
      lineageExportFilename(caseId, "csv"),
      "text/csv",
    );
  };

  return (
    <div className="flex h-full min-h-0 flex-col" data-testid="lineage-studio">
      <div className="border-b px-4 py-3" style={{ borderColor: "var(--border)" }}>
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div>
            <div className="text-[11px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
              Data Lineage & Source Reliability Studio
            </div>
            <div className="mt-1 flex items-center gap-2">
              <h1 className="text-[16px] font-semibold">{studio?.case_name ?? "Lineage"}</h1>
              {studio ? <MarkingPill marking={studio.effective_marking} /> : null}
            </div>
          </div>
          <div className="flex flex-wrap gap-2">
            <button
              type="button"
              className="rounded-[3px] border px-2 py-1 text-[11px]"
              style={{ borderColor: "var(--border)" }}
              onClick={exportJson}
              data-testid="lineage-export-json"
            >
              Export JSON
            </button>
            <button
              type="button"
              className="rounded-[3px] border px-2 py-1 text-[11px]"
              style={{ borderColor: "var(--border)" }}
              onClick={exportCsv}
              data-testid="lineage-export-csv"
            >
              Export CSV
            </button>
          </div>
        </div>
        <div className="mt-3 grid grid-cols-2 gap-2 md:grid-cols-5">
          <TelemetryTile label="Distinct Sources" value={studio?.kpis.source_count ?? 0} testId="kpi-sources" />
          <TelemetryTile
            label="Corroborated Claims"
            value={studio?.kpis.corroborated_count ?? 0}
            testId="kpi-corroborated"
          />
          <TelemetryTile
            label="Single-Source Risk"
            value={studio?.kpis.single_source_count ?? 0}
            testId="kpi-single-source"
            tone="#d4923c"
          />
          <TelemetryTile
            label="AI-Only Risk"
            value={studio?.kpis.ai_only_count ?? 0}
            testId="kpi-ai-only"
            tone="#c45c4a"
          />
          <TelemetryTile
            label="Provenance Mix"
            value={`COL ${studio?.kpis.provenance_mix.collected ?? 0} · EXT ${studio?.kpis.provenance_mix.extracted ?? 0} · ANL ${studio?.kpis.provenance_mix.analyst ?? 0} · AI ${studio?.kpis.provenance_mix.ai ?? 0}`}
            testId="kpi-provenance-mix"
          />
        </div>
        <div
          className="mt-3 flex flex-wrap items-center gap-2 rounded-[3px] border px-3 py-2 text-[12px]"
          style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
          data-testid="lineage-focus-banner"
        >
          <span style={{ color: "var(--text-muted)" }}>
            {ui.focusSelected && selectedEntityId
              ? "Focused on the selected workbench entity"
              : "Showing full case lineage"}
          </span>
          <button
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[11px]"
            style={{
              borderColor: "var(--accent)",
              color: "var(--accent)",
              opacity: selectedEntityId ? 1 : 0.5,
            }}
            disabled={!selectedEntityId}
            onClick={() => patch({ focusSelected: !ui.focusSelected })}
            data-testid="lineage-focus-toggle"
          >
            {ui.focusSelected ? "Full Case Lineage" : "Focus Selected Entity"}
          </button>
        </div>
        <div className="mt-3 flex flex-wrap gap-1">
          {TABS.map((tab) => (
            <button
              key={tab.id}
              type="button"
              className="rounded-[3px] border px-2 py-1 text-[11px]"
              style={{
                borderColor: ui.tab === tab.id ? "var(--accent)" : "var(--border)",
                background: ui.tab === tab.id ? "var(--accent-soft)" : "transparent",
              }}
              onClick={() => patch({ tab: tab.id })}
              data-testid={`lineage-tab-${tab.id}`}
            >
              {tab.label}
            </button>
          ))}
        </div>
      </div>

      {error ? (
        <div className="px-4 py-2 text-[12px]" style={{ color: "var(--danger)" }} data-testid="lineage-error">
          {error}
        </div>
      ) : null}
      {busy ? (
        <div className="px-4 py-2 text-[12px]" style={{ color: "var(--text-muted)" }}>
          Loading lineage…
        </div>
      ) : null}

      <div className="min-h-0 flex-1 overflow-auto p-4">
        {ui.tab === "dag" ? (
          <div data-testid="lineage-dag">
            <svg
              width="100%"
              viewBox={`0 0 ${canvas.width} ${canvas.height}`}
              role="img"
              aria-label="Provenance DAG"
              data-testid="lineage-dag-svg"
            >
              <text x={96} y={18} fontSize="10" fill="currentColor">
                Sources
              </text>
              <text x={340} y={18} fontSize="10" fill="currentColor">
                Evidence
              </text>
              <text x={584} y={18} fontSize="10" fill="currentColor">
                Claims
              </text>
              {(studio?.dag.edges ?? []).map((edge) => {
                const from = nodeById.get(edge.from_id);
                const to = nodeById.get(edge.to_id);
                if (!from || !to) {
                  return null;
                }
                const active =
                  highlight.edgeKeys.size === 0 || highlight.edgeKeys.has(`${edge.from_id}->${edge.to_id}`);
                return (
                  <path
                    key={`${edge.from_id}->${edge.to_id}`}
                    d={bezierPath(
                      from.x + LINEAGE_NODE_WIDTH,
                      from.y + LINEAGE_NODE_HEIGHT / 2,
                      to.x,
                      to.y + LINEAGE_NODE_HEIGHT / 2,
                    )}
                    fill="none"
                    stroke={active ? "var(--accent)" : "var(--border)"}
                    strokeWidth={active ? 1.6 : 1}
                    opacity={active ? 0.9 : 0.25}
                  />
                );
              })}
              {laidOut.map((node) => {
                const active = highlight.nodeIds.size === 0 || highlight.nodeIds.has(node.id);
                return (
                  <g
                    key={node.id}
                    transform={`translate(${node.x}, ${node.y})`}
                    onClick={() => {
                      patch({ selectedNodeId: node.id });
                      if (node.kind === "claim" && node.target_id && node.id.startsWith("ent:")) {
                        onSelectEntity(node.target_id);
                      }
                    }}
                    style={{ cursor: "pointer" }}
                    data-testid={`lineage-node-${node.id}`}
                  >
                    <rect
                      width={LINEAGE_NODE_WIDTH}
                      height={LINEAGE_NODE_HEIGHT}
                      rx={3}
                      fill="var(--bg-1)"
                      stroke={provenanceColor(node.provenance)}
                      opacity={active ? 1 : 0.28}
                    />
                    <text x={8} y={15} fontSize="10" fill="currentColor">
                      {node.label.slice(0, 22)}
                    </text>
                    <text x={8} y={28} fontSize="9" fill="var(--text-muted)">
                      {node.corroboration_grade ?? node.admiralty ?? node.kind}
                    </text>
                  </g>
                );
              })}
            </svg>
          </div>
        ) : null}

        {ui.tab === "triage" ? (
          <div data-testid="lineage-triage">
            <div className="mb-3 flex flex-wrap gap-2">
              {LINEAGE_RISK_FILTERS.map((filter) => (
                <button
                  key={filter.id}
                  type="button"
                  className="rounded-[3px] border px-2 py-1 text-[11px]"
                  style={{
                    borderColor: ui.riskFilter === filter.id ? "var(--accent)" : "var(--border)",
                  }}
                  onClick={() => patch({ riskFilter: filter.id })}
                  data-testid={`lineage-risk-${filter.id}`}
                >
                  {filter.label}
                </button>
              ))}
              <input
                value={ui.query}
                onChange={(event) => patch({ query: event.target.value })}
                placeholder="Filter claims…"
                className="rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
                style={{ borderColor: "var(--border)" }}
                data-testid="lineage-search"
              />
            </div>
            <table className="w-full text-left text-[12px]">
              <thead>
                <tr style={{ color: "var(--text-faint)" }}>
                  <th className="py-1">Claim</th>
                  <th>Grade</th>
                  <th>Sources</th>
                  <th>Provenance</th>
                  <th>Recommendation</th>
                  <th />
                </tr>
              </thead>
              <tbody>
                {visibleRisks.map((row) => (
                  <tr key={`${row.target_kind}:${row.target_id}`} data-testid={`lineage-risk-row-${row.target_id}`}>
                    <td className="py-1">
                      <div>{row.label}</div>
                      <div className="text-[10px]" style={{ color: "var(--text-faint)" }}>
                        {row.target_kind}
                      </div>
                    </td>
                    <td>{row.corroboration_grade}</td>
                    <td className="mono">{row.distinct_source_count}</td>
                    <td>
                      <ProvenanceBadge provenance={row.provenance} />
                    </td>
                    <td>{row.recommendation}</td>
                    <td className="whitespace-nowrap">
                      {row.target_kind === "entity" ? (
                        <>
                          <button
                            type="button"
                            className="mr-1 rounded-[3px] border px-1.5 py-0.5 text-[10px]"
                            style={{ borderColor: "var(--border)" }}
                            onClick={() => {
                              onSelectEntity(row.target_id);
                              onOpenObjectExplorer?.(row.target_id);
                            }}
                          >
                            Explorer
                          </button>
                          <button
                            type="button"
                            className="rounded-[3px] border px-1.5 py-0.5 text-[10px]"
                            style={{ borderColor: "var(--border)" }}
                            onClick={() => onOpenInGraph(row.target_id)}
                          >
                            Graph
                          </button>
                        </>
                      ) : null}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        ) : null}

        {ui.tab === "admiralty" ? (
          <div className="grid gap-4 lg:grid-cols-[minmax(0,1fr)_minmax(0,1fr)]" data-testid="lineage-admiralty">
            <div>
              <div className="mb-2 flex items-center gap-2 text-[12px]">
                <span>NATO Admiralty 6×6</span>
                <span
                  className="rounded-[2px] px-1.5 py-0.5 text-[10px]"
                  style={{ background: "var(--bg-2)", color: "var(--text-muted)" }}
                  data-testid="lineage-unrated"
                >
                  Unrated {studio?.unrated_evidence_count ?? 0}
                </span>
              </div>
              <div className="grid grid-cols-7 gap-1 text-center text-[10px]">
                <div />
                {[1, 2, 3, 4, 5, 6].map((digit) => (
                  <div key={digit} className="mono" style={{ color: "var(--text-faint)" }}>
                    {digit}
                  </div>
                ))}
                {["A", "B", "C", "D", "E", "F"].map((letter) => (
                  <div key={letter} className="contents">
                    <div className="mono self-center" style={{ color: "var(--text-faint)" }}>
                      {letter}
                    </div>
                    {[1, 2, 3, 4, 5, 6].map((digit) => {
                      const cell = studio?.admiralty_matrix.find(
                        (item) => item.reliability === letter && item.credibility === digit,
                      );
                      const count = cell?.evidence_count ?? 0;
                      return (
                        <div
                          key={`${letter}${digit}`}
                          className="rounded-[2px] border py-2 mono"
                          style={{
                            borderColor: "var(--border)",
                            background: admiraltyHeat(count, maxAdmiralty),
                          }}
                          title={`${letter}${digit}: ${count} evidence, ${cell?.entity_support_count ?? 0} entities`}
                          data-testid={`admiralty-${letter}${digit}`}
                        >
                          {count}
                        </div>
                      );
                    })}
                  </div>
                ))}
              </div>
            </div>
            <div>
              <div className="mb-2 text-[12px]">Source Concentration</div>
              <table className="w-full text-left text-[12px]" data-testid="lineage-source-profiles">
                <thead>
                  <tr style={{ color: "var(--text-faint)" }}>
                    <th className="py-1">Source</th>
                    <th>Evidence</th>
                    <th>Entities</th>
                    <th>Share</th>
                    <th>Admiralty</th>
                  </tr>
                </thead>
                <tbody>
                  {(studio?.source_profiles ?? []).map((profile) => (
                    <tr key={profile.source}>
                      <td className="py-1">{profile.source}</td>
                      <td className="mono">{profile.evidence_count}</td>
                      <td className="mono">{profile.supported_entities}</td>
                      <td className="mono">{profile.share_pct.toFixed(1)}%</td>
                      <td className="mono">{profile.dominant_admiralty ?? "—"}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        ) : null}
      </div>
    </div>
  );
}
