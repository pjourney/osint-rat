import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { BulkTriageView, Entity } from "../../api/types";
import { BulkTriageStudio } from "./BulkTriageStudio";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>("../../api/client");
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

const entity: Entity = {
  id: "e1",
  investigation_id: "case-1",
  seq: 1,
  kind: "domain",
  value: "a.example",
  label: "a.example",
  notes: "",
  provenance: "agent",
  fields: [["marking", "tlp:green"]],
  source_ids: [],
  created_at: "2024-01-01T00:00:00Z",
  updated_at: "2024-01-01T00:00:00Z",
};

const preview: BulkTriageView = {
  investigation_id: "case-1",
  dry_run: true,
  applied: false,
  operation_summary: "add_tags vip",
  reason: null,
  audit_event_id: null,
  counts: { targeted: 1, changed: 1, unchanged: 0 },
  items: [
    {
      entity_id: "e1",
      label: "a.example",
      kind: "domain",
      provenance: "agent",
      provenance_badge: "AI",
      changed: true,
      before_summary: "before",
      after_summary: "after",
      field_diffs: [{ field: "tags", before: "", after: "vip" }],
    },
  ],
  marking_ceiling: "tlp:green",
  provenance_preserved: true,
  tlp_enforced: true,
};

describe("BulkTriageStudio", () => {
  it("requires preview before apply and shows the audit event after commit", async () => {
    const user = userEvent.setup();
    const bulkTriageBatch = vi
      .fn()
      .mockResolvedValueOnce(preview)
      .mockResolvedValueOnce({
        ...preview,
        dry_run: false,
        applied: true,
        reason: "batch tag review",
        audit_event_id: "audit-1",
      });
    const client = { bulkTriageBatch } as unknown as ApiClient;
    const onOpenStudio = vi.fn();
    const onOpenDossier360 = vi.fn();
    render(
      <BulkTriageStudio
        client={client}
        caseId="case-1"
        caseMarking="tlp:green"
        entities={[entity]}
        selectedEntityId={null}
        onSelectEntity={vi.fn()}
        onOpenDossier360={onOpenDossier360}
        onOpenStudio={onOpenStudio}
      />,
    );

    expect(screen.getByTestId("bulk-triage-apply")).toBeDisabled();
    await user.click(screen.getByTestId("bulk-triage-check-e1"));
    await user.type(screen.getByTestId("bulk-triage-tags"), "vip");
    await user.click(screen.getByTestId("bulk-triage-preview"));
    await waitFor(() => {
      expect(screen.getByTestId("bulk-triage-counts")).toHaveTextContent("Will Change 1");
    });
    expect(screen.getByTestId("bulk-triage-apply")).toBeDisabled();
    await user.type(screen.getByTestId("bulk-triage-reason"), "batch tag review");
    expect(screen.getByTestId("bulk-triage-apply")).toBeEnabled();
    await user.click(screen.getByTestId("bulk-triage-apply"));
    await waitFor(() => {
      expect(screen.getByTestId("bulk-triage-audit-id")).toHaveTextContent("audit-1");
    });
    await user.click(screen.getByTestId("bulk-triage-open-audit"));
    expect(onOpenStudio).toHaveBeenCalledWith("auditChain");
    expect(screen.getByTestId("bulk-triage-diff-e1")).toHaveTextContent("AI");
  });
});
