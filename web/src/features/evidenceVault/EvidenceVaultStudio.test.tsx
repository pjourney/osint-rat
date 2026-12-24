import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { EvidenceVaultView } from "../../api/types";
import { EvidenceVaultStudio } from "./EvidenceVaultStudio";

vi.mock("../../api/client", async () => {
  const actual = await vi.importActual<typeof import("../../api/client")>("../../api/client");
  return {
    ...actual,
    triggerBlobDownload: vi.fn(),
  };
});

function viewFixture(): EvidenceVaultView {
  return {
    investigation_id: "case-1",
    marking_ceiling: "tlp:green",
    stale_days: 90,
    total_visible_evidence: 1,
    filtered_count: 1,
    truncated: false,
    summary: {
      total_evidence: 1,
      hashed_count: 1,
      duplicate_hash_group_count: 0,
      unlinked_count: 0,
      nato_graded_count: 1,
      weak_nato_count: 0,
      stale_count: 0,
      by_source: [{ source: "dns", count: 1 }],
      by_provenance: [{ provenance: "collected", badge: "COL", count: 1 }],
      nato_matrix: [{ reliability: "B", credibility: "2", code: "B2", count: 1 }],
    },
    duplicate_groups: [],
    items: [
      {
        id: "src-1",
        source: "dns",
        title: "DNS lookup",
        provenance: "collected",
        provenance_badge: "COL",
        marking: "tlp:green",
        collected_at: "2024-01-10T00:00:00Z",
        created_at: "2024-01-10T00:00:00Z",
        content_hash: "aaa111bbb222ccc333",
        content_bytes: 12,
        locator: "dns://hub.example",
        nato_reliability: "B",
        nato_credibility: "2",
        nato_code: "B2",
        linked_entities: [{ id: "e1", label: "hub.example", kind: "domain" }],
        linked_relationship_count: 1,
        linked_hypothesis_count: 0,
        flags: [],
        excerpt: "A 192.0.2.10",
      },
    ],
    passive_only: true,
    zero_writeback: true,
    tlp_enforced: true,
  };
}

describe("EvidenceVaultStudio", () => {
  it("renders KPIs, filters NATO rows, and pivots to inspector, dossier, and lineage", async () => {
    const user = userEvent.setup();
    const getEvidenceVault = vi.fn().mockResolvedValue(viewFixture());
    const onOpenDossier360 = vi.fn();
    const onSelectEntity = vi.fn();
    const onOpenLineage = vi.fn();
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { writeText: vi.fn().mockResolvedValue(undefined) },
    });
    render(
      <EvidenceVaultStudio
        client={{ getEvidenceVault } as unknown as ApiClient}
        caseId="case-1"
        caseMarking="tlp:green"
        selectedEntityId="e1"
        onSelectEntity={onSelectEntity}
        onOpenDossier360={onOpenDossier360}
        onOpenLineage={onOpenLineage}
      />,
    );
    await waitFor(() => {
      expect(screen.getByTestId("evidence-vault-kpi-total")).toHaveTextContent("1");
    });
    expect(getEvidenceVault).toHaveBeenCalled();
    expect(screen.getByTestId("evidence-vault-nato")).toBeInTheDocument();
    expect(screen.getByTestId("evidence-vault-row-src-1")).toHaveTextContent("DNS lookup");
    await user.click(screen.getByTestId("evidence-vault-nato-row-B"));
    await waitFor(() => {
      expect(getEvidenceVault).toHaveBeenCalledTimes(2);
    });
    await user.click(screen.getByTestId("evidence-vault-row-src-1").querySelector("button") as HTMLButtonElement);
    expect(screen.getByTestId("evidence-vault-drawer")).toHaveTextContent("aaa111bbb222ccc333");
    await user.click(screen.getByTestId("evidence-vault-inspect-e1"));
    expect(onSelectEntity).toHaveBeenCalledWith("e1");
    await user.click(screen.getByTestId("evidence-vault-dossier-e1"));
    expect(onOpenDossier360).toHaveBeenCalledWith("e1");
    await user.click(screen.getByTestId("evidence-vault-lineage"));
    expect(onOpenLineage).toHaveBeenCalled();
  });
});
