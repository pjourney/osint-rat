import { describe, expect, it } from "vitest";
import type { AssertionConflictStudioView } from "../../api/types";
import {
  canApply,
  canPreview,
  createInitialAssertionConflictsState,
  formatAssertionConflictsCsv,
  formatAssertionConflictsJson,
  formatAssertionConflictsMarkdown,
  previewFingerprint,
  selectedConflictGroup,
  toAssertionConflictStudioQuery,
  toResolveRequest,
} from "./assertionConflictsState";

function viewFixture(): AssertionConflictStudioView {
  return {
    investigation_id: "case-1",
    marking_ceiling: "tlp:green",
    include_resolved: false,
    total_visible_assertions: 2,
    filtered_count: 1,
    truncated: false,
    summary: {
      total_assertions: 2,
      active_conflicts: 1,
      high_severity_conflicts: 1,
      ai_vs_collected_conflicts: 1,
      affected_entities: 1,
      resolved_conflicts: 0,
      top_conflicting_keys: [{ key: "registrar", count: 1 }],
      by_provenance: [
        { provenance: "collected", badge: "COL", count: 1 },
        { provenance: "ai", badge: "AI", count: 1 },
      ],
      by_nato: [{ grade: "ungraded", count: 2 }],
    },
    conflicts: [
      {
        group_id: "e1:registrar",
        entity_id: "e1",
        entity_kind: "domain",
        entity_label: "hub.example",
        key: "registrar",
        conflict_kind: "ai_vs_collected",
        severity: "high",
        resolved: false,
        distinct_value_count: 2,
        recommended_winner: {
          assertion_id: "a1",
          value: "Alpha Registrar",
          provenance: "collected",
          provenance_badge: "COL",
          advisory: true,
          reason: "Advisory only",
        },
        candidates: [
          {
            assertion_id: "a1",
            entity_id: "e1",
            key: "registrar",
            value: "Alpha Registrar",
            normalized_value: "alpha registrar",
            provenance: "collected",
            provenance_badge: "COL",
            confidence: "high",
            nato_grade: null,
            evidence_count: 1,
            source_id: null,
            asserted_by: "",
            valid_from: null,
            valid_to: null,
            recorded_at: "2024-01-02T00:00:00Z",
            active: true,
          },
          {
            assertion_id: "a2",
            entity_id: "e1",
            key: "registrar",
            value: "Beta Registrar",
            normalized_value: "beta registrar",
            provenance: "ai",
            provenance_badge: "AI",
            confidence: "high",
            nato_grade: null,
            evidence_count: 0,
            source_id: null,
            asserted_by: "",
            valid_from: null,
            valid_to: null,
            recorded_at: "2024-01-03T00:00:00Z",
            active: true,
          },
        ],
      },
    ],
    recommended_winner_advisory_only: true,
    never_auto_applied: true,
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

describe("assertionConflictsState", () => {
  it("builds a TLP-aware studio query from UI state", () => {
    const state = createInitialAssertionConflictsState("2024-01-01T00:00:00Z", "");
    state.search = "registrar";
    state.severity = "high";
    state.conflictKind = "ai_vs_collected";
    state.provenance = "COL";
    state.includeResolved = true;
    const query = toAssertionConflictStudioQuery(state, { markingCeiling: "tlp:green" });
    expect(query.marking_ceiling).toBe("tlp:green");
    expect(query.q).toBe("registrar");
    expect(query.severity).toBe("high");
    expect(query.conflict_kind).toBe("ai_vs_collected");
    expect(query.provenance).toBe("collected");
    expect(query.include_resolved).toBe(true);
  });

  it("requires rationale and a matching preview fingerprint before apply", () => {
    const view = viewFixture();
    const group = selectedConflictGroup(view, "e1:registrar");
    const state = createInitialAssertionConflictsState();
    state.selectedAssertionId = "a1";
    expect(canPreview(state, group)).toBe(false);
    state.rationale = "analyst confirmed collected registrar";
    expect(canPreview(state, group)).toBe(true);
    const fingerprint = previewFingerprint(state, group, "tlp:green");
    expect(canApply(state, fingerprint, fingerprint, true)).toBe(true);
    expect(canApply(state, "stale", fingerprint, true)).toBe(false);
  });

  it("builds confirm and retire payloads and deterministic exports", () => {
    const view = viewFixture();
    const group = selectedConflictGroup(view, null);
    expect(group?.group_id).toBe("e1:registrar");
    const state = createInitialAssertionConflictsState();
    state.selectedAssertionId = "a1";
    state.rationale = "confirm collected";
    const confirm = toResolveRequest(state, group!, "tlp:green", true);
    expect(confirm.dry_run).toBe(true);
    expect(confirm.operation.type).toBe("confirm_winner");
    state.operation = "retire_assertion";
    const retire = toResolveRequest(state, group!, "tlp:green", false);
    expect(retire.operation.type).toBe("retire_assertion");
    expect(formatAssertionConflictsJson(view)).toContain("ai_vs_collected");
    expect(formatAssertionConflictsCsv(view)).toContain("Alpha Registrar");
    expect(formatAssertionConflictsMarkdown(view)).toContain("Advisory winner");
  });
});
