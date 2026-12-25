import { useMemo, useState, type KeyboardEvent } from "react";
import {
  Activity,
  Archive,
  Binary,
  BookOpenCheck,
  Bookmark,
  Boxes,
  Camera,
  ChevronDown,
  ChevronRight,
  Columns2,
  Crosshair,
  Diff,
  FileSearch,
  FileText,
  Filter,
  Fingerprint,
  FlaskConical,
  FolderArchive,
  GitBranch,
  GitCompare,
  GitFork,
  Globe2,
  History,
  Inbox,
  LayoutDashboard,
  LayoutGrid,
  LayoutTemplate,
  Link2,
  ListChecks,
  ListTree,
  Network,
  Newspaper,
  NotebookPen,
  Orbit,
  Radar,
  Route,
  Scale,
  ScanSearch,
  Search,
  Share2,
  Shield,
  ShieldAlert,
  ShieldCheck,
  Siren,
  Split,
  Timer,
  Waypoints,
  X,
} from "lucide-react";
import type { AppView } from "../api/types";
import { BastionMark } from "./BastionMark";
import {
  LEFT_RAIL_STUDIO_LABELS,
  filterLeftRailGroups,
  groupIdForView,
  type LeftRailGroupId,
} from "./leftRailGroups";

type NavItem = {
  id: AppView;
  label: string;
  icon: typeof Boxes;
  ready: boolean;
};

const ITEMS: NavItem[] = [
  { id: "workspace", label: LEFT_RAIL_STUDIO_LABELS.workspace, icon: Boxes, ready: true },
  { id: "mission", label: LEFT_RAIL_STUDIO_LABELS.mission, icon: Crosshair, ready: true },
  { id: "portfolio", label: LEFT_RAIL_STUDIO_LABELS.portfolio, icon: LayoutGrid, ready: true },
  { id: "ontology", label: LEFT_RAIL_STUDIO_LABELS.ontology, icon: Binary, ready: true },
  { id: "triad", label: LEFT_RAIL_STUDIO_LABELS.triad, icon: LayoutDashboard, ready: true },
  { id: "timeline", label: LEFT_RAIL_STUDIO_LABELS.timeline, icon: Timer, ready: true },
  { id: "graph", label: LEFT_RAIL_STUDIO_LABELS.graph, icon: Network, ready: true },
  { id: "map", label: LEFT_RAIL_STUDIO_LABELS.map, icon: Globe2, ready: true },
  { id: "ach", label: LEFT_RAIL_STUDIO_LABELS.ach, icon: Scale, ready: true },
  { id: "oql", label: LEFT_RAIL_STUDIO_LABELS.oql, icon: FileSearch, ready: true },
  { id: "queryBuilder", label: LEFT_RAIL_STUDIO_LABELS.queryBuilder, icon: Filter, ready: true },
  { id: "intel", label: LEFT_RAIL_STUDIO_LABELS.intel, icon: GitBranch, ready: true },
  { id: "dossier", label: LEFT_RAIL_STUDIO_LABELS.dossier, icon: FileText, ready: true },
  { id: "briefing", label: LEFT_RAIL_STUDIO_LABELS.briefing, icon: Newspaper, ready: true },
  { id: "notebook", label: LEFT_RAIL_STUDIO_LABELS.notebook, icon: NotebookPen, ready: true },
  { id: "lineage", label: LEFT_RAIL_STUDIO_LABELS.lineage, icon: GitFork, ready: true },
  { id: "dossier360", label: LEFT_RAIL_STUDIO_LABELS.dossier360, icon: ScanSearch, ready: true },
  { id: "pathfinding", label: LEFT_RAIL_STUDIO_LABELS.pathfinding, icon: Route, ready: true },
  { id: "compare", label: LEFT_RAIL_STUDIO_LABELS.compare, icon: Columns2, ready: true },
  { id: "temporalReplay", label: LEFT_RAIL_STUDIO_LABELS.temporalReplay, icon: History, ready: true },
  { id: "health", label: LEFT_RAIL_STUDIO_LABELS.health, icon: Activity, ready: true },
  { id: "bulkTriage", label: LEFT_RAIL_STUDIO_LABELS.bulkTriage, icon: ListChecks, ready: true },
  { id: "relationships", label: LEFT_RAIL_STUDIO_LABELS.relationships, icon: Share2, ready: true },
  { id: "evidenceVault", label: LEFT_RAIL_STUDIO_LABELS.evidenceVault, icon: Archive, ready: true },
  {
    id: "assertionConflicts",
    label: LEFT_RAIL_STUDIO_LABELS.assertionConflicts,
    icon: GitCompare,
    ready: true,
  },
  {
    id: "releaseReadiness",
    label: LEFT_RAIL_STUDIO_LABELS.releaseReadiness,
    icon: ShieldCheck,
    ready: true,
  },
  { id: "caseCompare", label: LEFT_RAIL_STUDIO_LABELS.caseCompare, icon: Diff, ready: true },
  { id: "achSensitivity", label: LEFT_RAIL_STUDIO_LABELS.achSensitivity, icon: FlaskConical, ready: true },
  { id: "egoNetwork", label: LEFT_RAIL_STUDIO_LABELS.egoNetwork, icon: Orbit, ready: true },
  {
    id: "temporalAnomalies",
    label: LEFT_RAIL_STUDIO_LABELS.temporalAnomalies,
    icon: Siren,
    ready: true,
  },
  {
    id: "identifierCorrelation",
    label: LEFT_RAIL_STUDIO_LABELS.identifierCorrelation,
    icon: Fingerprint,
    ready: true,
  },
  {
    id: "blindspotAnalysis",
    label: LEFT_RAIL_STUDIO_LABELS.blindspotAnalysis,
    icon: ShieldAlert,
    ready: true,
  },
  { id: "blueprints", label: LEFT_RAIL_STUDIO_LABELS.blueprints, icon: LayoutTemplate, ready: true },
  { id: "snapshots", label: LEFT_RAIL_STUDIO_LABELS.snapshots, icon: Camera, ready: true },
  { id: "playbooks", label: LEFT_RAIL_STUDIO_LABELS.playbooks, icon: ListTree, ready: true },
  { id: "collectors", label: LEFT_RAIL_STUDIO_LABELS.collectors, icon: Radar, ready: true },
  { id: "proposals", label: LEFT_RAIL_STUDIO_LABELS.proposals, icon: Inbox, ready: true },
  { id: "resolution", label: LEFT_RAIL_STUDIO_LABELS.resolution, icon: Split, ready: true },
  { id: "audit", label: LEFT_RAIL_STUDIO_LABELS.audit, icon: BookOpenCheck, ready: true },
  { id: "auditChain", label: LEFT_RAIL_STUDIO_LABELS.auditChain, icon: Link2, ready: true },
  { id: "stix", label: LEFT_RAIL_STUDIO_LABELS.stix, icon: Waypoints, ready: true },
  { id: "cases", label: LEFT_RAIL_STUDIO_LABELS.cases, icon: FolderArchive, ready: true },
  { id: "views", label: LEFT_RAIL_STUDIO_LABELS.views, icon: Bookmark, ready: true },
  { id: "governance", label: LEFT_RAIL_STUDIO_LABELS.governance, icon: Shield, ready: true },
];

const ITEM_BY_ID: ReadonlyMap<AppView, NavItem> = new Map(ITEMS.map((item) => [item.id, item]));

type Props = {
  active: AppView;
  secondaryActive?: AppView | null;
  onSelect: (view: AppView) => void;
  pendingProposalCount?: number;
};

function toggleCollapsedGroup(
  collapsed: ReadonlySet<LeftRailGroupId>,
  groupId: LeftRailGroupId,
): Set<LeftRailGroupId> {
  const next = new Set(collapsed);
  if (next.has(groupId)) {
    next.delete(groupId);
    return next;
  }
  next.add(groupId);
  return next;
}

export function LeftRail({
  active,
  secondaryActive = null,
  onSelect,
  pendingProposalCount = 0,
}: Props) {
  const [filterQuery, setFilterQuery] = useState("");
  const [collapsedGroups, setCollapsedGroups] = useState<ReadonlySet<LeftRailGroupId>>(
    () => new Set(),
  );
  const [seenActive, setSeenActive] = useState(active);
  const isFiltering = filterQuery.trim().length > 0;
  const visibleGroups = useMemo(() => filterLeftRailGroups(filterQuery), [filterQuery]);

  if (active !== seenActive) {
    setSeenActive(active);
    const activeGroupId = groupIdForView(active);
    if (collapsedGroups.has(activeGroupId)) {
      const next = new Set(collapsedGroups);
      next.delete(activeGroupId);
      setCollapsedGroups(next);
    }
  }

  const clearFilter = (): void => {
    setFilterQuery("");
  };

  const onFilterKeyDown = (event: KeyboardEvent<HTMLInputElement>): void => {
    if (event.key !== "Escape") {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    clearFilter();
  };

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
      <div className="border-b px-2 py-2" style={{ borderColor: "var(--border)" }}>
        <label className="relative block">
          <span className="sr-only">Filter studios</span>
          <Search
            size={12}
            strokeWidth={1.75}
            className="pointer-events-none absolute left-2 top-1/2 -translate-y-1/2"
            style={{ color: "var(--text-faint)" }}
          />
          <input
            type="text"
            value={filterQuery}
            onChange={(event) => setFilterQuery(event.target.value)}
            onKeyDown={onFilterKeyDown}
            placeholder="Filter studios…"
            autoComplete="off"
            spellCheck={false}
            className="w-full rounded-[3px] border py-1 pl-6 pr-6 text-[11px] outline-none"
            style={{
              background: "var(--bg-2)",
              borderColor: "var(--border)",
              color: "var(--text)",
            }}
            data-testid="rail-filter"
          />
          {filterQuery.length > 0 && (
            <button
              type="button"
              onClick={clearFilter}
              className="absolute right-1 top-1/2 flex h-4 w-4 -translate-y-1/2 items-center justify-center rounded-[2px]"
              style={{ color: "var(--text-muted)" }}
              aria-label="Clear studio filter"
              data-testid="rail-filter-clear"
            >
              <X size={11} strokeWidth={2} />
            </button>
          )}
        </label>
      </div>
      <div className="scroll-thin flex min-h-0 flex-1 flex-col gap-1 overflow-y-auto p-2">
        {visibleGroups.length === 0 ? (
          <div
            className="px-2 py-3 text-[11px]"
            style={{ color: "var(--text-faint)" }}
            data-testid="rail-filter-empty"
          >
            No studios match
          </div>
        ) : (
          visibleGroups.map((group) => {
            const isCollapsed = !isFiltering && collapsedGroups.has(group.id);
            const containsActive = group.viewIds.includes(active);
            const containsSecondary =
              secondaryActive !== null && group.viewIds.includes(secondaryActive);
            const Chevron = isCollapsed ? ChevronRight : ChevronDown;
            return (
              <section key={group.id} data-testid={`rail-group-${group.id}`}>
                <button
                  type="button"
                  onClick={() => {
                    if (isFiltering) {
                      return;
                    }
                    setCollapsedGroups((current) => toggleCollapsedGroup(current, group.id));
                  }}
                  className="flex w-full items-center gap-1 rounded-[3px] px-1.5 py-1 text-left"
                  style={{ color: "var(--text-muted)" }}
                  aria-expanded={!isCollapsed}
                  data-testid={`rail-group-toggle-${group.id}`}
                >
                  <Chevron size={12} strokeWidth={1.75} />
                  <span className="min-w-0 flex-1 text-[10px] font-semibold uppercase tracking-wide">
                    {group.label}
                  </span>
                  {isCollapsed && (containsActive || containsSecondary) && (
                    <span
                      className="h-1.5 w-1.5 shrink-0 rounded-full"
                      style={{ background: "var(--accent)" }}
                      data-testid={`rail-group-active-${group.id}`}
                      aria-hidden="true"
                    />
                  )}
                  <span
                    className="rounded-[2px] px-1 py-0.5 text-[9px] mono"
                    style={{ background: "var(--bg-3)", color: "var(--text-faint)" }}
                    data-testid={`rail-group-count-${group.id}`}
                  >
                    {group.matchCount}
                  </span>
                </button>
                {!isCollapsed && (
                  <ul className="mt-0.5 flex flex-col gap-0.5">
                    {group.viewIds.map((viewId) => {
                      const item = ITEM_BY_ID.get(viewId);
                      if (!item) {
                        return null;
                      }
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
                            aria-current={isActive ? "page" : undefined}
                          >
                            <Icon size={14} strokeWidth={1.75} />
                            <span className="flex-1 truncate text-[12px]">{item.label}</span>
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
                              <span
                                className="text-[9px] uppercase tracking-wider"
                                style={{ color: "var(--text-faint)" }}
                              >
                                soon
                              </span>
                            )}
                          </button>
                        </li>
                      );
                    })}
                  </ul>
                )}
              </section>
            );
          })
        )}
      </div>
    </nav>
  );
}
