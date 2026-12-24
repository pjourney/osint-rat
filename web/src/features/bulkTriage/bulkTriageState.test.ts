import { describe, expect, it } from "vitest";
import type { BulkTriageView, Entity } from "../../api/types";
import {
  canApply,
  canPreview,
  createInitialBulkTriageState,
  entityTags,
  filterBulkTriageEntities,
  formatBulkTriageCsv,
  invertVisibleSelection,
  parseTagsText,
  previewFingerprint,
  selectAllVisible,
  toBulkTriageRequest,
} from "./bulkTriageState";

function entity(partial: Partial<Entity> & Pick<Entity, "id" | "value">): Entity {
  return {
    investigation_id: "case-1",
    seq: 1,
    kind: "domain",
    label: partial.value,
    notes: "",
    provenance: "collected",
    fields: [],
    source_ids: [],
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
    ...partial,
  };
}

const preview: BulkTriageView = {
  investigation_id: "case-1",
  dry_run: true,
  applied: false,
  operation_summary: "add_tags vip",
  reason: null,
  audit_event_id: null,
  counts: { targeted: 1, changed: 1, unchanged: 0 },
  items: [
    {
      entity_id: "e1",
      label: "a.example",
      kind: "domain",
      provenance: "collected",
      provenance_badge: "COL",
      changed: true,
      before_summary: "marking=unmarked tags= confidence= notes_len=0",
      after_summary: "marking=unmarked tags=vip confidence= notes_len=0",
      field_diffs: [{ field: "tags", before: "", after: "vip" }],
    },
  ],
  marking_ceiling: "tlp:green",
  provenance_preserved: true,
  tlp_enforced: true,
};

describe("bulkTriageState", () => {
  it("filters by search, kind, provenance, marking, and tag", () => {
    const entities = [
      entity({ id: "e1", value: "a.example", fields: [["tag", "vip"], ["marking", "tlp:green"]] }),
      entity({
        id: "e2",
        value: "b.example",
        provenance: "agent",
        kind: "ip",
        fields: [["tags", "watch"]],
      }),
    ];
    const state = createInitialBulkTriageState();
    expect(filterBulkTriageEntities(entities, { ...state, search: "a.example" })).toHaveLength(1);
    expect(filterBulkTriageEntities(entities, { ...state, provenance: "agent" })[0]?.id).toBe("e2");
    expect(filterBulkTriageEntities(entities, { ...state, tag: "vip" })[0]?.id).toBe("e1");
    expect(entityTags(entities[0]!)).toEqual(["vip"]);
  });

  it("selects, inverts, and builds a dry-run request", () => {
    const visible = [entity({ id: "e1", value: "a.example" }), entity({ id: "e2", value: "b.example" })];
    expect(selectAllVisible([], visible)).toEqual(["e1", "e2"]);
    expect(invertVisibleSelection(["e1"], visible)).toEqual(["e2"]);
    const state = {
      ...createInitialBulkTriageState(),
      selectedIds: ["e1"],
      tagsText: " VIP, watch ",
    };
    expect(parseTagsText(state.tagsText)).toEqual(["vip", "watch"]);
    expect(canPreview(state)).toBe(true);
    const request = toBulkTriageRequest(state, "tlp:green", true);
    expect(request?.dry_run).toBe(true);
    expect(request?.operation).toEqual({ type: "add_tags", tags: ["vip", "watch"] });
  });

  it("requires a fresh preview and non-empty reason before apply", () => {
    const state = {
      ...createInitialBulkTriageState(),
      selectedIds: ["e1"],
      tagsText: "vip",
      reason: "batch tag review",
    };
    const fingerprint = previewFingerprint(state, "tlp:green");
    expect(canApply(state, preview, fingerprint, fingerprint)).toBe(true);
    expect(canApply({ ...state, reason: "  " }, preview, fingerprint, fingerprint)).toBe(false);
    expect(canApply(state, preview, fingerprint, "stale")).toBe(false);
    expect(formatBulkTriageCsv(preview)).toContain("e1");
  });
});
