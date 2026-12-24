import { describe, expect, it } from "vitest";
import type {
  CaseEvent,
  Entity,
  Finding,
  Hypothesis,
} from "../../api/types";
import {
  EMPTY_PINS,
  buildComposedDossier,
  clearPins,
  effectiveMarking,
  markingExceeds,
  markingRank,
  movePinned,
  parseMarking,
  pinAllVisible,
  pinItem,
  unpinItem,
} from "./dossierBuilder";

const CASE_ID = "11111111-1111-1111-1111-111111111111";
const CANARY = "CANARY_RED_DOSSIER_99";

function entity(partial: Partial<Entity> & Pick<Entity, "id" | "seq" | "value">): Entity {
  return {
    investigation_id: CASE_ID,
    kind: "domain",
    label: "",
    notes: "",
    provenance: "collected",
    fields: [],
    source_ids: [],
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
    ...partial,
  };
}

function finding(
  partial: Partial<Finding> & Pick<Finding, "id" | "seq" | "title">,
): Finding {
  return {
    investigation_id: CASE_ID,
    details: "",
    confidence: "medium",
    provenance: "analyst",
    source_ids: [],
    marking: "unmarked",
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
    ...partial,
  };
}

function hypothesis(
  partial: Partial<Hypothesis> & Pick<Hypothesis, "id" | "seq" | "title">,
): Hypothesis {
  return {
    investigation_id: CASE_ID,
    statement: "",
    status: "open",
    marking: "unmarked",
    provenance: "agent",
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
    ...partial,
  };
}

function event(
  partial: Partial<CaseEvent> & Pick<CaseEvent, "id" | "seq" | "title">,
): CaseEvent {
  return {
    investigation_id: CASE_ID,
    provenance: "external",
    created_at: "2024-01-01T00:00:00Z",
    ...partial,
  };
}

describe("marking hierarchy", () => {
  it("matches Rust sensitivity ordering", () => {
    expect(markingRank("unmarked")).toBeLessThan(markingRank("tlp:clear"));
    expect(markingRank("tlp:clear")).toBeLessThan(markingRank("tlp:green"));
    expect(markingRank("tlp:green")).toBeLessThan(markingRank("tlp:amber"));
    expect(markingRank("tlp:amber")).toBeLessThan(markingRank("tlp:amber+strict"));
    expect(markingRank("tlp:amber+strict")).toBeLessThan(markingRank("tlp:red"));
    expect(markingExceeds("tlp:red", "tlp:green")).toBe(true);
    expect(markingExceeds("tlp:green", "tlp:green")).toBe(false);
    expect(effectiveMarking("tlp:clear", "tlp:red")).toBe("tlp:red");
    expect(parseMarking("TLP:AMBER")).toBe("tlp:amber");
  });
});

describe("pin state transitions", () => {
  it("pins, unpins, reorders, pin-all, and clear deterministically", () => {
    let pins = EMPTY_PINS;
    pins = pinItem(pins, "entity", "a");
    pins = pinItem(pins, "entity", "b");
    pins = pinItem(pins, "entity", "c");
    expect(pins.entities).toEqual(["a", "b", "c"]);
    pins = movePinned(pins, "entity", "c", "up");
    expect(pins.entities).toEqual(["a", "c", "b"]);
    pins = movePinned(pins, "entity", "a", "down");
    expect(pins.entities).toEqual(["c", "a", "b"]);
    pins = unpinItem(pins, "entity", "a");
    expect(pins.entities).toEqual(["c", "b"]);
    pins = pinAllVisible(pins, "finding", ["f1", "f2", "f1"]);
    expect(pins.findings).toEqual(["f1", "f2"]);
    pins = clearPins(pins, "finding");
    expect(pins.findings).toEqual([]);
    pins = clearPins(pins);
    expect(pins).toEqual(EMPTY_PINS);
  });
});

describe("buildComposedDossier", () => {
  it("filters above-ceiling pins and never leaks redacted bodies", () => {
    const entities = [
      entity({
        id: "e-clear",
        seq: 1,
        value: "clear.example",
        label: "Clear host",
        fields: [["marking", "tlp:clear"]],
      }),
      entity({
        id: "e-red",
        seq: 2,
        value: CANARY,
        label: `Secret ${CANARY}`,
        provenance: "analyst",
        fields: [["marking", "tlp:red"]],
      }),
    ];
    const findings = [
      finding({
        id: "f-green",
        seq: 1,
        title: "Green finding",
        details: "safe details",
        marking: "tlp:green",
        provenance: "collected",
        admiralty: "B2",
      }),
      finding({
        id: "f-red",
        seq: 2,
        title: "Red finding",
        details: CANARY,
        marking: "tlp:red",
        provenance: "agent",
      }),
    ];
    const hypotheses = [
      hypothesis({
        id: "h1",
        seq: 1,
        title: "AI hypothesis",
        statement: "agent-authored claim",
        marking: "tlp:clear",
        provenance: "agent",
      }),
    ];
    const events = [
      event({
        id: "c1",
        seq: 1,
        title: "Kickoff",
        description: "public event",
        provenance: "external",
      }),
      event({
        id: "c-red",
        seq: 2,
        title: "Secret event",
        description: CANARY,
        fields: [["marking", "tlp:red"]],
      }),
    ];

    const dossier = buildComposedDossier({
      title: "Brief",
      summary: "Exec",
      caseId: CASE_ID,
      caseName: "Example",
      caseMarking: "tlp:clear",
      caseUpdatedAt: "2024-06-01T12:00:00Z",
      ceiling: "tlp:green",
      pins: {
        entities: ["e-clear", "e-red"],
        findings: ["f-green", "f-red"],
        hypotheses: ["h1"],
        events: ["c1", "c-red"],
      },
      entities,
      findings,
      hypotheses,
      events,
      verify: {
        investigation_id: CASE_ID,
        name: "Example",
        valid: true,
        entry_count: 3,
        head_hash: "abc123deadbeef",
        first_broken_index: null,
        error: null,
      },
    });

    expect(dossier.redacted).toHaveLength(3);
    expect(dossier.included).toHaveLength(4);
    const serialized = JSON.stringify(dossier.included);
    expect(serialized).not.toContain(CANARY);
    expect(dossier.redacted.every((entry) => !("body" in entry))).toBe(true);
    expect(dossier.redacted.map((entry) => entry.shortRef).sort()).toEqual([
      "C-2",
      "E-2",
      "F-2",
    ]);

    const includedBodies = dossier.included.map((item) => item.body).join("\n");
    expect(includedBodies).toContain("clear.example");
    expect(includedBodies).toContain("safe details");
    expect(includedBodies).toContain("public event");
    expect(includedBodies).not.toContain(CANARY);

    const ai = dossier.included.find((item) => item.kind === "hypothesis");
    expect(ai?.provenanceBadge).toBe("AI");
    expect(ai?.provenance).toBe("agent");

    const greenFinding = dossier.included.find((item) => item.id === "f-green");
    expect(greenFinding?.provenanceBadge).toBe("COL");
    expect(greenFinding?.admiralty).toBe("B2");

    const ext = dossier.included.find((item) => item.id === "c1");
    expect(ext?.provenanceBadge).toBe("EXT");

    expect(dossier.auditStatus).toBe("VERIFIED");
    expect(dossier.auditHeadHash).toBe("abc123deadbeef");
    expect(dossier.generatedAt).toBe("2024-06-01T12:00:00Z");
  });

  it("preserves pin order within each section", () => {
    const findings = [
      finding({ id: "f1", seq: 1, title: "One", marking: "tlp:clear" }),
      finding({ id: "f2", seq: 2, title: "Two", marking: "tlp:clear" }),
      finding({ id: "f3", seq: 3, title: "Three", marking: "tlp:clear" }),
    ];
    const dossier = buildComposedDossier({
      title: "Order",
      summary: "",
      caseId: CASE_ID,
      caseName: "Case",
      caseMarking: "tlp:clear",
      caseUpdatedAt: "2024-01-01T00:00:00Z",
      ceiling: "tlp:red",
      pins: {
        ...EMPTY_PINS,
        findings: ["f3", "f1", "f2"],
      },
      entities: [],
      findings,
      hypotheses: [],
      events: [],
    });
    expect(dossier.included.map((item) => item.id)).toEqual(["f3", "f1", "f2"]);
  });
});
