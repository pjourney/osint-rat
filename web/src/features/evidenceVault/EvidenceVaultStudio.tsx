import { useCallback, useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import type { EvidenceVaultItem, EvidenceVaultView, Marking } from "../../api/types";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import {
  FLAG_PILLS,
  NATO_CREDIBILITY_COLS,
  NATO_RELIABILITY_ROWS,
  PROVENANCE_PILLS,
  STALE_DAY_OPTIONS,
  clampLimit,
  clampSearch,
  clampStaleDays,
  createInitialEvidenceVaultState,
  downloadEvidenceVaultExport,
  evidenceVaultExportFilename,
  formatEvidenceVaultCsv,
  formatEvidenceVaultJson,
  formatEvidenceVaultMarkdown,
  formatPercent,
  hashedPercent,
  heatmapIntensity,
  maxNatoCount,
  natoCellCount,
  natoGradedPercent,
  selectedEvidenceItem,
  shortDigest,
  toEvidenceVaultQuery,
  toggleNatoReliability,
  toggleSourceFilter,
  type EvidenceVaultUiState,
} from "./evidenceVaultState";

type Props = {
  client: ApiClient;
  caseId: string;
  caseMarking?: Marking;
  asOf?: string;
  knownAt?: string;
  selectedEntityId: string | null;
  onSelectEntity: (entityId: string) => void;
  onOpenDossier360: (entityId: string) => void;
  onOpenLineage: () => void;
};

const CONTROL = "rounded-[3px] border px-2 py-1 text-[12px]";

export function EvidenceVaultStudio({
  client,
  caseId,
  caseMarking = "tlp:clear",
  asOf = "",
  knownAt = "",
  selectedEntityId,
  onSelectEntity,
  onOpenDossier360,
  onOpenLineage,
}: Props) {
  const [ui, setUi] = useState<EvidenceVaultUiState>(() =>
    createInitialEvidenceVaultState(asOf, knownAt),
  );
  const [view, setView] = useState<EvidenceVaultView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [copiedHash, setCopiedHash] = useState<string | null>(null);

  const patch = useCallback((partial: Partial<EvidenceVaultUiState>) => {
    setUi((current) => ({ ...current, ...partial }));
  }, []);

  const load = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const next = await client.getEvidenceVault(
        caseId,
        toEvidenceVaultQuery(ui, { markingCeiling: caseMarking }),
      );
      setView(next);
    } catch (caught) {
      setView(null);
      setError(caught instanceof Error ? caught.message : "evidence vault failed");
    } finally {
      setBusy(false);
    }
  }, [
    caseId,
    caseMarking,
    client,
    ui.asOf,
    ui.flag,
    ui.knownAt,
    ui.limit,
    ui.natoReliability,
    ui.provenance,
    ui.search,
    ui.source,
    ui.staleDays,
  ]);

  useEffect(() => {
    void load();
  }, [caseId, caseMarking, load]);

  const selected = useMemo(
    () => selectedEvidenceItem(view, ui.selectedItemId),
    [ui.selectedItemId, view],
  );
  const maxCount = view ? maxNatoCount(view) : 0;

  const copyDigest = async (hash: string) => {
    try {
      await navigator.clipboard.writeText(hash);
      setCopiedHash(hash);
    } catch {
      setCopiedHash(null);
    }
  };

  return (
    <div className="flex h-full min-h-0 flex-col" data-testid="evidence-vault-studio">
      <header
        className="flex flex-wrap items-center gap-3 border-b px-4 py-3"
        style={{ borderColor: "var(--border)" }}
      >
        <div>
          <div className="text-[11px] uppercase tracking-wide" style={{ color: "var(--text-muted)" }}>
            Evidence Vault
          </div>
          <div className="text-[15px] font-semibold">Forensic Artifact Explorer</div>
        </div>
        <input
          className="min-w-[160px] flex-1 rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
          style={{ borderColor: "var(--border)" }}
          placeholder="Search title, source, hash, locator, linked labels"
          value={ui.search}
          maxLength={200}
          data-testid="evidence-vault-search"
          onChange={(event) => patch({ search: clampSearch(event.target.value) })}
        />
        <button
          type="button"
          className={CONTROL}
          style={{ borderColor: "var(--border)" }}
          data-testid="evidence-vault-export-json"
          disabled={!view}
          onClick={() => {
            if (!view) {
              return;
            }
            downloadEvidenceVaultExport(
              formatEvidenceVaultJson(view),
              evidenceVaultExportFilename(caseId, "json"),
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
          data-testid="evidence-vault-export-csv"
          disabled={!view}
          onClick={() => {
            if (!view) {
              return;
            }
            downloadEvidenceVaultExport(
              formatEvidenceVaultCsv(view),
              evidenceVaultExportFilename(caseId, "csv"),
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
          data-testid="evidence-vault-export-md"
          disabled={!view}
          onClick={() => {
            if (!view) {
              return;
            }
            downloadEvidenceVaultExport(
              formatEvidenceVaultMarkdown(view),
              evidenceVaultExportFilename(caseId, "md"),
              "text/markdown",
            );
          }}
        >
          Manifest
        </button>
      </header>

      {error && (
        <div className="px-4 py-2 text-[12px]" style={{ color: "var(--danger)" }} data-testid="evidence-vault-error">
          {error}
        </div>
      )}
      {busy && (
        <div className="px-4 py-2 text-[12px]" style={{ color: "var(--text-muted)" }} data-testid="evidence-vault-busy">
          Assembling visible forensic artifacts…
        </div>
      )}

      {view && (
        <div className="flex min-h-0 flex-1">
          <div className="scroll-thin min-h-0 flex-1 overflow-auto p-4">
            <section className="mb-4 grid gap-2 md:grid-cols-6" data-testid="evidence-vault-kpis">
              <Kpi label="Total Visible Artifacts" value={String(view.summary.total_evidence)} testId="evidence-vault-kpi-total" />
              <Kpi label="SHA-256 Hashed" value={formatPercent(hashedPercent(view))} testId="evidence-vault-kpi-hashed" />
              <Kpi label="Duplicate Hash Clusters" value={String(view.summary.duplicate_hash_group_count)} testId="evidence-vault-kpi-duplicates" />
              <Kpi label="NATO-Graded" value={formatPercent(natoGradedPercent(view))} testId="evidence-vault-kpi-nato" />
              <Kpi label="Unlinked Orphans" value={String(view.summary.unlinked_count)} testId="evidence-vault-kpi-unlinked" />
              <Kpi label="Stale Artifacts" value={String(view.summary.stale_count)} testId="evidence-vault-kpi-stale" />
            </section>

            <section className="mb-4 grid gap-3 lg:grid-cols-[minmax(0,1.4fr)_minmax(0,1fr)]">
              <div className="overflow-auto rounded-[4px] border p-3" style={{ borderColor: "var(--border)" }} data-testid="evidence-vault-nato">
                <div className="mb-2 text-[12px]" style={{ color: "var(--text-muted)" }}>
                  NATO Admiralty A1–F6 heatmap
                </div>
                <table className="min-w-full border-collapse text-[11px]">
                  <thead>
                    <tr>
                      <th className="p-1 text-left">R \\ C</th>
                      {NATO_CREDIBILITY_COLS.map((credibility) => (
                        <th key={credibility} className="p-1 text-left">
                          {credibility}
                        </th>
                      ))}
                    </tr>
                  </thead>
                  <tbody>
                    {NATO_RELIABILITY_ROWS.map((reliability) => (
                      <tr key={reliability}>
                        <th className="p-1 text-left">
                          <button
                            type="button"
                            className={CONTROL}
                            style={{
                              borderColor:
                                ui.natoReliability === reliability
                                  ? "var(--accent, #5b91e0)"
                                  : "var(--border)",
                            }}
                            data-testid={`evidence-vault-nato-row-${reliability}`}
                            onClick={() => setUi((current) => toggleNatoReliability(current, reliability))}
                          >
                            {reliability}
                          </button>
                        </th>
                        {NATO_CREDIBILITY_COLS.map((credibility) => {
                          const count = natoCellCount(view, reliability, credibility);
                          const intensity = heatmapIntensity(count, maxCount);
                          return (
                            <td key={`${reliability}${credibility}`} className="p-1">
                              <div
                                className="rounded-[3px] border px-2 py-2"
                                style={{
                                  borderColor: "var(--border)",
                                  background: `rgba(91, 145, 224, ${0.08 + intensity * 0.55})`,
                                }}
                                data-testid={`evidence-vault-nato-${reliability}${credibility}`}
                              >
                                {count}
                              </div>
                            </td>
                          );
                        })}
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
              <div className="rounded-[4px] border p-3" style={{ borderColor: "var(--border)" }} data-testid="evidence-vault-sources">
                <div className="mb-2 text-[12px]" style={{ color: "var(--text-muted)" }}>
                  Source breakdown
                </div>
                <div className="flex flex-wrap gap-2">
                  {view.summary.by_source.map((row) => (
                    <button
                      key={row.source}
                      type="button"
                      className={CONTROL}
                      style={{
                        borderColor: "var(--border)",
                        background: ui.source === row.source ? "var(--bg-muted, transparent)" : "transparent",
                      }}
                      data-testid={`evidence-vault-source-${row.source}`}
                      onClick={() => setUi((current) => toggleSourceFilter(current, row.source))}
                    >
                      {row.source} · {row.count}
                    </button>
                  ))}
                </div>
              </div>
            </section>

            <section className="mb-4 flex flex-wrap items-center gap-2" data-testid="evidence-vault-filters">
              {PROVENANCE_PILLS.map((pill) => (
                <button
                  key={pill}
                  type="button"
                  className={CONTROL}
                  style={{
                    borderColor: "var(--border)",
                    background: ui.provenance === pill ? "var(--bg-muted, transparent)" : "transparent",
                  }}
                  data-testid={`evidence-vault-provenance-${pill}`}
                  onClick={() => patch({ provenance: ui.provenance === pill ? "" : pill })}
                >
                  {pill}
                </button>
              ))}
              {FLAG_PILLS.map((pill) => (
                <button
                  key={pill}
                  type="button"
                  className={CONTROL}
                  style={{
                    borderColor: "var(--border)",
                    background: ui.flag === pill ? "var(--bg-muted, transparent)" : "transparent",
                  }}
                  data-testid={`evidence-vault-flag-${pill}`}
                  onClick={() => patch({ flag: ui.flag === pill ? "" : pill })}
                >
                  {pill}
                </button>
              ))}
              <label className="flex items-center gap-1 text-[12px]">
                stale_days
                <select
                  className={CONTROL}
                  style={{ borderColor: "var(--border)", background: "transparent" }}
                  value={ui.staleDays}
                  data-testid="evidence-vault-stale-days"
                  onChange={(event) => patch({ staleDays: clampStaleDays(Number(event.target.value)) })}
                >
                  {STALE_DAY_OPTIONS.map((days) => (
                    <option key={days} value={days}>
                      {days}
                    </option>
                  ))}
                </select>
              </label>
              <input
                className="w-16 rounded-[3px] border bg-transparent px-1 py-0.5 text-[12px]"
                style={{ borderColor: "var(--border)" }}
                type="number"
                min={1}
                max={500}
                value={ui.limit}
                data-testid="evidence-vault-limit"
                onChange={(event) => patch({ limit: clampLimit(Number(event.target.value)) })}
              />
            </section>

            <section data-testid="evidence-vault-table">
              <div className="mb-2 text-[12px]" style={{ color: "var(--text-muted)" }}>
                {view.filtered_count} filtered artifacts
                {view.truncated ? " · truncated" : ""}
                {selectedEntityId ? ` · selected ${selectedEntityId}` : ""}
              </div>
              <table className="min-w-full border-collapse text-[12px]">
                <thead>
                  <tr>
                    <th className="p-1 text-left">Artifact</th>
                    <th className="p-1 text-left">Source</th>
                    <th className="p-1 text-left">SHA-256</th>
                    <th className="p-1 text-left">NATO</th>
                    <th className="p-1 text-left">Provenance</th>
                    <th className="p-1 text-left">TLP</th>
                    <th className="p-1 text-left">Links</th>
                    <th className="p-1 text-left">Flags</th>
                  </tr>
                </thead>
                <tbody>
                  {view.items.map((item) => (
                    <ArtifactRow
                      key={item.id}
                      item={item}
                      selected={ui.selectedItemId === item.id}
                      copiedHash={copiedHash}
                      onSelect={() => patch({ selectedItemId: item.id })}
                      onCopyDigest={copyDigest}
                    />
                  ))}
                </tbody>
              </table>
            </section>
          </div>
          {selected && (
            <aside
              className="scroll-thin w-[320px] shrink-0 overflow-auto border-l p-4"
              style={{ borderColor: "var(--border)" }}
              data-testid="evidence-vault-drawer"
            >
              <div className="mb-2 text-[11px] uppercase tracking-wide" style={{ color: "var(--text-muted)" }}>
                Forensic Detail
              </div>
              <div className="mb-2 text-[14px] font-semibold">{selected.title}</div>
              <div className="mb-3 text-[12px]" style={{ color: "var(--text-muted)" }}>
                {selected.source} · {selected.collected_at}
              </div>
              <div className="mb-2 text-[12px]">
                SHA-256
                <div className="mt-1 break-all font-mono text-[11px]" data-testid="evidence-vault-full-hash">
                  {selected.content_hash ?? "unhashed"}
                </div>
                {selected.content_hash && (
                  <button
                    type="button"
                    className={`${CONTROL} mt-2`}
                    style={{ borderColor: "var(--border)" }}
                    data-testid="evidence-vault-copy-full-hash"
                    onClick={() => {
                      if (selected.content_hash) {
                        void copyDigest(selected.content_hash);
                      }
                    }}
                  >
                    Copy digest
                  </button>
                )}
              </div>
              <pre
                className="mb-3 whitespace-pre-wrap rounded-[3px] border p-2 text-[11px]"
                style={{ borderColor: "var(--border)" }}
                data-testid="evidence-vault-excerpt"
              >
                {selected.excerpt ?? "No excerpt"}
              </pre>
              <div className="mb-2 text-[12px]">Linked entities</div>
              <div className="mb-3 flex flex-col gap-2">
                {selected.linked_entities.map((entity) => (
                  <div key={entity.id} className="flex flex-wrap gap-1">
                    <span className="text-[12px]">{entity.label}</span>
                    <button
                      type="button"
                      className={CONTROL}
                      style={{ borderColor: "var(--border)" }}
                      data-testid={`evidence-vault-inspect-${entity.id}`}
                      onClick={() => onSelectEntity(entity.id)}
                    >
                      Inspector
                    </button>
                    <button
                      type="button"
                      className={CONTROL}
                      style={{ borderColor: "var(--border)" }}
                      data-testid={`evidence-vault-dossier-${entity.id}`}
                      onClick={() => onOpenDossier360(entity.id)}
                    >
                      Dossier 360
                    </button>
                  </div>
                ))}
                {selected.linked_entities.length === 0 && (
                  <div className="text-[12px]" style={{ color: "var(--text-muted)" }}>
                    No visible linked entities
                  </div>
                )}
              </div>
              <button
                type="button"
                className={CONTROL}
                style={{ borderColor: "var(--border)" }}
                data-testid="evidence-vault-lineage"
                onClick={onOpenLineage}
              >
                Lineage Studio
              </button>
            </aside>
          )}
        </div>
      )}
    </div>
  );
}

function Kpi({ label, value, testId }: { label: string; value: string; testId: string }) {
  return (
    <div className="rounded-[4px] border p-3" style={{ borderColor: "var(--border)" }} data-testid={testId}>
      <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
        {label}
      </div>
      <div className="text-[18px] font-semibold">{value}</div>
    </div>
  );
}

function ArtifactRow({
  item,
  selected,
  copiedHash,
  onSelect,
  onCopyDigest,
}: {
  item: EvidenceVaultItem;
  selected: boolean;
  copiedHash: string | null;
  onSelect: () => void;
  onCopyDigest: (hash: string) => Promise<void>;
}) {
  return (
    <tr
      data-testid={`evidence-vault-row-${item.id}`}
      className="border-t"
      style={{
        borderColor: "var(--border)",
        background: selected ? "var(--bg-muted, transparent)" : "transparent",
      }}
    >
      <td className="p-1">
        <button type="button" className="text-left underline-offset-2 hover:underline" onClick={onSelect}>
          {item.title}
        </button>
      </td>
      <td className="p-1">{item.source}</td>
      <td className="p-1">
        <div className="flex items-center gap-1">
          <span className="font-mono text-[11px]">{shortDigest(item.content_hash)}</span>
          {item.content_hash && (
            <button
              type="button"
              className={CONTROL}
              style={{ borderColor: "var(--border)" }}
              data-testid={`evidence-vault-copy-${item.id}`}
              onClick={() => {
                if (item.content_hash) {
                  void onCopyDigest(item.content_hash);
                }
              }}
            >
              {copiedHash === item.content_hash ? "Copied" : "Copy"}
            </button>
          )}
        </div>
      </td>
      <td className="p-1">{item.nato_code ?? "—"}</td>
      <td className="p-1">
        <ProvenanceBadge provenance={item.provenance_badge} />
      </td>
      <td className="p-1">{item.marking}</td>
      <td className="p-1">{item.linked_entities.length}</td>
      <td className="p-1">{item.flags.join(", ") || "—"}</td>
    </tr>
  );
}
