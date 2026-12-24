import { describe, expect, it } from "vitest";
import {
  addNotebookSection,
  applyNotebookTemplate,
  buildNotebookExportRequest,
  buildNotebookPreviewRequest,
  citationToken,
  createInitialNotebookState,
  insertCitationIntoActiveTarget,
  insertCitationToken,
  moveNotebookSection,
  removeNotebookSection,
  updateNotebookSection,
} from "./notebookState";

describe("notebookState", () => {
  it("creates a titled starter notebook with one assessment section", () => {
    const state = createInitialNotebookState("Nightwatch");
    expect(state.title).toBe("Nightwatch — Investigator Notebook");
    expect(state.sections).toHaveLength(1);
    expect(state.sections[0]?.heading).toBe("Assessment");
  });

  it("applies deterministic starter templates", () => {
    const initial = createInitialNotebookState("Case A");
    const brief = applyNotebookTemplate(initial, "executive_intelligence_brief", "Case A");
    expect(brief.title).toContain("Executive Intelligence Brief");
    expect(brief.sections.map((section) => section.heading)).toEqual([
      "Key Judgments",
      "Outlook",
    ]);
    const attribution = applyNotebookTemplate(
      initial,
      "entity_attribution_assessment",
      "Case A",
    );
    expect(attribution.sections).toHaveLength(3);
    const ach = applyNotebookTemplate(initial, "ach_findings_memorandum", "Case A");
    expect(ach.sections[0]?.heading).toBe("Hypotheses");
  });

  it("adds, updates, reorders, and removes sections", () => {
    let state = createInitialNotebookState("Case A");
    state = addNotebookSection(state);
    expect(state.sections).toHaveLength(2);
    const secondId = state.sections[1]?.id ?? "";
    state = updateNotebookSection(state, secondId, {
      heading: "Links",
      body: "See graph.",
    });
    expect(state.sections[1]?.heading).toBe("Links");
    state = moveNotebookSection(state, secondId, "up");
    expect(state.sections[0]?.id).toBe(secondId);
    state = removeNotebookSection(state, secondId);
    expect(state.sections).toHaveLength(1);
  });

  it("inserts citation tokens at the caret and into the active section", () => {
    expect(citationToken("entity", "abc")).toBe("[[entity:abc]]");
    const inserted = insertCitationToken("Lead judgment.", "evidence", "ev-1", 4);
    expect(inserted.text).toContain("[[evidence:ev-1]]");
    let state = createInitialNotebookState("Case A");
    state = insertCitationIntoActiveTarget(state, "hypothesis", "h-1");
    expect(state.sections[0]?.body).toContain("[[hypothesis:h-1]]");
  });

  it("builds preview and export requests with TLP and bi-temporal context", () => {
    const state = {
      ...createInitialNotebookState("Case A"),
      author: "Analyst",
      executiveSummary: "Summary",
    };
    const preview = buildNotebookPreviewRequest(state, {
      maxMarking: "tlp:green",
      asOf: "2024-06-01T00:00:00Z",
      knownAt: "2024-06-02T00:00:00Z",
    });
    expect(preview.max_marking).toBe("tlp:green");
    expect(preview.as_of).toBe("2024-06-01T00:00:00Z");
    expect(preview.known_at).toBe("2024-06-02T00:00:00Z");
    const exported = buildNotebookExportRequest(state, "html", {
      maxMarking: "tlp:green",
    });
    expect(exported.format).toBe("html");
  });
});
