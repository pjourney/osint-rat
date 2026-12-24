import { describe, expect, it } from "vitest";
import type {
  AchMatrix,
  CorroborationReport,
  Finding,
  Hypothesis,
  HypothesisEvidence,
  Source,
} from "../../api/types";
import {
  activeHypothesesOnly,
  bucketCorroborationClaims,
  buildAdmiraltyGrid,
  computeAchTelemetry,
  computeEvidenceDiagnosticity,
  createInitialAchState,
  filterClaimItems,
  filterDiagnosticEvidenceRows,
  filterSourcesByAdmiraltyCell,
  heatIntensity,
  leadingHypothesis,
  maxAdmiraltyCellCount,
  parseAdmiraltyCode,
  patchAchState,
  rankHypothesesByInconsistency,
  stanceDisplayLabel,
  weightScore,
} from "./achState";

function hypothesis(
  partial: Partial<Hypothesis> & Pick<Hypothesis, "id" | "seq" | "title">,
): Hypothesis {
  return {
    investigation_id: "c1",
    statement: "",
    status: "open",
    marking: "unmarked",
    provenance: "analyst",
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
    ...partial,
  };
}

function link(
  partial: Partial<HypothesisEvidence> &
    Pick<
      HypothesisEvidence,
      "hypothesis_id" | "evidence_id" | "stance" | "weight"
    >,
): HypothesisEvidence {
  return {
    id: `${partial.hypothesis_id}-${partial.evidence_id}`,
    investigation_id: "c1",
    evidence_kind: "source",
    rationale: "",
    provenance: "analyst",
    created_at: "2024-01-01T00:00:00Z",
    ...partial,
  };
}

describe("achState", () => {
  it("creates initial state with optional TLP ceiling seed", () => {
    expect(createInitialAchState("unmarked").maxMarking).toBe("");
    expect(createInitialAchState("tlp:green").maxMarking).toBe("tlp:green");
    expect(createInitialAchState("tlp:red").maxMarking).toBe("");
    expect(patchAchState(createInitialAchState(), { diagnosticOnly: true }).diagnosticOnly).toBe(
      true,
    );
  });

  it("maps evidence weights to Heuer scores", () => {
    expect(weightScore("low")).toBe(1);
    expect(weightScore("medium")).toBe(2);
    expect(weightScore("high")).toBe(3);
  });

  it("ranks hypotheses by fewest weighted inconsistencies with clear tie-breaks", () => {
    const hypotheses = [
      hypothesis({ id: "h1", seq: 1, title: "Registrar takeover" }),
      hypothesis({ id: "h2", seq: 2, title: "Benign CDN" }),
      hypothesis({ id: "h3", seq: 3, title: "Misconfig" }),
    ];
    const evidence = [
      link({
        hypothesis_id: "h1",
        evidence_id: "s1",
        stance: "refutes",
        weight: "high",
      }),
      link({
        hypothesis_id: "h2",
        evidence_id: "s1",
        stance: "supports",
        weight: "medium",
      }),
      link({
        hypothesis_id: "h3",
        evidence_id: "s1",
        stance: "supports",
        weight: "medium",
      }),
      link({
        hypothesis_id: "h3",
        evidence_id: "s2",
        stance: "refutes",
        weight: "low",
      }),
    ];
    const ranked = rankHypothesesByInconsistency(hypotheses, evidence);
    expect(ranked.map((row) => row.hypothesisId)).toEqual(["h2", "h3", "h1"]);
    expect(ranked[0]?.rank).toBe(1);
    expect(ranked[0]?.inconsistencyScore).toBe(0);
    expect(ranked[0]?.supportScore).toBe(2);
    expect(ranked[1]?.inconsistencyScore).toBe(1);
    expect(ranked[2]?.inconsistencyScore).toBe(3);
  });

  it("breaks equal inconsistency by support then seq then id", () => {
    const hypotheses = [
      hypothesis({ id: "hb", seq: 2, title: "B" }),
      hypothesis({ id: "ha", seq: 1, title: "A" }),
    ];
    const evidence = [
      link({
        hypothesis_id: "ha",
        evidence_id: "s1",
        stance: "supports",
        weight: "low",
      }),
      link({
        hypothesis_id: "hb",
        evidence_id: "s1",
        stance: "supports",
        weight: "high",
      }),
    ];
    const ranked = rankHypothesesByInconsistency(hypotheses, evidence);
    expect(ranked[0]?.hypothesisId).toBe("hb");
    expect(ranked[1]?.hypothesisId).toBe("ha");
  });

  it("marks evidence diagnostic only when stances differentiate hypotheses", () => {
    const evidence = [
      link({
        hypothesis_id: "h1",
        evidence_id: "s1",
        stance: "supports",
        weight: "medium",
      }),
      link({
        hypothesis_id: "h2",
        evidence_id: "s1",
        stance: "refutes",
        weight: "high",
      }),
      link({
        hypothesis_id: "h1",
        evidence_id: "s2",
        stance: "supports",
        weight: "medium",
      }),
      link({
        hypothesis_id: "h2",
        evidence_id: "s2",
        stance: "supports",
        weight: "low",
      }),
    ];
    const rows = computeEvidenceDiagnosticity(evidence);
    expect(rows).toHaveLength(2);
    expect(rows[0]?.evidenceId).toBe("s1");
    expect(rows[0]?.diagnostic).toBe(true);
    expect(rows[0]?.diagnosticityScore).toBe(2 * 3);
    expect(rows[1]?.evidenceId).toBe("s2");
    expect(rows[1]?.diagnostic).toBe(false);
    expect(rows[1]?.diagnosticityScore).toBe(0);
  });

  it("filters diagnostic-only evidence rows", () => {
    const rows = [
      {
        evidence_kind: "source" as const,
        evidence_id: "s1",
        diagnostic: true,
        diagnosticity_score: 6,
        cells: [],
      },
      {
        evidence_kind: "source" as const,
        evidence_id: "s2",
        diagnostic: false,
        diagnosticity_score: 0,
        cells: [],
      },
    ];
    expect(filterDiagnosticEvidenceRows(rows, false)).toHaveLength(2);
    expect(filterDiagnosticEvidenceRows(rows, true).map((row) => row.evidence_id)).toEqual([
      "s1",
    ]);
  });

  it("builds a 6×6 NATO Admiralty A1–F6 heatmap from sources and findings", () => {
    const sources: Source[] = [
      {
        id: "s1",
        investigation_id: "c1",
        seq: 1,
        kind: "http",
        title: "WHOIS",
        provenance: "collected",
        created_at: "2024-01-01T00:00:00Z",
        admiralty: "A1",
      },
      {
        id: "s2",
        investigation_id: "c1",
        seq: 2,
        kind: "dns",
        title: "DNS",
        provenance: "collected",
        created_at: "2024-01-01T00:00:00Z",
        admiralty: "B2",
      },
      {
        id: "s3",
        investigation_id: "c1",
        seq: 3,
        kind: "http",
        title: "Blog",
        provenance: "external",
        created_at: "2024-01-01T00:00:00Z",
        admiralty: null,
      },
    ];
    const findings: Finding[] = [
      {
        id: "f1",
        investigation_id: "c1",
        seq: 1,
        title: "TLS mismatch",
        details: "",
        confidence: "medium",
        provenance: "analyst",
        source_ids: ["s1"],
        marking: "tlp:green",
        admiralty: "A1",
        created_at: "2024-01-01T00:00:00Z",
        updated_at: "2024-01-01T00:00:00Z",
      },
    ];
    const grid = buildAdmiraltyGrid(sources, findings);
    expect(grid.cells).toHaveLength(36);
    expect(grid.gradedSources).toBe(3);
    expect(grid.ungradedSources).toBe(1);
    const a1 = grid.cells.find((cell) => cell.code === "A1");
    expect(a1?.count).toBe(2);
    expect(a1?.sourceIds).toEqual(["f1", "s1"]);
    expect(maxAdmiraltyCellCount(grid)).toBe(2);
    expect(heatIntensity(2, 2)).toBe(1);
    expect(heatIntensity(0, 2)).toBe(0);
    const filtered = filterSourcesByAdmiraltyCell(sources, findings, "A", "1");
    expect(filtered.sources.map((item) => item.id)).toEqual(["s1"]);
    expect(filtered.findings.map((item) => item.id)).toEqual(["f1"]);
  });

  it("parses Admiralty codes and rejects invalid grades", () => {
    expect(parseAdmiraltyCode("a1")).toEqual({
      reliability: "A",
      credibility: "1",
    });
    expect(parseAdmiraltyCode("G1")).toBeNull();
    expect(parseAdmiraltyCode("A7")).toBeNull();
    expect(parseAdmiraltyCode("")).toBeNull();
  });

  it("buckets corroboration claims into corroborated / contested / single-source", () => {
    const report: CorroborationReport = {
      claims: [
        {
          kind: "assertion",
          claim_key: "mx",
          entity_id: "e1",
          assertion_ids: ["a1"],
          finding_ids: [],
          source_ids: ["s1", "s2"],
          origins: ["o1", "o2"],
          distinct_sources: 2,
          distinct_origins: 2,
          status: "corroborated",
          circular_warnings: [],
        },
        {
          kind: "finding",
          claim_key: "dns",
          entity_id: "e2",
          assertion_ids: [],
          finding_ids: ["f1"],
          source_ids: ["s3"],
          origins: ["o3"],
          distinct_sources: 1,
          distinct_origins: 1,
          status: "single_origin_echo",
          circular_warnings: [],
        },
        {
          kind: "assertion",
          claim_key: "owner",
          entity_id: null,
          assertion_ids: ["a2"],
          finding_ids: [],
          source_ids: ["s4"],
          origins: ["o4"],
          distinct_sources: 1,
          distinct_origins: 1,
          status: "uncorroborated",
          circular_warnings: ["cycle"],
        },
      ],
      corroborated: 1,
      single_origin_echo: 1,
      uncorroborated: 1,
      circular_warning_count: 1,
    };
    const items = bucketCorroborationClaims(report);
    expect(items.map((item) => item.bucket)).toEqual([
      "corroborated",
      "contested",
      "single_source",
    ]);
    expect(filterClaimItems(items, "contested")).toHaveLength(1);
  });

  it("computes executive telemetry from matrix + corroboration", () => {
    const matrix: AchMatrix = {
      hypotheses: [
        {
          hypothesis_id: "h2",
          seq: 2,
          title: "Benign CDN",
          status: "open",
          supports_count: 1,
          refutes_count: 0,
          neutral_count: 0,
          inconsistency_score: 0,
          support_score: 2,
          rank: 1,
        },
      ],
      evidence: [
        {
          evidence_kind: "source",
          evidence_id: "s1",
          diagnostic: true,
          diagnosticity_score: 6,
          cells: [],
        },
      ],
    };
    const telemetry = computeAchTelemetry({
      matrix,
      corroboration: {
        claims: [
          {
            kind: "finding",
            claim_key: "dns",
            entity_id: null,
            assertion_ids: [],
            finding_ids: [],
            source_ids: ["s1"],
            origins: ["o1"],
            distinct_sources: 1,
            distinct_origins: 1,
            status: "single_origin_echo",
            circular_warnings: [],
          },
        ],
        corroborated: 0,
        single_origin_echo: 1,
        uncorroborated: 0,
        circular_warning_count: 0,
      },
      maxMarking: "tlp:amber",
    });
    expect(telemetry.activeHypotheses).toBe(1);
    expect(telemetry.diagnosticEvidence).toBe(1);
    expect(telemetry.leadingHypothesisTitle).toBe("Benign CDN");
    expect(telemetry.leadingInconsistency).toBe(0);
    expect(telemetry.singleSourceClaims).toBe(1);
    expect(telemetry.activeCeiling).toBe("tlp:amber");
    expect(leadingHypothesis(matrix)?.hypothesis_id).toBe("h2");
  });

  it("exposes stance display labels and active hypothesis filtering", () => {
    expect(stanceDisplayLabel("supports")).toBe("Consistent");
    expect(stanceDisplayLabel("refutes")).toBe("Inconsistent");
    expect(stanceDisplayLabel("neutral")).toBe("Neutral");
    expect(stanceDisplayLabel(null)).toBe("N/A");
    const hypotheses = [
      hypothesis({ id: "h1", seq: 1, title: "Open", status: "open" }),
      hypothesis({ id: "h2", seq: 2, title: "Done", status: "archived" }),
    ];
    expect(activeHypothesesOnly(hypotheses).map((item) => item.id)).toEqual(["h1"]);
  });
});
