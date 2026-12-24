/** Pure Portfolio Operations Studio filter / sort / export helpers (zero side effects). */

import { triggerBlobDownload } from "../../api/client";
import type {
  PortfolioCaseRow,
  PortfolioMatrixView,
  PortfolioOverlapCell,
  PortfolioPressureBand,
  PortfolioSortKey,
} from "../../api/types";

export type PortfolioTab = "matrix" | "overlap" | "posture";

export type PortfolioPressureFilter = "all" | PortfolioPressureBand;

export type PortfolioAuditFilter = "all" | "broken";

export type PortfolioFilters = {
  search: string;
  pressure: PortfolioPressureFilter;
  audit: PortfolioAuditFilter;
};

export const PORTFOLIO_SORT_KEYS: readonly PortfolioSortKey[] = [
  "risk",
  "entities",
  "alerts",
  "proposals",
  "name",
] as const;

export const DEFAULT_PORTFOLIO_FILTERS: PortfolioFilters = {
  search: "",
  pressure: "all",
  audit: "all",
};

export const PRESSURE_FORMULA =
  "pressure = alerts×5 + proposals×3 + resolution×2 + 25 if the SHA-256 audit chain is broken";

/** Documented band thresholds matching `src/model/portfolio.rs`. */
export const PRESSURE_BAND_HELP =
  "critical ≥ 25 or broken audit · elevated ≥ 10 · otherwise nominal";

export function filterPortfolioCases(
  cases: PortfolioCaseRow[],
  filters: PortfolioFilters,
): PortfolioCaseRow[] {
  const needle = filters.search.trim().toLocaleLowerCase();
  return cases.filter((row) => {
    if (filters.pressure !== "all" && row.pressure_band !== filters.pressure) {
      return false;
    }
    if (filters.audit === "broken" && row.audit_chain_ok) {
      return false;
    }
    if (!needle) {
      return true;
    }
    const haystack = `${row.case_name} ${row.marking} ${row.pressure_band}`.toLocaleLowerCase();
    return haystack.includes(needle);
  });
}

export function sortPortfolioCases(
  cases: PortfolioCaseRow[],
  sortKey: PortfolioSortKey,
): PortfolioCaseRow[] {
  const copy = [...cases];
  copy.sort((left, right) => {
    if (sortKey === "name") {
      return (
        left.case_name.localeCompare(right.case_name) || left.case_id.localeCompare(right.case_id)
      );
    }
    const delta = sortMetric(right, sortKey) - sortMetric(left, sortKey);
    if (delta !== 0) {
      return delta;
    }
    return left.case_name.localeCompare(right.case_name) || left.case_id.localeCompare(right.case_id);
  });
  return copy;
}

function sortMetric(row: PortfolioCaseRow, sortKey: PortfolioSortKey): number {
  if (sortKey === "entities") {
    return row.entities;
  }
  if (sortKey === "alerts") {
    return row.active_alerts;
  }
  if (sortKey === "proposals") {
    return row.pending_proposals;
  }
  return row.pressure_score;
}

export function preparePortfolioCases(
  view: PortfolioMatrixView,
  filters: PortfolioFilters,
  sortKey: PortfolioSortKey,
): PortfolioCaseRow[] {
  return sortPortfolioCases(filterPortfolioCases(view.cases, filters), sortKey);
}

export function overlapLookup(
  cells: PortfolioOverlapCell[],
): Map<string, PortfolioOverlapCell> {
  const map = new Map<string, PortfolioOverlapCell>();
  for (const cell of cells) {
    map.set(`${cell.case_a_id}::${cell.case_b_id}`, cell);
  }
  return map;
}

export function heatmapIntensity(jaccard: number): number {
  if (jaccard <= 0) {
    return 0;
  }
  if (jaccard >= 1) {
    return 1;
  }
  return jaccard;
}

export function provenanceTotal(row: PortfolioCaseRow): number {
  const mix = row.provenance_mix;
  return mix.collected + mix.extracted + mix.analyst + mix.ai;
}

export function portfolioExportJson(view: PortfolioMatrixView, cases: PortfolioCaseRow[]): string {
  return `${JSON.stringify({ ...view, cases }, null, 2)}\n`;
}

function csvEscape(value: string): string {
  if (/[",\n\r]/.test(value)) {
    return `"${value.replaceAll('"', '""')}"`;
  }
  return value;
}

export function portfolioExportCsv(cases: PortfolioCaseRow[]): string {
  const header = [
    "case_id",
    "case_name",
    "marking",
    "entities",
    "links",
    "evidence",
    "hypotheses",
    "pending_proposals",
    "active_alerts",
    "resolution_candidates",
    "audit_chain_ok",
    "pressure_score",
    "pressure_band",
    "collected",
    "extracted",
    "analyst",
    "ai",
  ];
  const lines = [header.join(",")];
  for (const row of cases) {
    lines.push(
      [
        csvEscape(row.case_id),
        csvEscape(row.case_name),
        csvEscape(row.marking),
        String(row.entities),
        String(row.links),
        String(row.evidence),
        String(row.hypotheses),
        String(row.pending_proposals),
        String(row.active_alerts),
        String(row.resolution_candidates),
        row.audit_chain_ok ? "true" : "false",
        String(row.pressure_score),
        csvEscape(row.pressure_band),
        String(row.provenance_mix.collected),
        String(row.provenance_mix.extracted),
        String(row.provenance_mix.analyst),
        String(row.provenance_mix.ai),
      ].join(","),
    );
  }
  return `${lines.join("\r\n")}\r\n`;
}

export function downloadPortfolioExport(
  content: string,
  filename: string,
  contentType: string,
): void {
  triggerBlobDownload({
    blob: new Blob([content], { type: contentType }),
    filename,
    contentType,
  });
}
