import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type {
  AuditVerifyReport,
  CaseEvent,
  Entity,
  ExportDownload,
  Finding,
  Hypothesis,
} from "../../api/types";
import { DossierComposer } from "./DossierComposer";

const CASE_ID = "c1";
const CANARY = "CANARY_UI_RED_55";

const verify: AuditVerifyReport = {
  investigation_id: CASE_ID,
  name: "Example Corp",
  valid: true,
  entry_count: 5,
  head_hash: "abcdef0123456789",
  first_broken_index: null,
  error: null,
};

const entities: Entity[] = [
  {
    id: "e1",
    investigation_id: CASE_ID,
    seq: 1,
    kind: "domain",
    value: "clear.example",
    label: "Clear host",
    notes: "",
    provenance: "collected",
    fields: [["marking", "tlp:clear"]],
    source_ids: [],
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
  },
  {
    id: "e-red",
    investigation_id: CASE_ID,
    seq: 2,
    kind: "domain",
    value: CANARY,
    label: `Secret ${CANARY}`,
    notes: "",
    provenance: "analyst",
    fields: [["marking", "tlp:red"]],
    source_ids: [],
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
  },
];

const findings: Finding[] = [
  {
    id: "f1",
    investigation_id: CASE_ID,
    seq: 1,
    title: "Lead",
    details: "body",
    confidence: "high",
    provenance: "analyst",
    source_ids: [],
    marking: "tlp:green",
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
  },
];

const events: CaseEvent[] = [
  {
    id: "ev1",
    investigation_id: CASE_ID,
    seq: 1,
    title: "Kickoff",
    provenance: "external",
    created_at: "2024-01-01T00:00:00Z",
  },
];

const hypotheses: Hypothesis[] = [
  {
    id: "h1",
    investigation_id: CASE_ID,
    seq: 1,
    title: "AI claim",
    statement: "agent text",
    status: "open",
    marking: "tlp:clear",
    provenance: "agent",
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
  },
];

function createClient(overrides: Partial<ApiClient> = {}): ApiClient {
  const download: ExportDownload = {
    blob: new Blob(["<html></html>"], { type: "text/html" }),
    filename: "c1-dossier.html",
    contentType: "text/html",
    redaction: null,
  };
  return {
    listHypotheses: vi.fn(async () => ({ hypotheses })),
    getAchMatrix: vi.fn(async () => ({
      hypotheses: [
        {
          hypothesis_id: "h1",
          seq: 1,
          title: "AI claim",
          status: "open",
          supports_count: 1,
          refutes_count: 0,
          neutral_count: 0,
          inconsistency_score: 0,
          support_score: 1,
          rank: 1,
        },
      ],
      evidence: [],
    })),
    exportInvestigation: vi.fn(async () => download),
    ...overrides,
  } as unknown as ApiClient;
}

function renderComposer(client: ApiClient = createClient()) {
  const onSelectEntity = vi.fn();
  render(
    <DossierComposer
      client={client}
      caseId={CASE_ID}
      caseName="Example Corp"
      caseMarking="tlp:clear"
      caseUpdatedAt="2024-02-01T00:00:00Z"
      entities={entities}
      findings={findings}
      events={events}
      sources={[]}
      verify={verify}
      onSelectEntity={onSelectEntity}
    />,
  );
  return { client, onSelectEntity };
}

describe("DossierComposer", () => {
  it("pins items, updates redaction banner on ceiling change, and triggers exports", async () => {
    const user = userEvent.setup();
    const createObjectURL = vi.fn(() => "blob:mock");
    const revokeObjectURL = vi.fn();
    Object.defineProperty(URL, "createObjectURL", {
      writable: true,
      value: createObjectURL,
    });
    Object.defineProperty(URL, "revokeObjectURL", {
      writable: true,
      value: revokeObjectURL,
    });
    const click = vi
      .spyOn(HTMLAnchorElement.prototype, "click")
      .mockImplementation(() => undefined);

    const { client, onSelectEntity } = renderComposer();

    await waitFor(() => {
      expect(client.listHypotheses).toHaveBeenCalledWith(CASE_ID);
    });

    expect(screen.getByTestId("custody-footer")).toHaveAttribute(
      "data-status",
      "VERIFIED",
    );

    const clearRow = screen.getAllByTestId("picker-entity")[0]!;
    await user.click(within(clearRow).getByTestId("pin-toggle-entity"));
    expect(screen.getByTestId("preview-item-entity")).toHaveTextContent("Clear host");

    const redRow = screen.getAllByTestId("picker-entity")[1]!;
    await user.click(within(redRow).getByTestId("pin-toggle-entity"));

    await user.selectOptions(screen.getByTestId("dossier-ceiling"), "tlp:green");
    expect(screen.queryByTestId("redaction-banner")).toBeInTheDocument();
    expect(screen.getByTestId("redaction-count")).toHaveTextContent("1");
    expect(screen.getByTestId("dossier-preview").textContent).not.toContain(CANARY);

    await user.selectOptions(screen.getByTestId("dossier-ceiling"), "tlp:clear");
    expect(screen.getByTestId("redaction-count")).toHaveTextContent("1");

    await user.click(screen.getByTestId("toggle-redaction-table"));
    expect(screen.getByTestId("redaction-table")).toBeInTheDocument();
    expect(screen.getByTestId("redaction-row")).toHaveTextContent("E-2");
    expect(screen.getByTestId("redaction-row").textContent).not.toContain(CANARY);

    await user.click(screen.getByTestId("export-composed-md"));
    expect(createObjectURL).toHaveBeenCalled();
    expect(screen.getByTestId("dossier-message")).toHaveTextContent(".md");

    await user.click(screen.getByTestId("export-composed-html"));
    expect(screen.getByTestId("dossier-message")).toHaveTextContent(".html");

    await user.click(screen.getByTestId("export-case-stix"));
    await waitFor(() => {
      expect(client.exportInvestigation).toHaveBeenCalledWith(CASE_ID, {
        format: "stix",
        maxMarking: "tlp:clear",
      });
    });

    await user.click(screen.getByTestId("preview-open-entity"));
    expect(onSelectEntity).toHaveBeenCalledWith("e1");

    click.mockRestore();
  });

  it("pin-all and clear operate on the active section", async () => {
    const user = userEvent.setup();
    renderComposer();
    await waitFor(() => {
      expect(screen.getByTestId("section-picker")).toBeInTheDocument();
    });
    await user.click(screen.getByTestId("pin-all-visible"));
    expect(screen.getAllByTestId("preview-item-entity").length).toBeGreaterThan(0);
    await user.click(screen.getByTestId("clear-section-pins"));
    expect(screen.queryByTestId("preview-item-entity")).not.toBeInTheDocument();
  });
});
