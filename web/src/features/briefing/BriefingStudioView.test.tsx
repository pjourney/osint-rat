import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type {
  DossierExportView,
  Entity,
  IntelligenceDossierView,
} from "../../api/types";
import { BriefingStudioView } from "./BriefingStudioView";

vi.mock("../../api/client", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../../api/client")>();
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
    downloadDossierExportFile: vi.fn(),
  };
});

const CASE_ID = "case-1";
const HOSTILE_TITLE = "<img src=x onerror=alert(1)>";

const entities: Entity[] = [
  {
    id: "ent-1",
    investigation_id: CASE_ID,
    seq: 1,
    kind: "domain",
    value: "clear.example",
    label: "Clear host",
    notes: "",
    provenance: "collected",
    fields: [],
    source_ids: [],
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
  },
];

function previewFixture(
  overrides: Partial<IntelligenceDossierView> = {},
): IntelligenceDossierView {
  return {
    investigation_id: CASE_ID,
    case_name: "Example Corp",
    title: "Board Brief",
    effective_marking: "tlp:green",
    ceiling: "tlp:green",
    generated_at: "2024-06-01T12:00:00Z",
    redacted_entity_count: 1,
    redacted_evidence_count: 0,
    redacted_relationship_count: 0,
    sections: [
      "executive_summary",
      "key_entities",
      "competing_hypotheses",
      "corroboration_and_conflicts",
      "timeline",
      "custody_attestation",
    ],
    executive_summary: {
      total_entities: 2,
      total_relationships: 1,
      total_evidence: 3,
      total_findings: 1,
      total_hypotheses: 2,
      top_central_entities: [
        { id: "ent-1", name: "Clear host", kind: "domain", degree: 2, pagerank: 0.42 },
      ],
      schema_status: {
        configured: true,
        conformance_pct: 98.5,
        violation_count: 1,
        total_checked: 20,
      },
      custody_chain_valid: true,
      custody_head_hash: "abcdef0123456789",
    },
    key_entities: [
      {
        id: "ent-1",
        name: "Clear host",
        kind: "domain",
        provenance: "collected",
        marking: "tlp:green",
        confidence: "high",
        degree: 2,
        corroborated_count: 1,
      },
    ],
    competing_hypotheses: {
      hypotheses: [
        {
          hypothesis_id: "h1",
          seq: 1,
          title: "Insider leak",
          status: "open",
          supports_count: 2,
          refutes_count: 1,
          neutral_count: 0,
          inconsistency_score: 1,
          support_score: 3,
          rank: 1,
        },
      ],
      diagnostic_evidence: [
        {
          evidence_kind: "finding",
          evidence_id: "f1",
          diagnostic: true,
          diagnosticity_score: 2,
          cells: [],
        },
      ],
    },
    corroboration_and_conflicts: {
      corroborated: 4,
      single_origin_echo: 1,
      uncorroborated: 2,
      circular_warning_count: 0,
      admiralty_distribution: [{ grade: "B2", count: 3 }],
      open_conflicts: [
        {
          entity_id: "ent-1",
          entity_name: "Clear host",
          key: "registrar",
          distinct_values: 2,
          assertion_count: 2,
        },
      ],
    },
    timeline: [
      {
        occurred_at: "2024-01-02T00:00:00Z",
        kind: "entity",
        summary: "Entity Clear host observed",
        subject_id: "ent-1",
        marking: "tlp:green",
      },
    ],
    custody_attestation: {
      audit_entry_count: 5,
      chain_valid: true,
      genesis_hash: "GENESIS",
      head_hash: "abcdef0123456789",
      dossier_sha256: null,
    },
    ...overrides,
  };
}

function exportFixture(): DossierExportView {
  return {
    investigation_id: CASE_ID,
    format: "markdown",
    filename: "os-int-briefing-example.md",
    content_type: "text/markdown; charset=utf-8",
    payload_sha256: "deadbeefcafebabe",
    byte_length: 12,
    payload: "# Brief\n",
    audit_entry_id: "ae-1",
    ceiling: "tlp:green",
  };
}

function createClient(
  preview: IntelligenceDossierView = previewFixture(),
): ApiClient {
  return {
    previewDossier: vi.fn(async () => preview),
    exportDossier: vi.fn(async () => exportFixture()),
  } as unknown as ApiClient;
}

describe("BriefingStudioView", () => {
  it("auto-previews the server dossier and renders structured sections", async () => {
    const client = createClient();
    render(
      <BriefingStudioView
        client={client}
        caseId={CASE_ID}
        caseName="Example Corp"
        caseMarking="tlp:green"
        entities={entities}
      />,
    );

    await waitFor(() => expect(client.previewDossier).toHaveBeenCalled());
    await waitFor(() => expect(screen.getByTestId("briefing-preview")).toBeInTheDocument());
    expect(screen.getByTestId("briefing-tlp-banner")).toHaveTextContent("TLP:GREEN");
    expect(screen.getByTestId("briefing-kpi-entities")).toHaveTextContent("2");
    expect(screen.getByTestId("briefing-entity-table")).toHaveTextContent("Clear host");
    expect(screen.getByTestId("provenance-badge")).toBeInTheDocument();
    expect(screen.getByTestId("confidence-pill")).toHaveTextContent("high");
    expect(screen.getByTestId("briefing-ach")).toHaveTextContent("Insider leak");
    expect(screen.getByTestId("briefing-admiralty-card")).toHaveTextContent("B2");
    expect(screen.getByTestId("briefing-conflict-card")).toHaveTextContent("registrar");
    expect(screen.getByTestId("briefing-timeline")).toHaveTextContent("Entity Clear host observed");
    expect(screen.getByTestId("briefing-custody-footer")).toHaveAttribute("data-status", "VALID");
  });

  it("renders hostile titles as text and exports after a reason is entered", async () => {
    const user = userEvent.setup();
    const client = createClient(previewFixture({ title: HOSTILE_TITLE }));
    render(
      <BriefingStudioView
        client={client}
        caseId={CASE_ID}
        caseName="Example Corp"
        caseMarking="tlp:green"
        entities={entities}
      />,
    );

    await waitFor(() =>
      expect(screen.getByTestId("briefing-preview-title")).toHaveTextContent(HOSTILE_TITLE),
    );
    expect(screen.getByTestId("briefing-preview-title").querySelector("img")).toBeNull();

    await user.click(screen.getByTestId("briefing-focus-ent-1"));
    await user.selectOptions(screen.getByTestId("briefing-ceiling"), "tlp:clear");
    await waitFor(() =>
      expect(client.previewDossier).toHaveBeenLastCalledWith(
        CASE_ID,
        expect.objectContaining({
          ceiling: "tlp:clear",
          focus_entity_ids: ["ent-1"],
        }),
        expect.any(AbortSignal),
      ),
    );

    expect(screen.getByTestId("briefing-export-md")).toBeDisabled();
    await user.type(screen.getByTestId("briefing-reason"), "board readout");
    await waitFor(() => expect(screen.getByTestId("briefing-export-md")).not.toBeDisabled());
    await user.click(screen.getByTestId("briefing-export-md"));
    await waitFor(() =>
      expect(screen.getByTestId("briefing-payload-sha256")).toHaveTextContent("deadbeefcafebabe"),
    );
    expect(client.exportDossier).toHaveBeenCalledWith(
      CASE_ID,
      expect.objectContaining({
        format: "markdown",
        reason: "board readout",
        ceiling: "tlp:clear",
        focus_entity_ids: ["ent-1"],
      }),
    );
  });

  it("shows a ceiling refusal from the preview API", async () => {
    const client = {
      previewDossier: vi.fn(async () => {
        throw new Error("case marking TLP:RED exceeds dossier ceiling TLP:CLEAR");
      }),
      exportDossier: vi.fn(),
    } as unknown as ApiClient;
    render(
      <BriefingStudioView
        client={client}
        caseId={CASE_ID}
        caseName="Example Corp"
        caseMarking="tlp:red"
        entities={entities}
      />,
    );
    await waitFor(() =>
      expect(screen.getByTestId("briefing-error")).toHaveTextContent("exceeds dossier ceiling"),
    );
  });
});
