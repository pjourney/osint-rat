/** Pure helpers for the Investigation Blueprints & Guided Onboarding Studio. */

import { triggerBlobDownload } from "../../api/client";
import type {
  BlueprintApplyReport,
  BlueprintComponentItem,
  BlueprintStudioCard,
  BlueprintStudioView,
  Marking,
} from "../../api/types";

export type BlueprintComponentToggle = {
  includeSchemas: boolean;
  includeWatchlists: boolean;
  includeViews: boolean;
  includeHypotheses: boolean;
};

export type BlueprintStudioUiState = {
  selectedId: string | null;
  marking: Marking;
  toggles: BlueprintComponentToggle;
  confirmApply: boolean;
};

export const BLUEPRINT_MARKING_OPTIONS: Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];

export function createInitialBlueprintUiState(
  caseMarking: Marking = "tlp:clear",
): BlueprintStudioUiState {
  return {
    selectedId: null,
    marking: caseMarking === "unmarked" ? "tlp:clear" : caseMarking,
    toggles: {
      includeSchemas: true,
      includeWatchlists: true,
      includeViews: true,
      includeHypotheses: true,
    },
    confirmApply: false,
  };
}

export function patchBlueprintUiState(
  current: BlueprintStudioUiState,
  partial: Partial<BlueprintStudioUiState>,
): BlueprintStudioUiState {
  return { ...current, ...partial };
}

export function sortBlueprintCards(
  cards: readonly BlueprintStudioCard[],
): BlueprintStudioCard[] {
  return [...cards].sort((left, right) => left.id.localeCompare(right.id));
}

export function selectedBlueprint(
  view: BlueprintStudioView | null,
  selectedId: string | null,
): BlueprintStudioCard | null {
  if (!view) {
    return null;
  }
  const cards = sortBlueprintCards(view.blueprints);
  if (selectedId) {
    return cards.find((card) => card.id === selectedId) ?? cards[0] ?? null;
  }
  return cards[0] ?? null;
}

export function diffCountLabel(card: BlueprintStudioCard): string {
  if (card.new_count == null || card.already_present_count == null) {
    return `${card.component_count} starter items`;
  }
  return `${card.new_count} new · ${card.already_present_count} already present`;
}

export function visibleBlueprintItems(
  card: BlueprintStudioCard,
  toggles: BlueprintComponentToggle,
): BlueprintComponentItem[] {
  const items: BlueprintComponentItem[] = [];
  if (toggles.includeSchemas) {
    items.push(...card.schema_objects, ...card.schema_links);
  }
  if (toggles.includeWatchlists) {
    items.push(...card.watchlists);
  }
  if (toggles.includeViews) {
    items.push(...card.views);
  }
  if (toggles.includeHypotheses) {
    items.push(...card.hypotheses);
  }
  return items.sort((left, right) => {
    const byKind = left.kind.localeCompare(right.kind);
    if (byKind !== 0) {
      return byKind;
    }
    return left.slug.localeCompare(right.slug);
  });
}

export function applySummary(report: BlueprintApplyReport | null): string {
  if (!report) {
    return "Run a dry-run preview before applying.";
  }
  if (report.dry_run) {
    return `${report.would_create_count} would create · ${report.would_skip_count} would skip`;
  }
  return `${report.created_count} created · ${report.skipped_count} skipped`;
}

export function canApplyBlueprint(
  preview: BlueprintApplyReport | null,
  confirmApply: boolean,
): boolean {
  return Boolean(preview && preview.dry_run && confirmApply);
}

export function formatBlueprintCatalogJson(view: BlueprintStudioView): string {
  return `${JSON.stringify(view, null, 2)}\n`;
}

export function blueprintCatalogExportFilename(): string {
  return "os-int-investigation-blueprints.json";
}

export function downloadBlueprintCatalogExport(view: BlueprintStudioView): void {
  triggerBlobDownload({
    blob: new Blob([formatBlueprintCatalogJson(view)], { type: "application/json" }),
    filename: blueprintCatalogExportFilename(),
    contentType: "application/json",
  });
}

export function safetyInvariantRows(view: BlueprintStudioView | null): Array<[string, string]> {
  return [
    ["passive_only", view?.passive_only ? "true" : "false"],
    ["no_active_collectors", view?.no_active_collectors ? "true" : "false"],
    ["no_ai_writeback", view?.no_ai_writeback ? "true" : "false"],
  ];
}
