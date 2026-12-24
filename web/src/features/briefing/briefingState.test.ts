import { describe, expect, it, vi } from "vitest";
import { downloadDossierExportFile } from "../../api/client";
import type { DossierExportView, IntelligenceDossierView } from "../../api/types";
import {
  buildDossierExportRequest,
  buildDossierPreviewRequest,
  canExportBriefing,
  canPreviewBriefing,
  createInitialBriefingState,
  downloadBriefingExport,
  orderedSections,
  toggleFocusEntity,
  toggleSection,
} from "./briefingState";

vi.mock("../../api/client", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../../api/client")>();
  return {
    ...actual,
    downloadDossierExportFile: vi.fn(),
  };
});

function previewFixture(): IntelligenceDossierView {
  return {
    investigation_id: "case-1",
    case_name: "Example Corp",
    title: "Brief",
    effective_marking: "tlp:green",
    generated_at: "2024-06-01T12:00:00Z",
    redacted_entity_count: 0,
    redacted_evidence_count: 0,
    redacted_relationship_count: 0,
    sections: ["executive_summary"],
  };
}

describe("briefingState", () => {
  it("creates initial state with all sections and case marking ceiling", () => {
    const state = createInitialBriefingState("tlp:amber", "Nightwatch");
    expect(state.title).toContain("Nightwatch");
    expect(state.ceiling).toBe("tlp:amber");
    expect(state.sections).toHaveLength(6);
    expect(state.focusEntityIds).toEqual([]);
    expect(state.reason).toBe("");
    expect(createInitialBriefingState("unmarked", "Open").ceiling).toBe("");
  });

  it("toggles sections in canonical order and focus entities", () => {
    const withoutTimeline = toggleSection(
      ["executive_summary", "timeline", "custody_attestation"],
      "timeline",
    );
    expect(withoutTimeline).toEqual(["executive_summary", "custody_attestation"]);
    expect(toggleSection(withoutTimeline, "key_entities")).toEqual([
      "executive_summary",
      "key_entities",
      "custody_attestation",
    ]);
    expect(orderedSections(["timeline", "executive_summary"])).toEqual([
      "executive_summary",
      "timeline",
    ]);
    expect(toggleFocusEntity(["a"], "b")).toEqual(["a", "b"]);
    expect(toggleFocusEntity(["a", "b"], "a")).toEqual(["b"]);
  });

  it("gates preview and export on sections, preview, and reason", () => {
    expect(canPreviewBriefing({ sections: ["timeline"], busy: false })).toBe(true);
    expect(canPreviewBriefing({ sections: [], busy: false })).toBe(false);
    expect(canPreviewBriefing({ sections: ["timeline"], busy: true })).toBe(false);
    const preview = previewFixture();
    expect(
      canExportBriefing({
        sections: ["timeline"],
        reason: "share",
        busy: false,
        preview,
      }),
    ).toBe(true);
    expect(
      canExportBriefing({
        sections: ["timeline"],
        reason: "  ",
        busy: false,
        preview,
      }),
    ).toBe(false);
    expect(
      canExportBriefing({
        sections: ["timeline"],
        reason: "share",
        busy: false,
        preview: null,
      }),
    ).toBe(false);
  });

  it("builds preview and export request bodies", () => {
    const state = createInitialBriefingState("tlp:green", "Example");
    state.title = "  Board brief  ";
    state.sections = ["timeline", "executive_summary"];
    state.focusEntityIds = ["ent-2", "ent-1"];
    state.reason = "  partner readout ";
    const preview = buildDossierPreviewRequest(state);
    expect(preview).toEqual({
      ceiling: "tlp:green",
      title: "Board brief",
      sections: ["executive_summary", "timeline"],
      focus_entity_ids: ["ent-2", "ent-1"],
    });
    const exported = buildDossierExportRequest(state, "html");
    expect(exported.format).toBe("html");
    expect(exported.reason).toBe("partner readout");
    const open = createInitialBriefingState("unmarked", "Open");
    open.title = "   ";
    expect(buildDossierPreviewRequest(open).ceiling).toBeUndefined();
    expect(buildDossierPreviewRequest(open).title).toBeUndefined();
  });

  it("downloads via the client blob helper", () => {
    const exportView: DossierExportView = {
      investigation_id: "case-1",
      format: "markdown",
      filename: "brief.md",
      content_type: "text/markdown; charset=utf-8",
      payload_sha256: "sha",
      byte_length: 4,
      payload: "# ok",
      audit_entry_id: "a1",
    };
    downloadBriefingExport(exportView);
    expect(downloadDossierExportFile).toHaveBeenCalledWith(exportView);
  });
});
