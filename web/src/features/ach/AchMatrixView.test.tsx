import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type {
  AchMatrix,
  CorroborationReport,
  Entity,
  Finding,
  Hypothesis,
  Source,
} from "../../api/types";
import { AchMatrixView } from "./AchMatrixView";

const hypotheses: Hypothesis[] = [
  {
    id: "h1",
    investigation_id: "c1",
    seq: 1,
    title: "Compromised registrar",
    statement: "Account takeover",
    status: "open",
    marking: "unmarked",
    provenance: "analyst",
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
  },
  {
    id: "h2",
    investigation_id: "c1",
    seq: 2,
    title: "Benign CDN",
    statement: "",
    status: "open",
    marking: "unmarked",
    provenance: "agent",
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
  },
];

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
    {
      hypothesis_id: "h1",
      seq: 1,
      title: "Compromised registrar",
      status: "open",
      supports_count: 0,
      refutes_count: 1,
      neutral_count: 0,
      inconsistency_score: 3,
      support_score: 0,
      rank: 2,
    },
  ],
  evidence: [
    {
      evidence_kind: "source",
      evidence_id: "s1",
      diagnostic: true,
      diagnosticity_score: 6,
      cells: [
        { hypothesis_id: "h1", stance: "refutes", weight: "high" },
        { hypothesis_id: "h2", stance: "supports", weight: "medium" },
      ],
    },
  ],
};

const corroboration: CorroborationReport = {
  claims: [
    {
      kind: "finding",
      claim_key: "dns",
      entity_id: null,
      assertion_ids: [],
      finding_ids: [],
      source_ids: ["s1"],
      origins: ["mirror"],
      distinct_sources: 1,
      distinct_origins: 1,
      status: "single_origin_echo",
      circular_warnings: ["echo chain"],
    },
  ],
  corroborated: 0,
  single_origin_echo: 1,
  uncorroborated: 0,
  circular_warning_count: 1,
};

const sources: Source[] = [
  {
    id: "s1",
    investigation_id: "c1",
    seq: 1,
    kind: "http",
    title: "WHOIS snapshot",
    url: "https://example.test",
    provenance: "collected",
    created_at: "2024-01-01T00:00:00Z",
    admiralty: "B2",
  },
];

const findings: Finding[] = [];
const entities: Entity[] = [];

function createClient(overrides: Partial<ApiClient> = {}): ApiClient {
  return {
    listHypotheses: vi.fn(async () => ({ hypotheses })),
    getAchMatrix: vi.fn(async () => matrix),
    listHypothesisEvidence: vi.fn(async () => ({
      evidence: [
        {
          id: "l1",
          investigation_id: "c1",
          hypothesis_id: "h1",
          evidence_kind: "source",
          evidence_id: "s1",
          stance: "refutes",
          weight: "high",
          rationale: "",
          provenance: "analyst",
          created_at: "2024-01-01T00:00:00Z",
        },
      ],
    })),
    getCorroboration: vi.fn(async () => corroboration),
    createHypothesis: vi.fn(async () => hypotheses[0]),
    updateHypothesisStatus: vi.fn(async (_id, _hid, status) => ({
      ...hypotheses[0]!,
      status,
    })),
    scoreHypothesisEvidence: vi.fn(async () => ({
      id: "l1",
      investigation_id: "c1",
      hypothesis_id: "h1",
      evidence_kind: "source",
      evidence_id: "s1",
      stance: "supports",
      weight: "medium",
      rationale: "",
      provenance: "analyst",
      created_at: "2024-01-01T00:00:00Z",
    })),
    unlinkHypothesisEvidence: vi.fn(async () => ({
      id: "l1",
      investigation_id: "c1",
      hypothesis_id: "h1",
      evidence_kind: "source",
      evidence_id: "s1",
      stance: "refutes",
      weight: "high",
      rationale: "",
      provenance: "analyst",
      created_at: "2024-01-01T00:00:00Z",
    })),
    ...overrides,
  } as unknown as ApiClient;
}

describe("AchMatrixView", () => {
  it("ranks hypotheses and highlights diagnostic evidence with warnings", async () => {
    render(
      <AchMatrixView
        client={createClient()}
        caseId="c1"
        entities={entities}
        sources={sources}
        findings={findings}
        events={[]}
        onSelectEntity={vi.fn()}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId("ach-matrix-table")).toBeInTheDocument();
    });

    const firstCol = screen.getByTestId("ach-hypothesis-col-2");
    expect(within(firstCol).getByText("Benign CDN")).toBeInTheDocument();
    expect(within(firstCol).getByText(/#1/)).toBeInTheDocument();

    const row = screen.getByTestId("ach-evidence-row-s1");
    expect(row).toHaveAttribute("data-diagnostic", "true");
    expect(within(row).getByTestId("ach-diagnostic-badge")).toHaveTextContent("DIAG 6");
    expect(within(row).getByTestId("admiralty-badge")).toHaveAttribute("data-grade", "B2");
    expect(within(row).getByTestId("ach-single-source")).toHaveTextContent("SINGLE-SOURCE");
    expect(within(row).getByTestId("ach-circular")).toHaveTextContent("CIRCULAR");
    expect(within(row).getByTestId("provenance-badge")).toHaveAttribute("data-badge", "COL");

    expect(screen.getByTestId("ach-cell-1-s1")).toHaveAttribute("data-score", "I");
    expect(screen.getByTestId("ach-cell-2-s1")).toHaveAttribute("data-score", "C");
  });

  it("cycles an ACH cell through scoring API", async () => {
    const user = userEvent.setup();
    const scoreHypothesisEvidence = vi.fn(async () => ({
      id: "l1",
      investigation_id: "c1",
      hypothesis_id: "h1",
      evidence_kind: "source" as const,
      evidence_id: "s1",
      stance: "neutral" as const,
      weight: "medium" as const,
      rationale: "",
      provenance: "analyst" as const,
      created_at: "2024-01-01T00:00:00Z",
    }));
    const client = createClient({ scoreHypothesisEvidence });

    render(
      <AchMatrixView
        client={client}
        caseId="c1"
        entities={entities}
        sources={sources}
        findings={findings}
        events={[]}
        onSelectEntity={vi.fn()}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId("ach-cell-1-s1")).toBeInTheDocument();
    });

    await user.click(screen.getByTestId("ach-cell-1-s1"));
    await waitFor(() => {
      expect(scoreHypothesisEvidence).toHaveBeenCalledWith("c1", "h1", {
        evidence_kind: "source",
        evidence_id: "s1",
        stance: "neutral",
        weight: "medium",
      });
    });
  });
});
