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
import { AchCorroborationStudio } from "./AchCorroborationStudio";

const hypotheses: Hypothesis[] = [
  {
    id: "h1",
    investigation_id: "c1",
    seq: 1,
    title: "Compromised registrar",
    statement: "Account takeover",
    status: "open",
    marking: "tlp:green",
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
    {
      evidence_kind: "source",
      evidence_id: "s2",
      diagnostic: false,
      diagnosticity_score: 0,
      cells: [
        { hypothesis_id: "h1", stance: "supports", weight: "low" },
        { hypothesis_id: "h2", stance: "supports", weight: "low" },
      ],
    },
  ],
};

const corroboration: CorroborationReport = {
  claims: [
    {
      kind: "finding",
      claim_key: "dns",
      entity_id: "e1",
      assertion_ids: [],
      finding_ids: [],
      source_ids: ["s1"],
      origins: ["mirror"],
      distinct_sources: 1,
      distinct_origins: 1,
      status: "single_origin_echo",
      circular_warnings: ["echo chain"],
    },
    {
      kind: "assertion",
      claim_key: "mx",
      entity_id: "e2",
      assertion_ids: ["a1"],
      finding_ids: [],
      source_ids: ["s1", "s2"],
      origins: ["o1", "o2"],
      distinct_sources: 2,
      distinct_origins: 2,
      status: "corroborated",
      circular_warnings: [],
      strongest_admiralty: "A1",
    },
  ],
  corroborated: 1,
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
  {
    id: "s2",
    investigation_id: "c1",
    seq: 2,
    kind: "dns",
    title: "DNS dump",
    provenance: "collected",
    created_at: "2024-01-01T00:00:00Z",
    admiralty: "A1",
  },
];

const findings: Finding[] = [];
const entities: Entity[] = [
  {
    id: "e1",
    investigation_id: "c1",
    seq: 1,
    kind: "domain",
    value: "example.test",
    label: "example.test",
    notes: "",
    provenance: "collected",
    fields: [],
    source_ids: ["s1"],
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
  },
];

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

describe("AchCorroborationStudio", () => {
  it("renders telemetry, ranks hypotheses, and highlights diagnostic evidence", async () => {
    render(
      <AchCorroborationStudio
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

    expect(screen.getByTestId("ach-corroboration-studio")).toBeInTheDocument();
    expect(screen.getByTestId("ach-telemetry-strip")).toBeInTheDocument();
    expect(screen.getByTestId("ach-kpi-hypotheses")).toHaveTextContent("2");
    expect(screen.getByTestId("ach-kpi-diagnostic")).toHaveTextContent("1");
    expect(screen.getByTestId("ach-kpi-leading")).toHaveTextContent("Benign CDN");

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

  it("filters to diagnostic-only evidence rows", async () => {
    const user = userEvent.setup();
    render(
      <AchCorroborationStudio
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
      expect(screen.getByTestId("ach-evidence-row-s2")).toBeInTheDocument();
    });
    await user.click(screen.getByTestId("ach-diagnostic-only"));
    expect(screen.queryByTestId("ach-evidence-row-s2")).not.toBeInTheDocument();
    expect(screen.getByTestId("ach-evidence-row-s1")).toBeInTheDocument();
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
      <AchCorroborationStudio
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

  it("passes max_marking to read endpoints and opens Admiralty / Graph deep links", async () => {
    const user = userEvent.setup();
    const listHypotheses = vi.fn(async () => ({ hypotheses }));
    const getAchMatrix = vi.fn(async () => matrix);
    const listHypothesisEvidence = vi.fn(async () => ({ evidence: [] }));
    const getCorroboration = vi.fn(async () => corroboration);
    const onSelectEntity = vi.fn();
    const onOpenInGraph = vi.fn();
    const client = createClient({
      listHypotheses,
      getAchMatrix,
      listHypothesisEvidence,
      getCorroboration,
    });

    render(
      <AchCorroborationStudio
        client={client}
        caseId="c1"
        caseMarking="tlp:green"
        entities={entities}
        sources={sources}
        findings={findings}
        events={[]}
        onSelectEntity={onSelectEntity}
        onOpenInGraph={onOpenInGraph}
      />,
    );

    await waitFor(() => {
      expect(listHypotheses).toHaveBeenCalledWith("c1", { maxMarking: "tlp:green" });
      expect(getAchMatrix).toHaveBeenCalledWith("c1", { maxMarking: "tlp:green" });
      expect(getCorroboration).toHaveBeenCalledWith("c1", { maxMarking: "tlp:green" });
    });

    await user.click(screen.getByTestId("ach-panel-admiralty"));
    expect(screen.getByTestId("ach-admiralty-grid")).toBeInTheDocument();
    expect(screen.getByTestId("ach-admiralty-cell-A1")).toHaveAttribute("data-count", "1");
    expect(screen.getByTestId("ach-admiralty-cell-B2")).toHaveAttribute("data-count", "1");

    await user.click(screen.getByTestId("ach-admiralty-cell-A1"));
    expect(screen.getByTestId("ach-admiralty-filtered-list")).toHaveTextContent("DNS dump");

    expect(screen.getByTestId("ach-claim-mx")).toHaveAttribute("data-bucket", "corroborated");
    expect(screen.getByTestId("ach-claim-dns")).toHaveAttribute("data-bucket", "contested");

    await user.click(screen.getByTestId("ach-claim-inspect-e2"));
    expect(onSelectEntity).toHaveBeenCalledWith("e2");
    await user.click(screen.getByTestId("ach-claim-open-e2"));
    expect(onOpenInGraph).toHaveBeenCalledWith("e2");
  });
});
