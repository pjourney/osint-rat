import { useEffect, useState } from "react";
import type { ApiClient } from "../../api/client";
import type { GovernanceTab, Marking } from "../../api/types";
import { CustodyReleasePanel } from "../custody";
import { IngestStudioPanel } from "../ingest/IngestStudioPanel";
import { MergeLedgerPanel } from "../merges";
import { SchemaStudioPanel } from "../schema/SchemaStudioPanel";
import { WatchTriagePanel } from "../watches";
import { ReleaseTab } from "./ReleaseTab";
import { ResolutionTab } from "./ResolutionTab";

type Props = {
  client: ApiClient;
  caseId: string;
  caseName?: string;
  caseMarking?: Marking;
  onSelectEntity: (entityId: string) => void;
  initialTab?: GovernanceTab;
  tabRequestToken?: number;
};

const TABS: Array<{ id: GovernanceTab; label: string }> = [
  { id: "watchlists", label: "Watchlists & Alerts" },
  { id: "resolution", label: "Resolution" },
  { id: "merges", label: "Merge Ledger" },
  { id: "schema", label: "Schema Studio" },
  { id: "ingest", label: "Ingest Studio" },
  { id: "release", label: "Release Studio" },
  { id: "custody", label: "Custody & Release" },
];

export function GovernanceStudio({
  client,
  caseId,
  caseName,
  caseMarking = "tlp:clear",
  onSelectEntity,
  initialTab = "watchlists",
  tabRequestToken = 0,
}: Props) {
  const [tab, setTab] = useState<GovernanceTab>(initialTab);

  useEffect(() => {
    if (initialTab) {
      setTab(initialTab);
    }
  }, [initialTab, tabRequestToken]);

  return (
    <div
      className="flex h-full min-h-0 flex-col animate-fade-rise"
      data-testid="governance-studio"
    >
      <header
        className="flex flex-wrap items-end justify-between gap-3 border-b px-4 py-3"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      >
        <div>
          <div
            className="text-[10px] font-semibold uppercase tracking-[0.16em]"
            style={{ color: "var(--text-faint)" }}
          >
            Operational Governance
          </div>
          <h2 className="text-[15px] font-semibold tracking-tight">
            Governance Studio
          </h2>
          <p className="mt-0.5 text-[12px]" style={{ color: "var(--text-muted)" }}>
            Watches, resolution review, reversible merge ledger, schema editor &amp; conformance, structured ingest, marking-ceiling release, and cryptographic custody studio.
          </p>
        </div>
        <div className="flex gap-1" data-testid="governance-tabs">
          {TABS.map((item) => (
            <button
              key={item.id}
              type="button"
              className="rounded-[3px] px-2.5 py-1.5 text-[11px] font-medium transition-colors"
              style={{
                background: tab === item.id ? "var(--accent-soft)" : "transparent",
                color: tab === item.id ? "var(--text)" : "var(--text-muted)",
                boxShadow:
                  tab === item.id ? "inset 0 -2px 0 var(--accent)" : "none",
              }}
              onClick={() => setTab(item.id)}
              data-testid={`governance-tab-${item.id}`}
            >
              {item.label}
            </button>
          ))}
        </div>
      </header>
      {tab === "watchlists" && (
        <WatchTriagePanel
          client={client}
          caseId={caseId}
          caseMarking={caseMarking}
          onSelectEntity={onSelectEntity}
        />
      )}
      {tab === "resolution" && (
        <ResolutionTab
          client={client}
          caseId={caseId}
          onSelectEntity={onSelectEntity}
        />
      )}
      {tab === "merges" && (
        <MergeLedgerPanel
          client={client}
          caseId={caseId}
          onSelectEntity={onSelectEntity}
        />
      )}
      {tab === "schema" && (
        <SchemaStudioPanel
          client={client}
          caseId={caseId}
          caseMarking={caseMarking}
          onSelectEntity={onSelectEntity}
        />
      )}
      {tab === "ingest" && (
        <IngestStudioPanel
          client={client}
          caseId={caseId}
          caseMarking={caseMarking}
          onSelectEntity={onSelectEntity}
        />
      )}
      {tab === "release" && (
        <ReleaseTab
          client={client}
          caseId={caseId}
          caseName={caseName}
          caseMarking={caseMarking}
        />
      )}
      {tab === "custody" && (
        <CustodyReleasePanel
          client={client}
          caseId={caseId}
          caseMarking={caseMarking}
        />
      )}
    </div>
  );
}
