import {
  Binary,
  BookOpenCheck,
  Boxes,
  Camera,
  Crosshair,
  ListTree,
  FileSearch,
  Filter,
  FileText,
  GitBranch,
  Globe2,
  Inbox,
  LayoutDashboard,
  LayoutGrid,
  Newspaper,
  NotebookPen,
  Network,
  GitFork,
  Scale,
  Shield,
  Split,
  Timer,
  Waypoints,
  FolderArchive,
  Bookmark,
  Radar,
  ScanSearch,
  Route,
  LayoutTemplate,
  Link2,
  Columns2,
  History,
  Activity,
  ListChecks,
  Share2,
  Archive,
  GitCompare,
  ShieldCheck,
  Diff,
  FlaskConical,
  Orbit,
  Siren,
  Fingerprint,
  ShieldAlert,
} from "lucide-react";
import type { AppView } from "../api/types";
import { BastionMark } from "./BastionMark";

type NavItem = {
  id: AppView;
  label: string;
  icon: typeof Boxes;
  ready: boolean;
};

const ITEMS: NavItem[] = [
  { id: "workspace", label: "Workspace", icon: Boxes, ready: true },
  { id: "mission", label: "Mission Control", icon: Crosshair, ready: true },
  { id: "portfolio", label: "Portfolio", icon: LayoutGrid, ready: true },
  { id: "ontology", label: "Ontology", icon: Binary, ready: true },
  { id: "triad", label: "Triad", icon: LayoutDashboard, ready: true },
  { id: "timeline", label: "Timeline", icon: Timer, ready: true },
  { id: "graph", label: "Graph", icon: Network, ready: true },
  { id: "map", label: "Geo Map", icon: Globe2, ready: true },
  { id: "ach", label: "ACH Studio", icon: Scale, ready: true },
  { id: "oql", label: "OQL Studio", icon: FileSearch, ready: true },
  { id: "queryBuilder", label: "Query Builder", icon: Filter, ready: true },
  { id: "intel", label: "Intel", icon: GitBranch, ready: true },
  { id: "dossier", label: "Dossier", icon: FileText, ready: true },
  { id: "briefing", label: "Briefing", icon: Newspaper, ready: true },
  { id: "notebook", label: "Notebook", icon: NotebookPen, ready: true },
  { id: "lineage", label: "Lineage", icon: GitFork, ready: true },
  { id: "dossier360", label: "Dossier 360", icon: ScanSearch, ready: true },
  { id: "pathfinding", label: "Pathfinder", icon: Route, ready: true },
  { id: "compare", label: "Compare", icon: Columns2, ready: true },
  { id: "temporalReplay", label: "Replay", icon: History, ready: true },
  { id: "health", label: "Health", icon: Activity, ready: true },
  { id: "bulkTriage", label: "Bulk Triage", icon: ListChecks, ready: true },
  { id: "relationships", label: "Relationships", icon: Share2, ready: true },
  { id: "evidenceVault", label: "Evidence Vault", icon: Archive, ready: true },
  { id: "assertionConflicts", label: "Assertions", icon: GitCompare, ready: true },
  { id: "releaseReadiness", label: "Release Gate", icon: ShieldCheck, ready: true },
  { id: "caseCompare", label: "Case Diff", icon: Diff, ready: true },
  { id: "achSensitivity", label: "ACH Sim", icon: FlaskConical, ready: true },
  { id: "egoNetwork", label: "Ego Net", icon: Orbit, ready: true },
  { id: "temporalAnomalies", label: "Anomalies", icon: Siren, ready: true },
  { id: "identifierCorrelation", label: "Identifiers", icon: Fingerprint, ready: true },
  { id: "blindspotAnalysis", label: "Blind Spots", icon: ShieldAlert, ready: true },
  { id: "blueprints", label: "Blueprints", icon: LayoutTemplate, ready: true },
  { id: "snapshots", label: "Snapshot Δ", icon: Camera, ready: true },
  { id: "playbooks", label: "Playbooks", icon: ListTree, ready: true },
  { id: "collectors", label: "Collectors", icon: Radar, ready: true },
  { id: "proposals", label: "AI Review", icon: Inbox, ready: true },
  { id: "resolution", label: "Resolution", icon: Split, ready: true },
  { id: "audit", label: "Audit", icon: BookOpenCheck, ready: true },
  { id: "auditChain", label: "Audit Chain", icon: Link2, ready: true },
  { id: "stix", label: "STIX Studio", icon: Waypoints, ready: true },
  { id: "cases", label: "Cases & Archives", icon: FolderArchive, ready: true },
  { id: "views", label: "Saved Views", icon: Bookmark, ready: true },
  { id: "governance", label: "Governance", icon: Shield, ready: true },
];

type Props = {
  active: AppView;
  secondaryActive?: AppView | null;
  onSelect: (view: AppView) => void;
  pendingProposalCount?: number;
};

export function LeftRail({
  active,
  secondaryActive = null,
  onSelect,
  pendingProposalCount = 0,
}: Props) {
  return (
    <nav
      className="flex h-full min-h-0 flex-col overflow-hidden border-r"
      style={{
        width: "var(--rail-width)",
        background: "var(--bg-1)",
        borderColor: "var(--border)",
      }}
      aria-label="Primary"
    >
      <div className="flex items-center gap-2 border-b px-3 py-3" style={{ borderColor: "var(--border)" }}>
        <div
          className="flex h-7 w-7 items-center justify-center overflow-hidden rounded-[3px]"
          data-testid="brand-mark"
        >
          <BastionMark size={28} />
        </div>
        <div className="min-w-0">
          <div className="truncate text-[12px] font-semibold tracking-wide">Bastion</div>
          <div className="truncate text-[10px]" style={{ color: "var(--text-faint)" }}>
            Ontology Workbench
          </div>
        </div>
      </div>
      <ul className="flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto p-2">
        {ITEMS.map((item) => {
          const Icon = item.icon;
          const isActive = active === item.id;
          const isSecondary = secondaryActive === item.id && !isActive;
          return (
            <li key={item.id}>
              <button
                type="button"
                onClick={() => onSelect(item.id)}
                className="flex w-full items-center gap-2 rounded-[3px] px-2 py-1.5 text-left transition-colors"
                style={{
                  background: isActive
                    ? "var(--accent-soft)"
                    : isSecondary
                      ? "rgba(45, 114, 210, 0.08)"
                      : "transparent",
                  color: isActive || isSecondary ? "var(--text)" : "var(--text-muted)",
                  boxShadow: isActive
                    ? "inset 2px 0 0 var(--accent)"
                    : isSecondary
                      ? "inset 2px 0 0 var(--border-strong)"
                      : "none",
                }}
                data-testid={`nav-${item.id}`}
              >
                <Icon size={14} strokeWidth={1.75} />
                <span className="flex-1 text-[12px]">{item.label}</span>
                {item.id === "proposals" && pendingProposalCount > 0 && (
                  <span
                    className="rounded-[2px] px-1.5 py-0.5 text-[9px] mono"
                    style={{ background: "var(--accent-soft)", color: "var(--accent)" }}
                    data-testid="rail-proposal-badge"
                  >
                    {pendingProposalCount}
                  </span>
                )}
                {!item.ready && (
                  <span className="text-[9px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
                    soon
                  </span>
                )}
              </button>
            </li>
          );
        })}
      </ul>
    </nav>
  );
}
