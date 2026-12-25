import { useEffect, useMemo, useRef, useState } from "react";
import type { AppView, GlobalSearchHit, InvestigationSummary, Marking } from "../api/types";
import { MarkingPill } from "./MarkingPill";

export type PaletteItem = {
  id: string;
  label: string;
  hint: string;
  group: string;
  run: () => void;
};

type Props = {
  open: boolean;
  onClose: () => void;
  cases: InvestigationSummary[];
  onNavigate: (view: AppView) => void;
  onSelectCase: (id: string) => void;
  searchAll: (query: string, signal: AbortSignal) => Promise<{ hits: GlobalSearchHit[] }>;
  onSelectGlobalHit: (hit: GlobalSearchHit) => void;
  graphActions?: PaletteItem[];
  governanceActions?: PaletteItem[];
  workbenchActions?: PaletteItem[];
};

const VIEWS: Array<{ id: AppView; label: string; hint: string }> = [
  { id: "workspace", label: "Open Workspace Overview", hint: "case KPIs" },
  { id: "mission", label: "Open Mission Control", hint: "multi-case operations portfolio" },
  { id: "portfolio", label: "Open Portfolio Operations Studio", hint: "matrix · overlap · TLP posture" },
  { id: "ontology", label: "Open Ontology Explorer", hint: "entities" },
  { id: "triad", label: "Open Synchronized Triad", hint: "graph · map · timeline" },
  { id: "timeline", label: "Open Chronological Timeline", hint: "events · findings" },
  { id: "audit", label: "Open Audit & Custody Log", hint: "hash chain" },
  { id: "auditChain", label: "Open Audit Chain Explorer", hint: "SHA-256 · TLP ledger · forensic export" },
  { id: "graph", label: "Switch to Graph Workbench", hint: "link analysis" },
  { id: "map", label: "Open Geo Map Studio", hint: "offline · clusters · infrastructure" },
  { id: "ach", label: "Open ACH Studio", hint: "ACH matrix & Admiralty corroboration" },
  { id: "oql", label: "Open OQL Studio", hint: "query · highlight · views" },
  {
    id: "queryBuilder",
    label: "Open Visual Query Builder",
    hint: "facets · compiled OQL · TLP histograms",
  },
  { id: "intel", label: "Open Pattern-of-Life & Pivot", hint: "analytics" },
  { id: "dossier", label: "Open Intelligence Dossier Composer", hint: "brief · export" },
  { id: "briefing", label: "Open Briefing Studio", hint: "executive dossier · server preview" },
  { id: "notebook", label: "Open Investigator Notebook Studio", hint: "live citations · TLP preview · audited export" },
  { id: "lineage", label: "Open Data Lineage & Source Reliability Studio", hint: "provenance DAG · Admiralty · AI-only triage" },
  { id: "dossier360", label: "Open Entity Dossier 360 Studio", hint: "object view · relationships · citation" },
  { id: "pathfinding", label: "Open Pathfinding & Chokepoint Studio", hint: "k-shortest paths · min-cut · what-if" },
  { id: "compare", label: "Open Entity Comparison Studio", hint: "side-by-side · jaccard · property diffs" },
  { id: "temporalReplay", label: "Open Temporal Replay Studio", hint: "keyframes · playback · graph evolution" },
  { id: "health", label: "Open Ontology Health Studio", hint: "scorecard · findings · coverage" },
  { id: "bulkTriage", label: "Open Bulk Triage Studio", hint: "multi-entity · dry-run · audited apply" },
  { id: "relationships", label: "Open Relationship Matrix Studio", hint: "heatmap · corroboration · link risk" },
  { id: "evidenceVault", label: "Open Evidence Vault Studio", hint: "SHA-256 · NATO · forensic flags" },
  { id: "assertionConflicts", label: "Open Assertion Conflict Studio", hint: "property conflicts · dry-run · audited resolve" },
  { id: "releaseReadiness", label: "Open Release Gate Studio", hint: "verdict · 8 gates · redaction preview" },
  { id: "caseCompare", label: "Open Case Diff Studio", hint: "cross-case overlap · attribute diffs · shared evidence" },
  { id: "achSensitivity", label: "Open ACH Sensitivity Studio", hint: "leave-one-out · stress tests · what-if" },
  { id: "egoNetwork", label: "Open Ego-Network Studio", hint: "n-hop subgraph · radial rings · frontier" },
  { id: "temporalAnomalies", label: "Open Temporal Anomalies Studio", hint: "bursts · dormancy · co-occurrence · z-score" },
  { id: "identifierCorrelation", label: "Open Identifier Correlation Studio", hint: "aliases · handles · shared identifiers · collisions" },
  { id: "blindspotAnalysis", label: "Open Blind-Spot Analysis Studio", hint: "red team · resilience · collector coverage" },
  { id: "blueprints", label: "Open Investigation Blueprints Studio", hint: "templates · dry-run · idempotent apply" },
  { id: "snapshots", label: "Open Snapshot Delta-Diffing Studio", hint: "passive collector runs" },
  {
    id: "playbooks",
    label: "Open Playbook Orchestration Studio",
    hint: "passive dry-run · collection history",
  },
  {
    id: "collectors",
    label: "Open Collector & Sidecar Registry Studio",
    hint: "collectors · passive catalog · dry-run manifests",
  },
  { id: "proposals", label: "Open AI Proposal Review Studio", hint: "HITL queue · diff · audit" },
  {
    id: "resolution",
    label: "Open Entity Resolution & Conflict Triage Studio",
    hint: "never auto-merge · V17 ledger",
  },
  { id: "stix", label: "Open STIX 2.1 Indicator Studio", hint: "export · import · TLP" },
  { id: "cases", label: "Open Cases & Archives Studio", hint: "portfolio · Format 5 · doctor" },
  { id: "views", label: "Open Saved Views & Workspaces Studio", hint: "bookmarks · TLP preview · OQL" },
  { id: "governance", label: "Open Governance Studio", hint: "watches · release" },
];

const SEARCH_DEBOUNCE_MS = 180;
const MIN_LIVE_QUERY_CHARS = 2;

export function CommandPalette({
  open,
  onClose,
  cases,
  onNavigate,
  onSelectCase,
  searchAll,
  onSelectGlobalHit,
  graphActions = [],
  governanceActions = [],
  workbenchActions = [],
}: Props) {
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const [globalHits, setGlobalHits] = useState<GlobalSearchHit[]>([]);
  const [searchLoading, setSearchLoading] = useState(false);
  const [searchError, setSearchError] = useState<string | null>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  const commandItems = useMemo(() => {
    const q = query.trim().toLowerCase();
    const base: PaletteItem[] = [
      ...VIEWS.map((view) => ({
        id: `view:${view.id}`,
        label: view.label,
        hint: view.hint,
        group: "Views",
        run: () => {
          onNavigate(view.id);
          onClose();
        },
      })),
      ...cases.map((item) => ({
        id: `case:${item.investigation.id}`,
        label: item.investigation.name,
        hint: item.investigation.id.slice(0, 8),
        group: "Cases",
        run: () => {
          onSelectCase(item.investigation.id);
          onClose();
        },
      })),
      ...graphActions.map((action) => ({
        ...action,
        run: () => {
          action.run();
          onClose();
        },
      })),
      ...governanceActions.map((action) => ({
        ...action,
        run: () => {
          action.run();
          onClose();
        },
      })),
      ...workbenchActions.map((action) => ({
        ...action,
        run: () => {
          action.run();
          onClose();
        },
      })),
    ];
    if (!q) {
      return base;
    }
    return filterPaletteItems(base, q);
  }, [
    cases,
    governanceActions,
    graphActions,
    workbenchActions,
    onClose,
    onNavigate,
    onSelectCase,
    query,
  ]);

  const globalItems = useMemo(
    () =>
      globalHits.map((hit) => ({
        id: `global:${hit.investigation_id}:${hit.record_kind}:${hit.record_id}`,
        hit,
        run: () => {
          onSelectGlobalHit(hit);
          onClose();
        },
      })),
    [globalHits, onClose, onSelectGlobalHit],
  );

  const flatItems = useMemo(() => {
    return [
      ...commandItems.map((item) => ({ kind: "command" as const, item })),
      ...globalItems.map((item) => ({ kind: "global" as const, item })),
    ];
  }, [commandItems, globalItems]);

  useEffect(() => {
    if (!open) {
      return;
    }
    setQuery("");
    setIndex(0);
    setGlobalHits([]);
    setSearchError(null);
    setSearchLoading(false);
    const timer = window.setTimeout(() => inputRef.current?.focus(), 10);
    return () => window.clearTimeout(timer);
  }, [open]);

  useEffect(() => {
    setIndex(0);
  }, [query, globalHits, commandItems]);

  useEffect(() => {
    const trimmed = query.trim();
    if (!open || trimmed.length < MIN_LIVE_QUERY_CHARS) {
      setGlobalHits([]);
      setSearchLoading(false);
      setSearchError(null);
      return;
    }
    const controller = new AbortController();
    setSearchLoading(true);
    setSearchError(null);
    const timer = window.setTimeout(() => {
      void searchAll(trimmed, controller.signal)
        .then((page) => {
          if (controller.signal.aborted) {
            return;
          }
          setGlobalHits(page.hits);
          setSearchLoading(false);
        })
        .catch((error: unknown) => {
          if (controller.signal.aborted) {
            return;
          }
          const name =
            error && typeof error === "object" && "name" in error
              ? String((error as { name?: string }).name)
              : "";
          if (name === "AbortError") {
            return;
          }
          setGlobalHits([]);
          setSearchLoading(false);
          setSearchError("Search unavailable");
        });
    }, SEARCH_DEBOUNCE_MS);
    return () => {
      controller.abort();
      window.clearTimeout(timer);
    };
  }, [open, query, searchAll]);

  useEffect(() => {
    if (!open) {
      return;
    }
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        onClose();
        return;
      }
      if (event.key === "ArrowDown") {
        event.preventDefault();
        setIndex((value) => Math.min(value + 1, Math.max(flatItems.length - 1, 0)));
        return;
      }
      if (event.key === "ArrowUp") {
        event.preventDefault();
        setIndex((value) => Math.max(value - 1, 0));
        return;
      }
      if (event.key === "Enter") {
        event.preventDefault();
        const selected = flatItems[index];
        if (!selected) {
          return;
        }
        if (selected.kind === "command") {
          selected.item.run();
        } else {
          selected.item.run();
        }
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [flatItems, index, onClose, open]);

  if (!open) {
    return null;
  }

  const showGlobalSection = query.trim().length >= MIN_LIVE_QUERY_CHARS;

  return (
    <div
      className="fixed inset-0 z-50 flex items-start justify-center bg-black/55 px-4 pt-[12vh]"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) {
          onClose();
        }
      }}
      data-testid="command-palette"
    >
      <div
        className="w-full max-w-xl overflow-hidden rounded-[4px] border shadow-2xl animate-fade-rise"
        style={{ background: "var(--bg-1)", borderColor: "var(--border-strong)" }}
      >
        <input
          ref={inputRef}
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          placeholder="Jump to case, view, or search across all cases…"
          className="w-full border-b bg-transparent px-4 py-3 text-[13px] outline-none"
          style={{ borderColor: "var(--border)" }}
          data-testid="palette-input"
        />
        <ul className="max-h-[360px] overflow-auto scroll-thin py-1" data-testid="palette-list">
          {flatItems.length === 0 && !searchLoading && (
            <li className="px-4 py-3 text-[12px]" style={{ color: "var(--text-faint)" }}>
              {showGlobalSection && searchError
                ? searchError
                : showGlobalSection
                  ? "No matches across cases"
                  : "No matches"}
            </li>
          )}
          {commandItems.map((item, itemIndex) => {
            const selected = itemIndex === index;
            return (
              <li key={item.id}>
                <button
                  type="button"
                  className="flex w-full items-center gap-3 px-4 py-2 text-left"
                  style={{
                    background: selected ? "var(--accent-soft)" : "transparent",
                  }}
                  onMouseEnter={() => setIndex(itemIndex)}
                  onClick={() => item.run()}
                >
                  <span
                    className="w-24 shrink-0 text-[10px] uppercase tracking-wider"
                    style={{ color: "var(--text-faint)" }}
                  >
                    {item.group}
                  </span>
                  <span className="flex-1 truncate text-[12px]">{item.label}</span>
                  <span className="mono truncate text-[10px]" style={{ color: "var(--text-muted)" }}>
                    {item.hint}
                  </span>
                </button>
              </li>
            );
          })}
          {showGlobalSection && (
            <li
              className="px-4 pb-1 pt-2 text-[10px] uppercase tracking-wider"
              style={{ color: "var(--text-faint)" }}
              data-testid="palette-global-heading"
            >
              Across All Cases
              {searchLoading ? (
                <span className="ml-2 normal-case tracking-normal" data-testid="palette-search-loading">
                  searching…
                </span>
              ) : null}
            </li>
          )}
          {showGlobalSection && searchError && commandItems.length > 0 && (
            <li className="px-4 py-2 text-[12px]" style={{ color: "var(--text-faint)" }}>
              {searchError}
            </li>
          )}
          {globalItems.map((item, offset) => {
            const itemIndex = commandItems.length + offset;
            const selected = itemIndex === index;
            const hit = item.hit;
            return (
              <li key={item.id}>
                <button
                  type="button"
                  className="flex w-full flex-col gap-1 px-4 py-2 text-left"
                  style={{
                    background: selected ? "var(--accent-soft)" : "transparent",
                  }}
                  onMouseEnter={() => setIndex(itemIndex)}
                  onClick={() => item.run()}
                  data-testid={`palette-global-hit-${offset}`}
                >
                  <div className="flex w-full items-center gap-2">
                    <span
                      className="rounded-[2px] border px-1.5 py-0.5 text-[10px]"
                      style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
                    >
                      {hit.investigation_name}
                    </span>
                    <MarkingPill marking={hit.marking as Marking} />
                    <span
                      className="rounded-[2px] px-1.5 py-0.5 text-[10px] uppercase tracking-wider"
                      style={{ background: "var(--bg-2)", color: "var(--text-faint)" }}
                    >
                      {hit.record_kind}
                    </span>
                    <span className="flex-1 truncate text-[12px]">{hit.title}</span>
                  </div>
                  {hit.snippet ? (
                    <span className="truncate text-[11px]" style={{ color: "var(--text-muted)" }}>
                      {hit.snippet}
                    </span>
                  ) : null}
                </button>
              </li>
            );
          })}
        </ul>
      </div>
    </div>
  );
}

export function filterPaletteItems<T extends { label: string; hint: string; group: string }>(
  items: T[],
  query: string,
): T[] {
  const q = query.trim().toLowerCase();
  if (!q) {
    return items;
  }
  return items
    .filter(
      (item) =>
        item.label.toLowerCase().includes(q) ||
        item.hint.toLowerCase().includes(q) ||
        item.group.toLowerCase().includes(q),
    )
    .slice()
    .sort((left, right) => paletteMatchRank(left, q) - paletteMatchRank(right, q));
}

function paletteMatchRank(
  item: { label: string; hint: string; group: string },
  query: string,
): number {
  if (item.label.toLowerCase().includes(query)) {
    return 0;
  }
  if (item.group.toLowerCase().includes(query)) {
    return 1;
  }
  return 2;
}

export function resolveGlobalHitNavigation(hit: GlobalSearchHit): {
  caseId: string;
  view: AppView;
  selectedEntityId: string | null;
} {
  const caseId = hit.investigation_id;
  if (hit.record_kind === "entity") {
    return { caseId, view: "ontology", selectedEntityId: hit.record_id };
  }
  if (hit.record_kind === "event") {
    return { caseId, view: "timeline", selectedEntityId: null };
  }
  if (hit.record_kind === "finding" || hit.record_kind === "source") {
    return { caseId, view: "dossier", selectedEntityId: null };
  }
  return { caseId, view: "ontology", selectedEntityId: null };
}
