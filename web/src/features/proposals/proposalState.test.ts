import { describe, expect, it } from "vitest";
import type { ProposalStudioCard, ProposalStudioView } from "../../api/types";
import {
  canConfirmBatch,
  confidenceMeterWidth,
  createInitialProposalState,
  escapeCsvField,
  filterProposalCards,
  formatProposalQueueCsv,
  formatProposalQueueJson,
  moveProposalSelection,
  studioStatusLabel,
  toggleProposalChecked,
} from "./proposalState";

function card(partial: Partial<ProposalStudioCard> & Pick<ProposalStudioCard, "id">): ProposalStudioCard {
  return {
    short_ref: "X-1",
    kind: "finding",
    action: "ADD_FINDING",
    status: "pending",
    studio_status: "pending",
    provenance_badge: "AI",
    provenance: "agent",
    confidence: 0.25,
    confidence_label: "low",
    marking: "tlp:green",
    created_at: "2024-09-20T18:00:00Z",
    summary: "AI draft finding",
    diff: {
      summary: "Approve writes finding",
      before: [{ field: "finding", value: "(none)", change: "unchanged" }],
      after: [{ field: "finding", value: "AI draft finding", change: "added" }],
      writes_on_approve: true,
    },
    evidence: [],
    target_entity_ids: [],
    ...partial,
  };
}

describe("proposalState", () => {
  it("creates pending triage defaults from the case marking", () => {
    const state = createInitialProposalState("tlp:green");
    expect(state.statusFilter).toBe("pending");
    expect(state.maxMarking).toBe("tlp:green");
    expect(state.tab).toBe("triage");
  });

  it("filters cards by search text and moves j/k selection", () => {
    const cards = [
      card({ id: "a", summary: "shared operator" }),
      card({ id: "b", summary: "unrelated note", short_ref: "X-2" }),
    ];
    expect(filterProposalCards(cards, "operator").map((item) => item.id)).toEqual(["a"]);
    expect(moveProposalSelection(cards, "a", 1)).toBe("b");
    expect(moveProposalSelection(cards, "a", -1)).toBe("a");
  });

  it("toggles multi-select and requires rationale for batch confirm", () => {
    expect(toggleProposalChecked([], "a")).toEqual(["a"]);
    expect(toggleProposalChecked(["a"], "a")).toEqual([]);
    expect(canConfirmBatch(["a"], "", "approve")).toBe(false);
    expect(canConfirmBatch(["a"], "reviewed", "approve")).toBe(true);
  });

  it("formats RFC 4180 CSV and JSON export of the redacted queue", () => {
    expect(escapeCsvField('say "hi", please')).toBe('"say ""hi"", please"');
    const csv = formatProposalQueueCsv([card({ id: "a", summary: 'lead, "quoted"' })]);
    expect(csv.startsWith("id,short_ref,kind")).toBe(true);
    expect(csv).toContain('"lead, ""quoted"""');
    const view: ProposalStudioView = {
      investigation_id: "case",
      kpis: {
        pending: 1,
        approved: 0,
        rejected: 0,
        invalid: 0,
        by_kind: { finding: 1 },
        average_confidence: 0.25,
        redacted_count: 0,
        zero_silent_writeback: true,
        ai_never_relabelled_col: true,
      },
      proposals: [card({ id: "a" })],
      audit: [],
    };
    expect(formatProposalQueueJson(view)).toContain('"zero_silent_writeback": true');
    expect(studioStatusLabel("accepted")).toBe("Approved");
    expect(confidenceMeterWidth(0.25)).toBe("25%");
  });
});
