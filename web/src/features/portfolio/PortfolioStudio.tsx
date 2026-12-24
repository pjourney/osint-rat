import { useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import type {
  Marking,
  PortfolioCaseRow,
  PortfolioMatrixView,
  PortfolioSharedHotspot,
  PortfolioSortKey,
} from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import {
  DEFAULT_PORTFOLIO_FILTERS,
  PORTFOLIO_SORT_KEYS,
  PRESSURE_BAND_HELP,
  PRESSURE_FORMULA,
  downloadPortfolioExport,
  heatmapIntensity,
  overlapLookup,
  portfolioExportCsv,
  portfolioExportJson,
  preparePortfolioCases,
  provenanceTotal,
  type PortfolioFilters,
  type PortfolioTab,
} from "./portfolioState";

type Props = {
  client: ApiClient;
  maxMarking: Marking;
  onOpenCase: (caseId: string) => void;
  onTriageAlerts: (caseId: string) => void;
  onReviewProposals: (caseId: string) => void;
  onOpenBridgeMatrix: (caseId: string) => void;
  onFocusHotspot: (caseId: string, kind: string, value: string) => void;
};

const TABS: Array<{ id: PortfolioTab; label: string }> = [
  { id: "matrix", label: "Operations Matrix" },
  { id: "overlap", label: "Cross-Case Overlap Heatmap" },
  { id: "posture", label: "TLP & Governance Posture" },
];

export function PortfolioStudio({
  client,
  maxMarking,
  onOpenCase,
  onTriageAlerts,
  onReviewProposals,
  onOpenBridgeMatrix,
  onFocusHotspot,
}: Props) {
  const [view, setView] = useState<PortfolioMatrixView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [tab, setTab] = useState<PortfolioTab>("matrix");
  const [filters, setFilters] = useState<PortfolioFilters>(DEFAULT_PORTFOLIO_FILTERS);
  const [sortKey, setSortKey] = useState<PortfolioSortKey>("risk");
  const [hoverCell, setHoverCell] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    const controller = new AbortController();
    setBusy(true);
    setError(null);
    void client
      .portfolioMatrix({
        maxMarking,
        sort: sortKey,
        signal: controller.signal,
      })
      .then((payload) => {
        if (!cancelled) {
          setView(payload);
        }
      })
      .catch((err: unknown) => {
        if (!cancelled && !(err instanceof DOMException && err.name === "AbortError")) {
          setError(err instanceof Error ? err.message : "failed to load portfolio matrix");
        }
      })
      .finally(() => {
        if (!cancelled) {
          setBusy(false);
        }
      });
    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [client, maxMarking, sortKey]);

  const cases = useMemo(() => {
    if (!view) {
      return [];
    }
    return preparePortfolioCases(view, filters, sortKey);
  }, [filters, sortKey, view]);

  const overlap = useMemo(() => overlapLookup(view?.overlap_matrix ?? []), [view]);

  const exportJson = () => {
    if (!view) {
      return;
    }
    downloadPortfolioExport(
      portfolioExportJson(view, cases),
      "portfolio-matrix.json",
      "application/json",
    );
  };

  const exportCsv = () => {
    downloadPortfolioExport(portfolioExportCsv(cases), "portfolio-matrix.csv", "text/csv;charset=utf-8");
  };

  return (
    <div className="scroll-thin h-full overflow-auto p-4 animate-fade-rise" data-testid="portfolio-studio">
      <header className="mb-4 flex flex-wrap items-end justify-between gap-3">
        <div>
          <div
            className="text-[10px] font-semibold uppercase tracking-[0.16em]"
            style={{ color: "var(--text-faint)" }}
          >
            Multi-Case Operations
          </div>
          <h1 className="mt-1 text-[20px] font-semibold tracking-tight">Portfolio Operations Studio</h1>
          <p className="mt-1 max-w-3xl text-[12px]" style={{ color: "var(--text-muted)" }}>
            Store-wide case health, pairwise entity overlap, TLP posture, SHA-256 audit integrity,
            AI proposal backlog, and watchlist pressure under the active TLP ceiling.
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <MarkingPill marking={maxMarking} />
          <button
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)" }}
            onClick={exportJson}
            data-testid="portfolio-export-json"
          >
            Export JSON
          </button>
          <button
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)" }}
            onClick={exportCsv}
            data-testid="portfolio-export-csv"
          >
            Export CSV
          </button>
        </div>
      </header>

      {error && (
        <div
          className="mb-3 rounded-[3px] border px-3 py-2 text-[12px]"
          style={{ borderColor: "var(--danger)", color: "var(--danger)" }}
          data-testid="portfolio-error"
        >
          {error}
        </div>
      )}

      {view && <KpiRibbon view={view} />}

      <div className="mb-3 flex flex-wrap gap-1" data-testid="portfolio-tabs">
        {TABS.map((item) => (
          <button
            key={item.id}
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[11px]"
            style={{
              borderColor: tab === item.id ? "var(--accent)" : "var(--border)",
              background: tab === item.id ? "var(--accent-soft)" : "transparent",
            }}
            onClick={() => setTab(item.id)}
            data-testid={`portfolio-tab-${item.id}`}
          >
            {item.label}
          </button>
        ))}
      </div>

      <section
        className="mb-4 flex flex-wrap items-center gap-2 rounded-[3px] border px-3 py-2"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      >
        <input
          type="search"
          placeholder="Filter cases…"
          value={filters.search}
          onChange={(event) => setFilters({ ...filters, search: event.target.value })}
          className="min-w-[12rem] flex-1 rounded-[3px] border px-2 py-1.5 text-[12px]"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)", color: "var(--text)" }}
          data-testid="portfolio-search"
        />
        <select
          value={filters.pressure}
          onChange={(event) =>
            setFilters({
              ...filters,
              pressure: event.target.value as PortfolioFilters["pressure"],
            })
          }
          className="rounded-[3px] border px-2 py-1.5 text-[12px]"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)", color: "var(--text)" }}
          data-testid="portfolio-pressure-filter"
        >
          <option value="all">All pressure</option>
          <option value="critical">Critical</option>
          <option value="elevated">Elevated</option>
          <option value="nominal">Nominal</option>
        </select>
        <select
          value={filters.audit}
          onChange={(event) =>
            setFilters({
              ...filters,
              audit: event.target.value as PortfolioFilters["audit"],
            })
          }
          className="rounded-[3px] border px-2 py-1.5 text-[12px]"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)", color: "var(--text)" }}
          data-testid="portfolio-audit-filter"
        >
          <option value="all">All audit</option>
          <option value="broken">Broken chains</option>
        </select>
        <select
          value={sortKey}
          onChange={(event) => setSortKey(event.target.value as PortfolioSortKey)}
          className="rounded-[3px] border px-2 py-1.5 text-[12px]"
          style={{ borderColor: "var(--border)", background: "var(--bg-2)", color: "var(--text)" }}
          data-testid="portfolio-sort"
        >
          {PORTFOLIO_SORT_KEYS.map((key) => (
            <option key={key} value={key}>
              Sort: {key}
            </option>
          ))}
        </select>
      </section>

      {busy && !view && (
        <div className="text-[12px]" style={{ color: "var(--text-muted)" }}>
          Loading portfolio matrix…
        </div>
      )}

      {view && tab === "matrix" && (
        <OperationsTable
          cases={cases}
          onOpenCase={onOpenCase}
          onTriageAlerts={onTriageAlerts}
          onReviewProposals={onReviewProposals}
        />
      )}
      {view && tab === "overlap" && (
        <OverlapPanel
          cases={cases}
          overlap={overlap}
          hotspots={view.shared_hotspots}
          hoverCell={hoverCell}
          onHover={setHoverCell}
          onOpenBridgeMatrix={onOpenBridgeMatrix}
          onFocusHotspot={onFocusHotspot}
        />
      )}
      {view && tab === "posture" && <PosturePanel view={view} cases={cases} />}
    </div>
  );
}

function KpiRibbon({ view }: { view: PortfolioMatrixView }) {
  const verified = view.totals.audit_chains_valid;
  const visible = view.totals.visible_cases;
  return (
    <section
      className="mb-4 grid grid-cols-2 gap-2 md:grid-cols-3 xl:grid-cols-5"
      data-testid="portfolio-kpi-strip"
    >
      <Kpi
        label="Visible Cases"
        value={visible}
        hint={view.redacted_case_count > 0 ? `${view.redacted_case_count} redacted` : undefined}
      />
      <Kpi
        label="Entities & Bridges"
        value={`${view.totals.total_entities} / ${view.totals.shared_entity_bridges}`}
      />
      <Kpi
        label="Pending AI Review"
        value={view.totals.total_pending_proposals}
        tone={view.totals.total_pending_proposals > 0 ? "warn" : "ok"}
      />
      <Kpi
        label="Active Alerts"
        value={view.totals.total_active_alerts}
        tone={view.totals.total_active_alerts > 0 ? "warn" : "ok"}
      />
      <Kpi
        label="Audit-Chain Integrity"
        value={`${verified}/${visible} Verified`}
        tone={view.totals.audit_chains_broken > 0 ? "danger" : "ok"}
      />
    </section>
  );
}

function Kpi({
  label,
  value,
  hint,
  tone = "ok",
}: {
  label: string;
  value: string | number;
  hint?: string;
  tone?: "ok" | "warn" | "danger";
}) {
  const color =
    tone === "danger" ? "var(--danger)" : tone === "warn" ? "var(--warning, #d4a017)" : "var(--text)";
  return (
    <div
      className="rounded-[3px] border px-3 py-2"
      style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
    >
      <div className="text-[10px] uppercase tracking-[0.12em]" style={{ color: "var(--text-faint)" }}>
        {label}
      </div>
      <div className="mt-1 text-[16px] font-semibold" style={{ color }}>
        {value}
      </div>
      {hint && (
        <div className="text-[10px]" style={{ color: "var(--text-muted)" }} data-testid="portfolio-redacted-badge">
          {hint}
        </div>
      )}
    </div>
  );
}

function OperationsTable({
  cases,
  onOpenCase,
  onTriageAlerts,
  onReviewProposals,
}: {
  cases: PortfolioCaseRow[];
  onOpenCase: (caseId: string) => void;
  onTriageAlerts: (caseId: string) => void;
  onReviewProposals: (caseId: string) => void;
}) {
  return (
    <div className="overflow-auto rounded-[3px] border" style={{ borderColor: "var(--border)" }}>
      <table className="w-full min-w-[960px] text-left text-[12px]" data-testid="portfolio-matrix-table">
        <thead style={{ background: "var(--bg-1)", color: "var(--text-faint)" }}>
          <tr>
            <th className="px-2 py-2 font-medium">Case</th>
            <th className="px-2 py-2 font-medium">TLP</th>
            <th className="px-2 py-2 font-medium">E / L / Ev</th>
            <th className="px-2 py-2 font-medium">Provenance</th>
            <th className="px-2 py-2 font-medium">AI</th>
            <th className="px-2 py-2 font-medium">Alerts</th>
            <th className="px-2 py-2 font-medium">Audit</th>
            <th className="px-2 py-2 font-medium">Pressure</th>
            <th className="px-2 py-2 font-medium">Actions</th>
          </tr>
        </thead>
        <tbody>
          {cases.map((row) => (
            <tr key={row.case_id} className="border-t" style={{ borderColor: "var(--border)" }}>
              <td className="px-2 py-2">{row.case_name}</td>
              <td className="px-2 py-2">
                <MarkingPill marking={row.marking as Marking} />
              </td>
              <td className="px-2 py-2 mono">
                {row.entities} / {row.links} / {row.evidence}
              </td>
              <td className="px-2 py-2">
                <ProvenanceBar row={row} />
              </td>
              <td className="px-2 py-2 mono">{row.pending_proposals}</td>
              <td className="px-2 py-2 mono">{row.active_alerts}</td>
              <td className="px-2 py-2">
                <span
                  className="rounded-[2px] px-1.5 py-0.5 text-[10px]"
                  style={{
                    background: row.audit_chain_ok ? "var(--accent-soft)" : "rgba(180,40,40,0.18)",
                    color: row.audit_chain_ok ? "var(--accent)" : "var(--danger)",
                  }}
                >
                  {row.audit_chain_ok ? "SHA-256 OK" : "BROKEN"}
                </span>
              </td>
              <td className="px-2 py-2">
                <span className="mono">{row.pressure_score}</span>{" "}
                <span className="uppercase text-[10px]">{row.pressure_band}</span>
              </td>
              <td className="px-2 py-2">
                <div className="flex flex-wrap gap-1">
                  <ActionButton label="Open Case" onClick={() => onOpenCase(row.case_id)} />
                  <ActionButton label="Triage Alerts" onClick={() => onTriageAlerts(row.case_id)} />
                  <ActionButton label="Review AI Queue" onClick={() => onReviewProposals(row.case_id)} />
                </div>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <p className="px-2 py-2 text-[10px]" style={{ color: "var(--text-faint)" }}>
        {PRESSURE_FORMULA}. {PRESSURE_BAND_HELP}.
      </p>
    </div>
  );
}

function ProvenanceBar({ row }: { row: PortfolioCaseRow }) {
  const total = provenanceTotal(row) || 1;
  const mix = row.provenance_mix;
  const segments = [
    { key: "COL", value: mix.collected, color: "var(--accent)" },
    { key: "EXT", value: mix.extracted, color: "#6aa84f" },
    { key: "ANL", value: mix.analyst, color: "#c9a227" },
    { key: "AI", value: mix.ai, color: "#a64d79" },
  ];
  return (
    <div>
      <div className="flex h-2 overflow-hidden rounded-[2px]" style={{ background: "var(--bg-2)" }}>
        {segments.map((segment) => (
          <div
            key={segment.key}
            style={{ width: `${(segment.value / total) * 100}%`, background: segment.color }}
            title={`${segment.key} ${segment.value}`}
          />
        ))}
      </div>
      <div className="mt-1 flex gap-1 text-[9px] mono" style={{ color: "var(--text-faint)" }}>
        {segments.map((segment) => (
          <span key={segment.key}>
            {segment.key} {segment.value}
          </span>
        ))}
      </div>
    </div>
  );
}

function ActionButton({ label, onClick }: { label: string; onClick: () => void }) {
  return (
    <button
      type="button"
      className="rounded-[3px] border px-1.5 py-0.5 text-[10px]"
      style={{ borderColor: "var(--border)" }}
      onClick={onClick}
    >
      {label}
    </button>
  );
}

function OverlapPanel({
  cases,
  overlap,
  hotspots,
  hoverCell,
  onHover,
  onOpenBridgeMatrix,
  onFocusHotspot,
}: {
  cases: PortfolioCaseRow[];
  overlap: Map<string, { shared_entity_count: number; jaccard_score: number; top_shared_kinds: string[] }>;
  hotspots: PortfolioSharedHotspot[];
  hoverCell: string | null;
  onHover: (key: string | null) => void;
  onOpenBridgeMatrix: (caseId: string) => void;
  onFocusHotspot: (caseId: string, kind: string, value: string) => void;
}) {
  const hovered = hoverCell ? overlap.get(hoverCell) : null;
  return (
    <div className="grid gap-4 xl:grid-cols-[minmax(0,1.2fr)_minmax(0,1fr)]">
      <div className="overflow-auto rounded-[3px] border p-3" style={{ borderColor: "var(--border)" }}>
        <div className="mb-2 text-[11px] uppercase tracking-[0.12em]" style={{ color: "var(--text-faint)" }}>
          Pairwise overlap
        </div>
        <table className="text-[11px]" data-testid="portfolio-heatmap">
          <thead>
            <tr>
              <th />
              {cases.map((col) => (
                <th key={col.case_id} className="px-1 py-1 font-medium">
                  {col.case_name}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {cases.map((row) => (
              <tr key={row.case_id}>
                <th className="px-1 py-1 text-left font-medium">{row.case_name}</th>
                {cases.map((col) => {
                  const key = `${row.case_id}::${col.case_id}`;
                  const cell = overlap.get(key);
                  const intensity = heatmapIntensity(cell?.jaccard_score ?? 0);
                  return (
                    <td key={col.case_id} className="p-0.5">
                      <button
                        type="button"
                        className="h-8 w-10 rounded-[2px] text-[10px] mono"
                        style={{
                          background: `rgba(45, 114, 210, ${0.12 + intensity * 0.75})`,
                          color: "var(--text)",
                        }}
                        title={`${cell?.shared_entity_count ?? 0} shared · Jaccard ${(cell?.jaccard_score ?? 0).toFixed(3)}`}
                        onMouseEnter={() => onHover(key)}
                        onMouseLeave={() => onHover(null)}
                        onClick={() => onHover(key)}
                        data-testid={`portfolio-heat-${row.case_id}-${col.case_id}`}
                      >
                        {cell?.shared_entity_count ?? 0}
                      </button>
                    </td>
                  );
                })}
              </tr>
            ))}
          </tbody>
        </table>
        {hovered && (
          <div className="mt-2 text-[11px]" data-testid="portfolio-heat-detail" style={{ color: "var(--text-muted)" }}>
            {hovered.shared_entity_count} shared · Jaccard {hovered.jaccard_score.toFixed(3)}
            {hovered.top_shared_kinds.length > 0 ? ` · ${hovered.top_shared_kinds.join(", ")}` : ""}
          </div>
        )}
      </div>
      <div className="overflow-auto rounded-[3px] border" style={{ borderColor: "var(--border)" }}>
        <div className="border-b px-3 py-2 text-[11px] uppercase tracking-[0.12em]" style={{ borderColor: "var(--border)", color: "var(--text-faint)" }}>
          Shared Entity Hotspots
        </div>
        <table className="w-full text-left text-[12px]" data-testid="portfolio-hotspots">
          <thead style={{ color: "var(--text-faint)" }}>
            <tr>
              <th className="px-2 py-2 font-medium">Kind</th>
              <th className="px-2 py-2 font-medium">Value</th>
              <th className="px-2 py-2 font-medium">Cases</th>
              <th className="px-2 py-2 font-medium">Pivot</th>
            </tr>
          </thead>
          <tbody>
            {hotspots.map((hotspot) => (
              <tr key={`${hotspot.kind}:${hotspot.value}`} className="border-t" style={{ borderColor: "var(--border)" }}>
                <td className="px-2 py-2">{hotspot.kind}</td>
                <td className="px-2 py-2 mono">{hotspot.value}</td>
                <td className="px-2 py-2 mono">{hotspot.case_count}</td>
                <td className="px-2 py-2">
                  <div className="flex flex-wrap gap-1">
                    <ActionButton
                      label="Bridge Matrix"
                      onClick={() => onOpenBridgeMatrix(hotspot.case_ids[0] ?? "")}
                    />
                    <ActionButton
                      label="Focus Entity"
                      onClick={() =>
                        onFocusHotspot(hotspot.case_ids[0] ?? "", hotspot.kind, hotspot.value)
                      }
                    />
                  </div>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}

function PosturePanel({ view, cases }: { view: PortfolioMatrixView; cases: PortfolioCaseRow[] }) {
  const maxCases = Math.max(1, ...view.tlp_distribution.map((bucket) => bucket.case_count));
  const mix = cases.reduce(
    (acc, row) => ({
      collected: acc.collected + row.provenance_mix.collected,
      extracted: acc.extracted + row.provenance_mix.extracted,
      analyst: acc.analyst + row.provenance_mix.analyst,
      ai: acc.ai + row.provenance_mix.ai,
    }),
    { collected: 0, extracted: 0, analyst: 0, ai: 0 },
  );
  return (
    <div className="grid gap-4 md:grid-cols-2" data-testid="portfolio-posture">
      <section className="rounded-[3px] border p-3" style={{ borderColor: "var(--border)" }}>
        <div className="mb-2 text-[11px] uppercase tracking-[0.12em]" style={{ color: "var(--text-faint)" }}>
          TLP distribution
        </div>
        {view.tlp_distribution.map((bucket) => (
          <div key={bucket.marking} className="mb-2">
            <div className="mb-1 flex justify-between text-[11px]">
              <span>{bucket.marking}</span>
              <span className="mono">
                {bucket.case_count} cases · {bucket.entity_count} entities
              </span>
            </div>
            <div className="h-2 rounded-[2px]" style={{ background: "var(--bg-2)" }}>
              <div
                className="h-2 rounded-[2px]"
                style={{
                  width: `${(bucket.case_count / maxCases) * 100}%`,
                  background: "var(--accent)",
                }}
              />
            </div>
          </div>
        ))}
      </section>
      <section className="rounded-[3px] border p-3" style={{ borderColor: "var(--border)" }}>
        <div className="mb-2 text-[11px] uppercase tracking-[0.12em]" style={{ color: "var(--text-faint)" }}>
          Provenance mix & audit health
        </div>
        <div className="text-[12px]">
          COL {mix.collected} · EXT {mix.extracted} · ANL {mix.analyst} · AI {mix.ai}
        </div>
        <div className="mt-3 text-[12px]">
          Audit chains verified {view.totals.audit_chains_valid} / {view.totals.visible_cases}
          {view.totals.audit_chains_broken > 0 ? ` · ${view.totals.audit_chains_broken} broken` : ""}
        </div>
        <p className="mt-3 text-[11px]" style={{ color: "var(--text-muted)" }}>
          {PRESSURE_FORMULA}. {PRESSURE_BAND_HELP}.
        </p>
      </section>
    </div>
  );
}
