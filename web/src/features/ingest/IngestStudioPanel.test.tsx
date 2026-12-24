import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { IngestCommitReport, IngestPreviewReport } from "../../api/types";
import { IngestStudioPanel } from "./IngestStudioPanel";

function previewFixture(overrides: Partial<IngestPreviewReport> = {}): IngestPreviewReport {
  return {
    format: "csv",
    source_label: "fixture",
    provenance: "external",
    new_entities: [
      {
        kind: "domain",
        value: "fresh.example",
        marking: "tlp:green",
        status: "new",
      },
    ],
    existing_entities: [],
    new_relationships: [],
    row_errors: [],
    skipped_warnings: [],
    schema_warnings: [],
    ...overrides,
  };
}

function createClient(options?: {
  preview?: IngestPreviewReport;
  commit?: IngestCommitReport;
}): ApiClient {
  return {
    previewIngest: vi.fn(async () => options?.preview ?? previewFixture()),
    commitIngest: vi.fn(
      async () =>
        options?.commit ?? {
          created_entities: 1,
          matched_existing_entities: 0,
          created_relationships: 0,
          source_id: "src-1",
          entity_refs: [
            {
              id: "ent-1",
              short_ref: "E-9",
              kind: "domain",
              value: "fresh.example",
              status: "new",
            },
          ],
          format: "csv",
          source_label: "fixture",
          provenance: "external",
          skipped_warnings: [],
          schema_warnings: [],
        },
    ),
  } as unknown as ApiClient;
}

describe("IngestStudioPanel", () => {
  it("loads a sample, previews, and commits with entity jump chips", async () => {
    const user = userEvent.setup();
    const onSelectEntity = vi.fn();
    const client = createClient();
    render(
      <IngestStudioPanel
        client={client}
        caseId="case-1"
        onSelectEntity={onSelectEntity}
      />,
    );

    expect(screen.getByTestId("ingest-studio")).toBeInTheDocument();
    await user.clear(screen.getByTestId("ingest-source-label"));
    await user.type(screen.getByTestId("ingest-source-label"), "unit-feed");
    await user.click(screen.getByTestId("ingest-load-sample"));
    expect((screen.getByTestId("ingest-payload") as HTMLTextAreaElement).value).toContain(
      "kind,value",
    );

    await user.click(screen.getByTestId("ingest-preview-btn"));
    await waitFor(() => expect(screen.getByTestId("ingest-preview")).toBeInTheDocument());
    expect(screen.getByTestId("ingest-kpi-new-entities")).toHaveTextContent("1");
    expect(client.previewIngest).toHaveBeenCalled();

    await user.click(screen.getByTestId("ingest-commit-btn"));
    await waitFor(() =>
      expect(screen.getByTestId("ingest-commit-banner")).toBeInTheDocument(),
    );
    await user.click(screen.getByTestId("ingest-entity-chip-E-9"));
    expect(onSelectEntity).toHaveBeenCalledWith("ent-1");
  });

  it("keeps commit disabled when preview has row errors", async () => {
    const user = userEvent.setup();
    const client = createClient({
      preview: previewFixture({
        row_errors: [{ line: 3, message: "unknown entity kind" }],
      }),
    });
    render(
      <IngestStudioPanel
        client={client}
        caseId="case-1"
        onSelectEntity={vi.fn()}
      />,
    );
    await user.type(screen.getByTestId("ingest-source-label"), "bad-feed");
    await user.click(screen.getByTestId("ingest-preview-btn"));
    await waitFor(() => expect(screen.getByTestId("ingest-row-errors")).toBeInTheDocument());
    expect(screen.getByTestId("ingest-commit-btn")).toBeDisabled();
    expect(client.commitIngest).not.toHaveBeenCalled();
  });
});
