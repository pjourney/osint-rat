import { useCallback, useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import type {
  BlueprintApplyReport,
  BlueprintStudioView,
  Marking,
} from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import {
  BLUEPRINT_MARKING_OPTIONS,
  applySummary,
  canApplyBlueprint,
  createInitialBlueprintUiState,
  diffCountLabel,
  downloadBlueprintCatalogExport,
  patchBlueprintUiState,
  safetyInvariantRows,
  selectedBlueprint,
  sortBlueprintCards,
  visibleBlueprintItems,
  type BlueprintStudioUiState,
} from "./blueprintState";

type Props = {
  client: ApiClient;
  caseId?: string | null;
  caseMarking?: Marking;
  onRefreshCase?: () => void;
  onOpenSchemas?: () => void;
  onOpenWatchlists?: () => void;
  onOpenViews?: () => void;
  onOpenAch?: () => void;
};

export function BlueprintsStudio({
  client,
  caseId = null,
  caseMarking = "tlp:clear",
  onRefreshCase,
  onOpenSchemas,
  onOpenWatchlists,
  onOpenViews,
  onOpenAch,
}: Props) {
  const [ui, setUi] = useState<BlueprintStudioUiState>(() =>
    createInitialBlueprintUiState(caseMarking),
  );
  const [view, setView] = useState<BlueprintStudioView | null>(null);
  const [preview, setPreview] = useState<BlueprintApplyReport | null>(null);
  const [result, setResult] = useState<BlueprintApplyReport | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const patch = useCallback((partial: Partial<BlueprintStudioUiState>) => {
    setUi((current) => patchBlueprintUiState(current, partial));
  }, []);

  const reload = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const next = await client.getBlueprintStudio({
        investigationId: caseId ?? undefined,
        maxMarking: caseMarking,
      });
      setView(next);
      setUi((current) =>
        patchBlueprintUiState(current, {
          selectedId: current.selectedId ?? next.blueprints[0]?.id ?? null,
        }),
      );
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to load blueprint studio");
    } finally {
      setBusy(false);
    }
  }, [caseId, caseMarking, client]);

  useEffect(() => {
    void reload();
  }, [reload]);

  const cards = useMemo(() => sortBlueprintCards(view?.blueprints ?? []), [view]);
  const selected = selectedBlueprint(view, ui.selectedId);
  const items = selected ? visibleBlueprintItems(selected, ui.toggles) : [];

  const runApply = useCallback(
    async (dryRun: boolean) => {
      if (!caseId || !selected) {
        setError("Open a case before previewing or applying a blueprint.");
        return;
      }
      setBusy(true);
      setError(null);
      try {
        const report = await client.applyBlueprint(caseId, {
          blueprint_id: selected.id,
          dry_run: dryRun,
          include_schemas: ui.toggles.includeSchemas,
          include_watchlists: ui.toggles.includeWatchlists,
          include_views: ui.toggles.includeViews,
          include_hypotheses: ui.toggles.includeHypotheses,
          marking: ui.marking,
          actor: "analyst",
          reason: dryRun ? "dry-run preview" : "guided onboarding apply",
        });
        if (dryRun) {
          setPreview(report);
          setResult(null);
          patch({ confirmApply: false });
        } else {
          setResult(report);
          setPreview(null);
          patch({ confirmApply: false });
          onRefreshCase?.();
          await reload();
        }
      } catch (err) {
        setError(err instanceof Error ? err.message : "Blueprint apply failed");
      } finally {
        setBusy(false);
      }
    },
    [caseId, client, onRefreshCase, patch, reload, selected, ui.marking, ui.toggles],
  );

  return (
    <div className="flex h-full min-h-0 flex-col" data-testid="blueprints-studio">
      <header
        className="flex flex-wrap items-center gap-2 border-b px-4 py-3"
        style={{ borderColor: "var(--border)" }}
      >
        <div className="min-w-0 flex-1">
          <div className="text-[13px] font-semibold">Investigation Blueprints Studio</div>
          <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
            Curated passive onboarding templates. Dry-run first; apply is idempotent.
          </div>
        </div>
        <span
          className="rounded-[2px] px-1.5 py-0.5 text-[10px] uppercase tracking-wider"
          style={{ background: "var(--accent-soft)", color: "var(--accent)" }}
          data-testid="blueprints-passive-badge"
        >
          Passive only
        </span>
        <MarkingPill marking={caseMarking} />
        <button
          type="button"
          className="rounded-[3px] border px-2 py-1 text-[11px]"
          style={{ borderColor: "var(--border)" }}
          onClick={() => view && downloadBlueprintCatalogExport(view)}
          disabled={!view}
          data-testid="blueprints-export"
        >
          Export JSON
        </button>
      </header>
      {error && (
        <div className="border-b px-4 py-2 text-[12px]" style={{ color: "var(--danger)", borderColor: "var(--border)" }}>
          {error}
        </div>
      )}
      <div className="grid min-h-0 flex-1 grid-cols-1 gap-0 lg:grid-cols-[minmax(280px,360px)_1fr]">
        <aside className="min-h-0 overflow-auto border-r p-3" style={{ borderColor: "var(--border)" }}>
          <div className="mb-2 text-[10px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
            Blueprint gallery
          </div>
          <div className="flex flex-col gap-2">
            {cards.map((card) => (
              <button
                key={card.id}
                type="button"
                className="rounded-[3px] border p-3 text-left"
                style={{
                  borderColor: selected?.id === card.id ? "var(--accent)" : "var(--border)",
                  background: selected?.id === card.id ? "var(--accent-soft)" : "transparent",
                }}
                onClick={() => {
                  patch({ selectedId: card.id, confirmApply: false });
                  setPreview(null);
                  setResult(null);
                }}
                data-testid={`blueprint-card-${card.id}`}
              >
                <div className="flex items-center gap-2">
                  <span className="text-[12px] font-semibold">{card.title}</span>
                  <span
                    className="rounded-[2px] px-1.5 py-0.5 text-[9px] uppercase"
                    style={{ background: "var(--bg-1)", color: "var(--text-muted)" }}
                  >
                    {card.category}
                  </span>
                </div>
                <div className="mt-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
                  {card.summary}
                </div>
                <div className="mt-2 text-[10px] mono" style={{ color: "var(--text-faint)" }}>
                  {diffCountLabel(card)}
                </div>
                <div className="mt-1 text-[10px]" style={{ color: "var(--text-faint)" }}>
                  {card.recommended_collectors.join(" · ")}
                </div>
              </button>
            ))}
          </div>
        </aside>
        <section className="min-h-0 overflow-auto p-4">
          {!selected && (
            <div className="text-[12px]" style={{ color: "var(--text-muted)" }}>
              {busy ? "Loading blueprints…" : "No blueprints available."}
            </div>
          )}
          {selected && (
            <div className="flex flex-col gap-4">
              <div>
                <div className="text-[14px] font-semibold">{selected.title}</div>
                <div className="text-[12px]" style={{ color: "var(--text-muted)" }}>
                  {selected.summary}
                </div>
              </div>
              <div className="flex flex-wrap gap-2">
                {safetyInvariantRows(view).map(([label, value]) => (
                  <span
                    key={label}
                    className="rounded-[2px] border px-1.5 py-0.5 text-[10px] mono"
                    style={{ borderColor: "var(--border)" }}
                  >
                    {label}={value}
                  </span>
                ))}
              </div>
              <div className="flex flex-wrap gap-3 text-[12px]">
                <label className="flex items-center gap-1.5">
                  <input
                    type="checkbox"
                    checked={ui.toggles.includeSchemas}
                    onChange={(event) =>
                      patch({
                        toggles: { ...ui.toggles, includeSchemas: event.target.checked },
                        confirmApply: false,
                      })
                    }
                  />
                  Schemas
                </label>
                <label className="flex items-center gap-1.5">
                  <input
                    type="checkbox"
                    checked={ui.toggles.includeWatchlists}
                    onChange={(event) =>
                      patch({
                        toggles: { ...ui.toggles, includeWatchlists: event.target.checked },
                        confirmApply: false,
                      })
                    }
                  />
                  Watchlists
                </label>
                <label className="flex items-center gap-1.5">
                  <input
                    type="checkbox"
                    checked={ui.toggles.includeViews}
                    onChange={(event) =>
                      patch({
                        toggles: { ...ui.toggles, includeViews: event.target.checked },
                        confirmApply: false,
                      })
                    }
                  />
                  Saved Views
                </label>
                <label className="flex items-center gap-1.5">
                  <input
                    type="checkbox"
                    checked={ui.toggles.includeHypotheses}
                    onChange={(event) =>
                      patch({
                        toggles: { ...ui.toggles, includeHypotheses: event.target.checked },
                        confirmApply: false,
                      })
                    }
                  />
                  Starter ACH Hypotheses
                </label>
                <label className="flex items-center gap-1.5">
                  Default TLP
                  <select
                    className="rounded-[3px] border bg-transparent px-1 py-0.5"
                    style={{ borderColor: "var(--border)" }}
                    value={ui.marking}
                    onChange={(event) =>
                      patch({ marking: event.target.value as Marking, confirmApply: false })
                    }
                    data-testid="blueprints-marking"
                  >
                    {BLUEPRINT_MARKING_OPTIONS.map((marking) => (
                      <option key={marking} value={marking}>
                        {marking}
                      </option>
                    ))}
                  </select>
                </label>
              </div>
              <div className="overflow-auto rounded-[3px] border" style={{ borderColor: "var(--border)" }}>
                <table className="w-full text-left text-[11px]">
                  <thead>
                    <tr style={{ color: "var(--text-faint)" }}>
                      <th className="px-2 py-1">Kind</th>
                      <th className="px-2 py-1">Item</th>
                      <th className="px-2 py-1">Presence</th>
                    </tr>
                  </thead>
                  <tbody>
                    {items.map((item) => (
                      <tr key={`${item.kind}-${item.slug}`} className="border-t" style={{ borderColor: "var(--border)" }}>
                        <td className="px-2 py-1 mono">{item.kind}</td>
                        <td className="px-2 py-1">{item.title}</td>
                        <td className="px-2 py-1">{item.presence ?? "catalog"}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
              <div className="flex flex-wrap gap-2">
                <button
                  type="button"
                  className="rounded-[3px] border px-3 py-1.5 text-[12px]"
                  style={{ borderColor: "var(--accent)", color: "var(--accent)" }}
                  onClick={() => void runApply(true)}
                  disabled={busy || !caseId}
                  data-testid="blueprints-dry-run"
                >
                  Dry-Run Preview
                </button>
                <label className="flex items-center gap-1.5 text-[12px]">
                  <input
                    type="checkbox"
                    checked={ui.confirmApply}
                    onChange={(event) => patch({ confirmApply: event.target.checked })}
                    data-testid="blueprints-confirm"
                  />
                  Confirm apply
                </label>
                <button
                  type="button"
                  className="rounded-[3px] border px-3 py-1.5 text-[12px]"
                  style={{ borderColor: "var(--border)" }}
                  onClick={() => void runApply(false)}
                  disabled={busy || !canApplyBlueprint(preview, ui.confirmApply)}
                  data-testid="blueprints-apply"
                >
                  Apply Blueprint
                </button>
              </div>
              <div className="text-[12px]" data-testid="blueprints-summary">
                {applySummary(result ?? preview)}
              </div>
              {(preview ?? result) && (
                <div className="grid gap-3 md:grid-cols-2">
                  <PlanList
                    title={preview ? "Would create" : "Created"}
                    rows={(preview ?? result)?.dry_run ? preview?.would_create ?? [] : result?.created ?? []}
                  />
                  <PlanList
                    title={preview ? "Would skip" : "Skipped"}
                    rows={(preview ?? result)?.dry_run ? preview?.would_skip ?? [] : result?.skipped ?? []}
                  />
                </div>
              )}
              {result && !result.dry_run && (
                <div className="flex flex-wrap gap-2">
                  <button type="button" className="rounded-[3px] border px-2 py-1 text-[11px]" style={{ borderColor: "var(--border)" }} onClick={onOpenSchemas}>
                    Open Schemas
                  </button>
                  <button type="button" className="rounded-[3px] border px-2 py-1 text-[11px]" style={{ borderColor: "var(--border)" }} onClick={onOpenWatchlists}>
                    Open Watchlists
                  </button>
                  <button type="button" className="rounded-[3px] border px-2 py-1 text-[11px]" style={{ borderColor: "var(--border)" }} onClick={onOpenViews}>
                    Open Views
                  </button>
                  <button type="button" className="rounded-[3px] border px-2 py-1 text-[11px]" style={{ borderColor: "var(--border)" }} onClick={onOpenAch}>
                    Open ACH
                  </button>
                </div>
              )}
            </div>
          )}
        </section>
      </div>
    </div>
  );
}

function PlanList({
  title,
  rows,
}: {
  title: string;
  rows: Array<{ kind: string; slug: string; title: string }>;
}) {
  return (
    <div className="rounded-[3px] border p-2" style={{ borderColor: "var(--border)" }}>
      <div className="mb-1 text-[10px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
        {title}
      </div>
      {rows.length === 0 ? (
        <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
          None
        </div>
      ) : (
        <ul className="flex flex-col gap-1 text-[11px]">
          {rows.map((row) => (
            <li key={`${row.kind}-${row.slug}`}>
              <span className="mono">{row.kind}</span> · {row.title}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
