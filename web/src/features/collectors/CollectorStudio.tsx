import { useCallback, useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import type {
  CollectorStudioView,
  Marking,
  SidecarManifestValidationReport,
} from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import { formatTimestamp } from "../../lib/format";
import {
  COLLECTOR_CEILING_OPTIONS,
  COLLECTOR_KIND_OPTIONS,
  collectorCatalogExportFilename,
  createInitialCollectorUiState,
  downloadCollectorCatalogExport,
  filterCollectorRows,
  filterCompatibilityRows,
  formatCollectorCatalogCsv,
  formatCollectorCatalogJson,
  patchCollectorUiState,
  safetyInvariantRows,
  sampleManifestFor,
  uniqueCollectorKinds,
  validationTone,
  type CollectorStudioTab,
  type CollectorStudioUiState,
} from "./collectorState";

type Props = {
  client: ApiClient;
  caseId?: string | null;
  caseMarking?: Marking;
  onOpenPlaybooks?: () => void;
};

const TABS: Array<{ id: CollectorStudioTab; label: string }> = [
  { id: "catalog", label: "Passive Catalog & Compatibility Matrix" },
  { id: "policy", label: "Policy & Safety Posture" },
  { id: "validator", label: "Sidecar Manifest Dry-Run Validator" },
];

export function CollectorStudio({
  client,
  caseId = null,
  caseMarking = "unmarked",
  onOpenPlaybooks,
}: Props) {
  const [ui, setUi] = useState<CollectorStudioUiState>(() =>
    createInitialCollectorUiState(caseMarking),
  );
  const [view, setView] = useState<CollectorStudioView | null>(null);
  const [report, setReport] = useState<SidecarManifestValidationReport | null>(null);
  const [busy, setBusy] = useState(false);
  const [validateBusy, setValidateBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const patch = useCallback((partial: Partial<CollectorStudioUiState>) => {
    setUi((current) => patchCollectorUiState(current, partial));
  }, []);

  const reload = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const next = await client.getCollectorStudio({
        investigationId: caseId ?? undefined,
        maxMarking: ui.maxMarking || undefined,
      });
      setView(next);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to load collector studio");
    } finally {
      setBusy(false);
    }
  }, [caseId, client, ui.maxMarking]);

  useEffect(() => {
    void reload();
  }, [reload]);

  const visibleRows = useMemo(
    () => filterCollectorRows(view?.collectors ?? [], ui),
    [ui, view],
  );
  const visibleMatrix = useMemo(
    () => filterCompatibilityRows(view?.compatibility ?? [], ui.kindFilter),
    [ui.kindFilter, view],
  );
  const kinds = useMemo(
    () => uniqueCollectorKinds(view?.collectors ?? []),
    [view],
  );

  const exportCatalog = (format: "csv" | "json") => {
    const filename = collectorCatalogExportFilename(format);
    if (format === "csv") {
      downloadCollectorCatalogExport(
        formatCollectorCatalogCsv(visibleRows),
        filename,
        "text/csv;charset=utf-8",
      );
      return;
    }
    downloadCollectorCatalogExport(
      formatCollectorCatalogJson(visibleRows),
      filename,
      "application/json;charset=utf-8",
    );
  };

  const validateManifest = async () => {
    setValidateBusy(true);
    setError(null);
    try {
      const next = await client.validateCollectorManifest({
        format: ui.manifestFormat,
        manifestText: ui.manifestText,
      });
      setReport(next);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Manifest validation failed");
    } finally {
      setValidateBusy(false);
    }
  };

  return (
    <div className="flex h-full min-h-0 flex-col animate-fade-rise" data-testid="collector-studio">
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
            Collector & Sidecar Registry Studio
          </h2>
          <p className="mt-0.5 text-[12px]" style={{ color: "var(--text-muted)" }}>
            Inspect built-in passive collectors, refused active sidecars, and dry-run
            manifests — zero execution and zero writeback.
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {caseMarking !== "unmarked" ? <MarkingPill marking={caseMarking} /> : null}
          <label className="flex flex-col gap-0.5 text-[10px]" style={{ color: "var(--text-faint)" }}>
            TLP ceiling
            <select
              className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
              style={{ borderColor: "var(--border)", color: "var(--text)" }}
              value={ui.maxMarking}
              onChange={(event) => patch({ maxMarking: event.target.value as Marking | "" })}
              data-testid="collector-ceiling"
            >
              <option value="">Case default</option>
              {COLLECTOR_CEILING_OPTIONS.map((marking) => (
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
              void reload();
            }}
          >
            Refresh
          </button>
        </div>
      </header>

      <div className="flex flex-wrap gap-1 border-b px-4 py-2" style={{ borderColor: "var(--border)" }}>
        {TABS.map((tab) => (
          <button
            key={tab.id}
            type="button"
            className="rounded-[3px] px-2.5 py-1 text-[11px]"
            style={{
              background: ui.tab === tab.id ? "var(--accent)" : "transparent",
              color: ui.tab === tab.id ? "#f4f8ff" : "var(--text-muted)",
            }}
            onClick={() => patch({ tab: tab.id })}
            data-testid={`collector-tab-${tab.id}`}
          >
            {tab.label}
          </button>
        ))}
      </div>

      {error ? (
        <div className="px-4 py-2 text-[12px]" style={{ color: "var(--danger, #d36b6b)" }}>
          {error}
        </div>
      ) : null}

      <div className="min-h-0 flex-1 overflow-auto px-4 py-3">
        {ui.tab === "catalog" ? (
          <CatalogTab
            busy={busy}
            view={view}
            ui={ui}
            kinds={kinds}
            rows={visibleRows}
            matrix={visibleMatrix}
            onPatch={patch}
            onExport={exportCatalog}
            onOpenPlaybooks={onOpenPlaybooks}
          />
        ) : null}
        {ui.tab === "policy" ? <PolicyTab view={view} /> : null}
        {ui.tab === "validator" ? (
          <ValidatorTab
            ui={ui}
            report={report}
            busy={validateBusy}
            onPatch={patch}
            onValidate={() => {
              void validateManifest();
            }}
          />
        ) : null}
      </div>
    </div>
  );
}

function CatalogTab({
  busy,
  view,
  ui,
  kinds,
  rows,
  matrix,
  onPatch,
  onExport,
  onOpenPlaybooks,
}: {
  busy: boolean;
  view: CollectorStudioView | null;
  ui: CollectorStudioUiState;
  kinds: string[];
  rows: ReturnType<typeof filterCollectorRows>;
  matrix: ReturnType<typeof filterCompatibilityRows>;
  onPatch: (partial: Partial<CollectorStudioUiState>) => void;
  onExport: (format: "csv" | "json") => void;
  onOpenPlaybooks?: () => void;
}) {
  const kpis = view?.kpis;
  return (
    <div className="flex flex-col gap-3">
      <div className="grid gap-2 md:grid-cols-4" data-testid="collector-kpis">
        <Kpi label="Built-in passive" value={kpis?.builtin_passive_collector_count ?? "—"} />
        <Kpi label="Entity kinds" value={kpis?.supported_entity_kinds_count ?? "—"} />
        <Kpi
          label="Custom sidecars"
          value={
            kpis
              ? `${kpis.custom_sidecar_admitted} admitted / ${kpis.custom_sidecar_refused} refused`
              : "—"
          }
        />
        <Kpi
          label="Case snapshots"
          value={kpis?.case_snapshot_count ?? (view?.investigation_id ? 0 : "—")}
        />
      </div>

      <div className="flex flex-wrap items-center gap-2">
        <input
          className="min-w-[180px] flex-1 rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
          style={{ borderColor: "var(--border)", color: "var(--text)" }}
          placeholder="Search collectors"
          value={ui.search}
          onChange={(event) => onPatch({ search: event.target.value })}
          data-testid="collector-search"
        />
        <select
          className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)", color: "var(--text)" }}
          value={ui.kindFilter}
          onChange={(event) => onPatch({ kindFilter: event.target.value })}
          data-testid="collector-kind-filter"
        >
          <option value="">All kinds</option>
          {(kinds.length > 0 ? kinds : [...COLLECTOR_KIND_OPTIONS]).map((kind) => (
            <option key={kind} value={kind}>
              {kind}
            </option>
          ))}
        </select>
        {(["", "built_in", "custom_sidecar"] as const).map((tier) => (
          <button
            key={tier || "all"}
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[11px]"
            style={{
              borderColor: "var(--border)",
              background: ui.tierFilter === tier ? "var(--bg-2, var(--bg-1))" : "transparent",
              color: "var(--text-muted)",
            }}
            onClick={() => onPatch({ tierFilter: tier })}
          >
            {tier === "" ? "All tiers" : tier === "built_in" ? "Built-in" : "Custom sidecar"}
          </button>
        ))}
        <button
          type="button"
          className="rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
          onClick={() => onExport("json")}
        >
          Export JSON
        </button>
        <button
          type="button"
          className="rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
          onClick={() => onExport("csv")}
        >
          Export CSV
        </button>
        {onOpenPlaybooks ? (
          <button
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--accent)", color: "var(--accent)" }}
            onClick={onOpenPlaybooks}
            data-testid="collector-open-playbooks"
          >
            Open Playbooks
          </button>
        ) : null}
      </div>

      <div className="overflow-auto rounded-[3px] border" style={{ borderColor: "var(--border)" }}>
        <table className="w-full text-left text-[12px]" data-testid="collector-table">
          <thead style={{ color: "var(--text-faint)" }}>
            <tr>
              <th className="px-2 py-1.5 font-medium">Collector</th>
              <th className="px-2 py-1.5 font-medium">Tier</th>
              <th className="px-2 py-1.5 font-medium">Mode</th>
              <th className="px-2 py-1.5 font-medium">Kinds</th>
              <th className="px-2 py-1.5 font-medium">Coverage</th>
            </tr>
          </thead>
          <tbody>
            {busy && rows.length === 0 ? (
              <tr>
                <td className="px-2 py-3" colSpan={5} style={{ color: "var(--text-muted)" }}>
                  Loading collector registry…
                </td>
              </tr>
            ) : null}
            {rows.map((row) => (
              <tr key={row.id} className="border-t" style={{ borderColor: "var(--border)" }}>
                <td className="px-2 py-1.5">
                  <div className="flex items-center gap-2">
                    <span className="font-medium">{row.name}</span>
                    <ProvenanceBadge provenance={row.provenance} />
                    <span
                      className="rounded-[2px] px-1.5 py-[1px] text-[10px] font-semibold"
                      style={{
                        background: row.admitted ? "rgba(35,133,81,0.16)" : "rgba(180,60,60,0.16)",
                        color: row.admitted ? "#3d9b6a" : "#d36b6b",
                      }}
                    >
                      {row.admitted ? "PASSIVE" : "REFUSED"}
                    </span>
                  </div>
                  <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                    {row.id} · {row.description}
                  </div>
                  {row.refusal_reason ? (
                    <div className="text-[11px]" style={{ color: "#d36b6b" }}>
                      {row.refusal_reason}
                    </div>
                  ) : null}
                </td>
                <td className="px-2 py-1.5">{row.source_tier}</td>
                <td className="px-2 py-1.5">{row.mode}</td>
                <td className="px-2 py-1.5">
                  <div className="flex flex-wrap gap-1">
                    {row.supported_entity_kinds.map((kind) => (
                      <span
                        key={kind}
                        className="rounded-[2px] border px-1.5 py-[1px] text-[10px]"
                        style={{ borderColor: "var(--border)" }}
                      >
                        {kind}
                      </span>
                    ))}
                  </div>
                </td>
                <td className="px-2 py-1.5">
                  {row.snapshot_count ?? "—"}
                  {row.latest_captured_at ? (
                    <div className="text-[10px]" style={{ color: "var(--text-faint)" }}>
                      {formatTimestamp(row.latest_captured_at)}
                    </div>
                  ) : null}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>

      <section>
        <h3 className="mb-2 text-[12px] font-semibold">Entity-kind compatibility matrix</h3>
        <div className="grid gap-2 md:grid-cols-2" data-testid="collector-matrix">
          {matrix.map((row) => (
            <div
              key={row.entity_kind}
              className="rounded-[3px] border px-3 py-2"
              style={{ borderColor: "var(--border)" }}
            >
              <div className="text-[11px] font-semibold uppercase tracking-wide">{row.entity_kind}</div>
              <div className="mt-1 flex flex-wrap gap-1">
                {row.collector_ids.map((id) => (
                  <span
                    key={id}
                    className="rounded-[2px] border px-1.5 py-[1px] text-[10px]"
                    style={{ borderColor: "var(--border)" }}
                  >
                    {id}
                  </span>
                ))}
              </div>
            </div>
          ))}
        </div>
      </section>
    </div>
  );
}

function PolicyTab({ view }: { view: CollectorStudioView | null }) {
  return (
    <div className="grid gap-2" data-testid="collector-policy">
      {safetyInvariantRows(view).map((row) => (
        <div
          key={row.id}
          className="flex items-start justify-between gap-3 rounded-[3px] border px-3 py-2"
          style={{ borderColor: "var(--border)" }}
        >
          <div>
            <div className="text-[12px] font-semibold">{row.label}</div>
            <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
              {row.detail}
            </div>
          </div>
          <span
            className="rounded-[2px] px-1.5 py-[1px] text-[10px] font-semibold"
            style={{
              background: row.ok ? "rgba(35,133,81,0.16)" : "rgba(180,60,60,0.16)",
              color: row.ok ? "#3d9b6a" : "#d36b6b",
            }}
          >
            {row.ok ? "LOCKED" : "OPEN"}
          </span>
        </div>
      ))}
    </div>
  );
}

function ValidatorTab({
  ui,
  report,
  busy,
  onPatch,
  onValidate,
}: {
  ui: CollectorStudioUiState;
  report: SidecarManifestValidationReport | null;
  busy: boolean;
  onPatch: (partial: Partial<CollectorStudioUiState>) => void;
  onValidate: () => void;
}) {
  const tone = validationTone(report);
  return (
    <div className="grid gap-3 lg:grid-cols-2" data-testid="collector-validator">
      <div className="flex flex-col gap-2">
        <div className="flex flex-wrap gap-2">
          <select
            className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", color: "var(--text)" }}
            value={ui.manifestFormat}
            onChange={(event) =>
              onPatch({ manifestFormat: event.target.value as "toml" | "json" })
            }
            data-testid="collector-manifest-format"
          >
            <option value="toml">TOML</option>
            <option value="json">JSON</option>
          </select>
          <button
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)" }}
            onClick={() =>
              onPatch({ manifestText: sampleManifestFor(ui.manifestFormat, "passive") })
            }
          >
            Sample passive
          </button>
          <button
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)" }}
            onClick={() =>
              onPatch({ manifestText: sampleManifestFor(ui.manifestFormat, "active") })
            }
          >
            Sample active (refused)
          </button>
          <button
            type="button"
            className="rounded-[3px] px-2.5 py-1 text-[11px] font-semibold"
            style={{ background: "var(--accent)", color: "#f4f8ff" }}
            onClick={onValidate}
            disabled={busy}
            data-testid="collector-validate"
          >
            {busy ? "Validating…" : "Validate (Dry-Run)"}
          </button>
        </div>
        <textarea
          className="min-h-[280px] rounded-[3px] border bg-transparent p-2 font-mono text-[12px]"
          style={{ borderColor: "var(--border)", color: "var(--text)" }}
          value={ui.manifestText}
          onChange={(event) => onPatch({ manifestText: event.target.value })}
          data-testid="collector-manifest-editor"
        />
      </div>
      <div
        className="rounded-[3px] border px-3 py-2"
        style={{ borderColor: "var(--border)" }}
        data-testid="collector-validation-report"
      >
        <div className="text-[12px] font-semibold">Admission diagnostics</div>
        <p className="mt-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
          Dry-run only. The validator never executes the program and never writes SQLite.
        </p>
        {report ? (
          <div className="mt-2 space-y-1 text-[12px]">
            <div>Status: {tone === "admitted" ? "ADMITTED" : "REFUSED"}</div>
            <div>Valid: {String(report.valid)}</div>
            <div>Passive compliant: {String(report.passive_compliant)}</div>
            <div>Zero execution: {String(report.zero_execution)}</div>
            <div>Zero writeback: {String(report.zero_writeback)}</div>
            {report.parsed ? (
              <div>
                Parsed: {report.parsed.tool_name} · {report.parsed.mode} ·{" "}
                {report.parsed.supported_entity_kinds.join(", ")}
              </div>
            ) : null}
            {report.refusal_reasons.map((reason) => (
              <div key={reason} style={{ color: "#d36b6b" }}>
                {reason}
              </div>
            ))}
            {report.warnings.map((warning) => (
              <div key={warning} style={{ color: "var(--text-muted)" }}>
                {warning}
              </div>
            ))}
          </div>
        ) : (
          <div className="mt-2 text-[12px]" style={{ color: "var(--text-muted)" }}>
            Load a sample or paste a manifest, then Validate (Dry-Run).
          </div>
        )}
      </div>
    </div>
  );
}

function Kpi({ label, value }: { label: string; value: string | number }) {
  return (
    <div className="rounded-[3px] border px-3 py-2" style={{ borderColor: "var(--border)" }}>
      <div className="text-[10px] uppercase tracking-wide" style={{ color: "var(--text-faint)" }}>
        {label}
      </div>
      <div className="text-[14px] font-semibold">{value}</div>
    </div>
  );
}
