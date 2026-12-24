import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { ReleaseReadinessView } from "../../api/types";
import { ReleaseReadinessStudio } from "./ReleaseReadinessStudio";
import { resetReleaseReadinessSessions } from "./releaseReadinessState";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>("../../api/client");
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

function viewFixture(): ReleaseReadinessView {
  return {
    investigation_id: "case-1",
    marking_ceiling: "tlp:green",
    release_ceiling: "tlp:amber",
    strict: false,
    verdict: "ready_with_warnings",
    readiness_score: 72,
    gate_counts: { passed: 6, warned: 2, blocked: 0 },
    audit_chain_head_hash: "abc123",
    audit_entry_count: 3,
    redaction_preview: {
      release_ceiling: "tlp:amber",
      entities: { included: 4, redacted: 1 },
      relationships: { included: 2, redacted: 0 },
      evidence: { included: 3, redacted: 0 },
      assertions: { included: 2, redacted: 0 },
      redaction_rate_pct: 8.3,
    },
    gates: [
      {
        gate_id: "pending_human_review",
        title: "Pending human review",
        category: "review",
        status: "warn",
        score_weight: 10,
        earned_points: 5,
        summary: "1 pending proposal",
        metric_label: "1 pending",
        affected_count: 1,
        remediation_studio: "proposals",
        remediation_hint: "Open AI Review",
        affected_ids: ["p1"],
        affected_labels: ["proposal P-1"],
      },
      {
        gate_id: "ontology_health_score",
        title: "Ontology health score",
        category: "ontology",
        status: "pass",
        score_weight: 12,
        earned_points: 12,
        summary: "score 88",
        metric_label: "score 88",
        affected_count: 0,
        remediation_studio: "health",
        remediation_hint: "Open Health",
        affected_ids: [],
        affected_labels: [],
      },
    ],
    remediation_queue: [],
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

describe("ReleaseReadinessStudio", () => {
  beforeEach(() => {
    resetReleaseReadinessSessions();
  });

  it("renders the verdict banner, filters gates, and pivots to remediation", async () => {
    const user = userEvent.setup();
    const getReleaseReadinessStudio = vi.fn().mockResolvedValue(viewFixture());
    const onOpenStudio = vi.fn();
    render(
      <ReleaseReadinessStudio
        client={{ getReleaseReadinessStudio } as unknown as ApiClient}
        caseId="case-1"
        caseMarking="tlp:green"
        onOpenStudio={onOpenStudio}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("release-verdict")).toHaveTextContent("READY WITH WARNINGS");
    });
    expect(getReleaseReadinessStudio).toHaveBeenCalled();
    expect(screen.getByTestId("release-gauge")).toBeInTheDocument();
    expect(screen.getByTestId("release-redaction-strip")).toHaveTextContent("4 included");
    await user.click(screen.getByTestId("release-filter-warn"));
    expect(screen.getByTestId("release-gate-pending_human_review")).toBeInTheDocument();
    expect(screen.queryByTestId("release-gate-ontology_health_score")).not.toBeInTheDocument();
    await user.click(screen.getByTestId("release-expand-pending_human_review"));
    expect(screen.getByTestId("release-affected-pending_human_review")).toHaveTextContent("proposal P-1");
    await user.click(screen.getByTestId("release-pivot-pending_human_review"));
    expect(onOpenStudio).toHaveBeenCalledWith("proposals");
  });

  it("limits the target ceiling selector to the caller clearance", async () => {
    const getReleaseReadinessStudio = vi.fn().mockResolvedValue(viewFixture());
    render(
      <ReleaseReadinessStudio
        client={{ getReleaseReadinessStudio } as unknown as ApiClient}
        caseId="case-clear"
        caseMarking="tlp:clear"
        onOpenStudio={vi.fn()}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("release-verdict")).toBeInTheDocument();
    });
    const options = Array.from(screen.getByTestId("release-ceiling").querySelectorAll("option")).map(
      (option) => option.value,
    );
    expect(options).toEqual(["tlp:clear"]);
  });
});
