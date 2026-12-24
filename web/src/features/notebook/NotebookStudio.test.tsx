import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { Entity, Finding, Relationship, Source } from "../../api/types";
import { NotebookStudio } from "./NotebookStudio";

const CASE_ID = "case-1";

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

const findings: Finding[] = [
  {
    id: "find-1",
    investigation_id: CASE_ID,
    seq: 1,
    title: "Collected DNS observation",
    details: "",
    confidence: "high",
    provenance: "collected",
    source_ids: [],
    marking: "tlp:clear",
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
  },
];

function previewFixture(overrides: Record<string, unknown> = {}) {
  return {
    case_id: CASE_ID,
    case_name: "Example Corp",
    title: "Example Corp — Investigator Notebook",
    effective_marking: "tlp:green",
    rendered_summary: "See [#1: Clear host (COL)]",
    rendered_sections: [
      { id: "section-1", heading: "Assessment", rendered_body: "Body" },
    ],
    citations: [
      {
        index: 1,
        token: "[[entity:ent-1]]",
        citation_kind: "entity",
        id: "ent-1",
        status: "resolved",
        label: "Clear host",
        provenance: "COL",
        admiralty: null,
        focus_entity_id: "ent-1",
      },
    ],
    citation_summary: {
      resolved_count: 1,
      redacted_count: 0,
      unresolved_count: 0,
      provenance_mix: { collected: 1, extracted: 0, analyst: 0, ai: 0 },
      ai_citation_warning: false,
    },
    warnings: [],
    sha256_preview: "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789",
    ...overrides,
  };
}

describe("NotebookStudio", () => {
  it("renders KPI counters, live preview chips, and audited export digest", async () => {
    const user = userEvent.setup();
    const previewNotebook = vi.fn().mockResolvedValue(previewFixture());
    const exportNotebook = vi.fn().mockResolvedValue({
      filename: "notebook.md",
      mime_type: "text/markdown; charset=utf-8",
      format: "markdown",
      sha256: "1111111111111111111111111111111111111111111111111111111111111111",
      bytes: 12,
      effective_marking: "tlp:green",
      citation_summary: previewFixture().citation_summary,
      content: "# notes",
    });
    const downloadNotebookExportFile = vi.fn();
    const client = {
      previewNotebook,
      exportNotebook,
      downloadNotebookExportFile,
      listHypotheses: vi.fn().mockResolvedValue({ hypotheses: [] }),
    } as unknown as ApiClient;

    render(
      <NotebookStudio
        client={client}
        caseId={CASE_ID}
        caseName="Example Corp"
        caseMarking="tlp:green"
        entities={entities}
        relationships={[] as Relationship[]}
        findings={findings}
        sources={[] as Source[]}
        selectedEntityId="ent-1"
      />,
    );

    expect(screen.getByTestId("notebook-studio")).toBeInTheDocument();
    await waitFor(() => {
      expect(screen.getByTestId("notebook-kpi-resolved")).toHaveTextContent("1");
    });
    expect(screen.getByTestId("notebook-citation-chip-1")).toBeInTheDocument();
    expect(screen.getByTestId("notebook-citation-ledger")).toHaveTextContent("Clear host");

    await user.click(screen.getByTestId("notebook-cite-selected"));
    await user.click(screen.getByTestId("notebook-export-md"));
    await waitFor(() => {
      expect(exportNotebook).toHaveBeenCalled();
    });
    expect(downloadNotebookExportFile).toHaveBeenCalled();
    expect(screen.getByTestId("notebook-export-digest")).toHaveTextContent(
      "1111111111111111111111111111111111111111111111111111111111111111",
    );
  });

  it("shows the AI citation warning banner", async () => {
    const client = {
      previewNotebook: vi.fn().mockResolvedValue(
        previewFixture({
          citation_summary: {
            resolved_count: 1,
            redacted_count: 0,
            unresolved_count: 0,
            provenance_mix: { collected: 0, extracted: 0, analyst: 0, ai: 1 },
            ai_citation_warning: true,
          },
        }),
      ),
      exportNotebook: vi.fn(),
      downloadNotebookExportFile: vi.fn(),
      listHypotheses: vi.fn().mockResolvedValue({ hypotheses: [] }),
    } as unknown as ApiClient;

    render(
      <NotebookStudio
        client={client}
        caseId={CASE_ID}
        caseName="Example Corp"
        caseMarking="tlp:green"
        entities={entities}
        relationships={[]}
        findings={findings}
        sources={[]}
        selectedEntityId={null}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId("notebook-ai-warning")).toHaveTextContent(
        "Contains AI-inferred citations — review before release",
      );
    });
  });
});
