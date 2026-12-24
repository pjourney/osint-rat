/** Pure deterministic helpers for the AI Proposal & Analyst Review Queue Studio. */

import { triggerBlobDownload } from "../../api/client";
import type {
  Marking,
  ProposalStudioCard,
  ProposalStudioKind,
  ProposalStudioStatusFilter,
  ProposalStudioView,
} from "../../api/types";

export type ProposalStudioTab = "triage" | "inspector" | "audit";

export type ProposalStudioState = {
  tab: ProposalStudioTab;
  statusFilter: ProposalStudioStatusFilter;
  kindFilter: ProposalStudioKind | "all";
  minConfidence: number;
  searchQuery: string;
  maxMarking: Marking | "";
  selectedId: string | null;
  selectedIds: string[];
  rationale: string;
};

export const PROPOSAL_CEILING_OPTIONS: Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];

export const PROPOSAL_STATUS_FILTERS: ProposalStudioStatusFilter[] = [
  "pending",
  "approved",
  "rejected",
  "all",
];

export const PROPOSAL_KIND_FILTERS: Array<ProposalStudioKind | "all"> = [
  "all",
  "finding",
  "relationship",
  "entity",
  "hypothesis",
  "note",
  "page",
  "job",
  "property_assertion",
];

export const CONFIDENCE_STEPS = [0, 0.25, 0.5, 0.75, 1] as const;

export function createInitialProposalState(
  caseMarking: Marking = "unmarked",
): ProposalStudioState {
  const maxMarking =
    caseMarking === "unmarked" || caseMarking === "tlp:red" ? "" : caseMarking;
  return {
    tab: "triage",
    statusFilter: "pending",
    kindFilter: "all",
    minConfidence: 0,
    searchQuery: "",
    maxMarking,
    selectedId: null,
    selectedIds: [],
    rationale: "",
  };
}

export function patchProposalState(
  state: ProposalStudioState,
  patch: Partial<ProposalStudioState>,
): ProposalStudioState {
  return { ...state, ...patch };
}

export function syncProposalMarkingCeiling(
  state: ProposalStudioState,
  caseMarking: Marking,
): ProposalStudioState {
  if (state.maxMarking !== "") {
    return state;
  }
  return patchProposalState(state, {
    maxMarking:
      caseMarking === "unmarked" || caseMarking === "tlp:red" ? "" : caseMarking,
  });
}

export function filterProposalCards(
  cards: readonly ProposalStudioCard[],
  query: string,
): ProposalStudioCard[] {
  const needle = query.trim().toLowerCase();
  if (!needle) {
    return [...cards];
  }
  return cards.filter((card) => {
    const haystack = [
      card.short_ref,
      card.kind,
      card.action,
      card.summary,
      card.studio_status,
      card.provenance_badge,
      card.decided_by ?? "",
      card.rationale ?? "",
    ]
      .join(" ")
      .toLowerCase();
    return haystack.includes(needle);
  });
}

export function findProposalCard(
  cards: readonly ProposalStudioCard[],
  id: string | null,
): ProposalStudioCard | null {
  if (!id) {
    return null;
  }
  return cards.find((card) => card.id === id) ?? null;
}

export function moveProposalSelection(
  cards: readonly ProposalStudioCard[],
  selectedId: string | null,
  delta: number,
): string | null {
  if (cards.length === 0) {
    return null;
  }
  const index = cards.findIndex((card) => card.id === selectedId);
  const start = index < 0 ? 0 : index;
  const next = Math.min(cards.length - 1, Math.max(0, start + delta));
  return cards[next]?.id ?? null;
}

export function toggleProposalChecked(
  selectedIds: readonly string[],
  proposalId: string,
): string[] {
  if (selectedIds.includes(proposalId)) {
    return selectedIds.filter((id) => id !== proposalId);
  }
  return [...selectedIds, proposalId];
}

export function pendingSelectableIds(cards: readonly ProposalStudioCard[]): string[] {
  return cards.filter((card) => card.status === "pending").map((card) => card.id);
}

export function confidenceMeterWidth(confidence: number): string {
  const clamped = Math.min(1, Math.max(0, confidence));
  return `${Math.round(clamped * 100)}%`;
}

export function studioStatusLabel(status: string): string {
  if (status === "accepted" || status === "approved") {
    return "Approved";
  }
  if (status === "rejected") {
    return "Rejected";
  }
  if (status === "invalid") {
    return "Invalid";
  }
  return "Pending";
}

/** RFC 4180 CSV field escaping (quotes, commas, CR/LF). */
export function escapeCsvField(value: string | number): string {
  const text = String(value);
  if (/[",\r\n]/.test(text)) {
    return `"${text.replace(/"/g, '""')}"`;
  }
  return text;
}

export function formatProposalQueueCsv(cards: readonly ProposalStudioCard[]): string {
  const headers = [
    "id",
    "short_ref",
    "kind",
    "action",
    "status",
    "provenance_badge",
    "confidence",
    "marking",
    "created_at",
    "decided_at",
    "decided_by",
    "rationale",
    "summary",
  ];
  const lines = [headers.join(",")];
  for (const card of cards) {
    lines.push(
      [
        card.id,
        card.short_ref,
        card.kind,
        card.action,
        card.studio_status,
        card.provenance_badge,
        card.confidence,
        card.marking,
        card.created_at,
        card.decided_at ?? "",
        card.decided_by ?? "",
        card.rationale ?? "",
        card.summary,
      ]
        .map(escapeCsvField)
        .join(","),
    );
  }
  return `${lines.join("\r\n")}\r\n`;
}

export function formatProposalQueueJson(view: ProposalStudioView): string {
  return `${JSON.stringify(view, null, 2)}\n`;
}

export function proposalExportFilename(caseId: string, format: "csv" | "json"): string {
  const safe =
    caseId
      .trim()
      .replace(/[^a-zA-Z0-9._-]+/g, "-")
      .replace(/^-+|-+$/g, "")
      .slice(0, 48) || "case";
  return `proposal-studio-${safe}.${format}`;
}

export function downloadProposalExport(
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

export function canConfirmBatch(
  selectedIds: readonly string[],
  rationale: string,
  decision: "approve" | "reject" | null,
): boolean {
  return selectedIds.length > 0 && rationale.trim().length > 0 && decision !== null;
}
