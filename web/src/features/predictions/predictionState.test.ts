import { describe, expect, it } from "vitest";
import type { LinkPredictionReport, PredictedLink } from "../../api/types";
import {
  buildAchHypothesisDraft,
  classifyScoreTier,
  collectKindPairs,
  computeCompositeScore,
  computePredictionTelemetry,
  createInitialPredictionUiState,
  highlightEntityIdsForLead,
  kindPairLabel,
  predictionLeadKey,
  rankAndFilterPredictions,
  selectPredictionLead,
  setPredictionEntityId,
  setPredictionKindPair,
  setPredictionLimit,
  setPredictionMaxMarking,
  setPredictionMinCommon,
  setPredictionSearch,
  setPredictionTier,
  tierTone,
} from "./predictionState";

function lead(overrides: Partial<PredictedLink> = {}): PredictedLink {
  return {
    from_id: "a",
    to_id: "b",
    from_label: "Alpha Domain",
    to_label: "Beta IP",
    from_kind: "domain",
    to_kind: "ip",
    adamic_adar: 2.0,
    jaccard: 0.5,
    common_neighbors: 3,
    preferential_attachment: 8,
    shared_neighbor_ids: ["w", "x"],
    shared_neighbor_labels: ["Pivot W", "Pivot X"],
    provenance: "ANL",
    rationale: "3 shared neighbors: Pivot W, Pivot X",
    ...overrides,
  };
}

function report(predictions: PredictedLink[]): LinkPredictionReport {
  return {
    predictions,
    entity_id: null,
    min_common_neighbors: 1,
    limit: 20,
    rank_by: "adamic_adar",
    candidate_count: predictions.length,
    analytical_lead_only: true,
    never_auto_link: true,
    never_writes_store: true,
  };
}

describe("classifyScoreTier", () => {
  it("classifies Strong / Moderate / Exploratory from AA and common neighbors", () => {
    expect(classifyScoreTier(lead({ adamic_adar: 1.6, common_neighbors: 1 }))).toBe("Strong");
    expect(classifyScoreTier(lead({ adamic_adar: 0.2, common_neighbors: 3 }))).toBe("Strong");
    expect(classifyScoreTier(lead({ adamic_adar: 0.7, common_neighbors: 1 }))).toBe("Moderate");
    expect(classifyScoreTier(lead({ adamic_adar: 0.1, common_neighbors: 2 }))).toBe("Moderate");
    expect(classifyScoreTier(lead({ adamic_adar: 0.1, common_neighbors: 1 }))).toBe("Exploratory");
  });
});

describe("computeCompositeScore", () => {
  it("returns a deterministic score in [0, 1]", () => {
    const strong = computeCompositeScore(lead());
    const weak = computeCompositeScore(
      lead({
        adamic_adar: 0.1,
        jaccard: 0.05,
        common_neighbors: 1,
        preferential_attachment: 1,
      }),
    );
    expect(strong).toBeGreaterThan(weak);
    expect(strong).toBeGreaterThanOrEqual(0);
    expect(strong).toBeLessThanOrEqual(1);
    expect(computeCompositeScore(lead())).toBe(strong);
  });
});

describe("rankAndFilterPredictions", () => {
  const strong = lead({
    from_id: "s1",
    to_id: "s2",
    from_label: "Strong A",
    to_label: "Strong B",
    adamic_adar: 2.5,
    common_neighbors: 4,
  });
  const moderate = lead({
    from_id: "m1",
    to_id: "m2",
    from_label: "Moderate A",
    to_label: "Moderate B",
    from_kind: "email",
    to_kind: "person",
    adamic_adar: 0.6,
    common_neighbors: 2,
  });
  const exploratory = lead({
    from_id: "e1",
    to_id: "e2",
    from_label: "Explore A",
    to_label: "Explore B",
    from_kind: "hostname",
    to_kind: "hostname",
    adamic_adar: 0.2,
    common_neighbors: 1,
  });

  it("sorts Strong before Moderate before Exploratory", () => {
    const state = createInitialPredictionUiState();
    const ranked = rankAndFilterPredictions(report([exploratory, moderate, strong]), state);
    expect(ranked.map((item) => item.tier)).toEqual(["Strong", "Moderate", "Exploratory"]);
    expect(ranked[0]?.key).toBe(predictionLeadKey(strong));
  });

  it("filters by tier, kind pair, min common, and search", () => {
    let state = createInitialPredictionUiState();
    state = setPredictionTier(state, "Moderate");
    expect(rankAndFilterPredictions(report([strong, moderate, exploratory]), state)).toHaveLength(
      1,
    );

    state = createInitialPredictionUiState();
    state = setPredictionKindPair(state, kindPairLabel("email", "person"));
    expect(
      rankAndFilterPredictions(report([strong, moderate, exploratory]), state).map(
        (item) => item.key,
      ),
    ).toEqual([predictionLeadKey(moderate)]);

    state = createInitialPredictionUiState();
    state = setPredictionMinCommon(state, 3);
    expect(rankAndFilterPredictions(report([strong, moderate, exploratory]), state)).toHaveLength(
      1,
    );

    state = createInitialPredictionUiState();
    state = setPredictionSearch(state, "explore b");
    expect(
      rankAndFilterPredictions(report([strong, moderate, exploratory]), state).map(
        (item) => item.lead.to_label,
      ),
    ).toEqual(["Explore B"]);
  });

  it("returns empty for a null report", () => {
    expect(rankAndFilterPredictions(null, createInitialPredictionUiState())).toEqual([]);
  });
});

describe("buildAchHypothesisDraft", () => {
  it("cites exact neighbor labels and ANL scores without fabricating facts", () => {
    const draft = buildAchHypothesisDraft(lead());
    expect(draft.title).toContain("Alpha Domain");
    expect(draft.title).toContain("Beta IP");
    expect(draft.statement).toContain("Pivot W, Pivot X");
    expect(draft.statement).toContain("Adamic–Adar=2.000");
    expect(draft.statement).toContain("Jaccard=0.500");
    expect(draft.statement).toContain("Preferential Attachment=8.000");
    expect(draft.statement).toContain("does not create a relationship");
    expect(draft.notes).toContain("ANL");
    expect(draft.notes).toContain(lead().rationale);
  });
});

describe("ui state helpers", () => {
  it("updates filters and toggles selected lead", () => {
    let state = createInitialPredictionUiState("tlp:green");
    expect(state.maxMarking).toBe("tlp:green");
    state = setPredictionEntityId(state, "e1");
    state = setPredictionLimit(state, 50);
    state = setPredictionMaxMarking(state, "tlp:amber");
    state = selectPredictionLead(state, "a:b");
    expect(state).toMatchObject({
      entityId: "e1",
      limit: 50,
      maxMarking: "tlp:amber",
      selectedLeadKey: "a:b",
    });
    state = selectPredictionLead(state, "a:b");
    expect(state.selectedLeadKey).toBeNull();
  });

  it("collects sorted kind pairs and highlight ids", () => {
    expect(collectKindPairs([lead(), lead({ from_kind: "ip", to_kind: "domain" })])).toEqual([
      "domain ↔ ip",
    ]);
    expect(highlightEntityIdsForLead(lead())).toEqual(["a", "b", "w", "x"]);
    expect(tierTone("Strong")).toBe("var(--ok)");
  });

  it("computes telemetry from ranked leads", () => {
    const ranked = rankAndFilterPredictions(
      report([
        lead({ adamic_adar: 2, common_neighbors: 4 }),
        lead({
          from_id: "x",
          to_id: "y",
          adamic_adar: 0.2,
          common_neighbors: 1,
        }),
      ]),
      createInitialPredictionUiState(),
    );
    const telemetry = computePredictionTelemetry(ranked, "tlp:clear");
    expect(telemetry.totalCandidates).toBe(2);
    expect(telemetry.strongLeads).toBe(1);
    expect(telemetry.averageSharedNeighbors).toBe(2.5);
    expect(telemetry.activeCeiling).toBe("tlp:clear");
  });
});
