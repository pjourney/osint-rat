import { useEffect, useMemo, useRef, useState } from "react";
import type { AppView, InvestigationSummary, SearchHit } from "../api/types";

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
  searchHits: SearchHit[];
  onSearch: (query: string) => void;
  onSelectHit: (hit: SearchHit) => void;
  graphActions?: PaletteItem[];
  governanceActions?: PaletteItem[];
};

const VIEWS: Array<{ id: AppView; label: string; hint: string }> = [
  { id: "workspace", label: "Open Workspace Overview", hint: "case KPIs" },
  { id: "ontology", label: "Open Ontology Explorer", hint: "entities" },
  { id: "triad", label: "Open Synchronized Triad", hint: "graph · map · timeline" },
  { id: "timeline", label: "Open Chronological Timeline", hint: "events · findings" },
  { id: "audit", label: "Open Audit & Custody Log", hint: "hash chain" },
  { id: "graph", label: "Switch to Graph Workbench", hint: "link analysis" },
  { id: "map", label: "Open Geospatial Map", hint: "offline · haversine" },
  { id: "ach", label: "Open ACH Matrix", hint: "competing hypotheses" },
  { id: "oql", label: "Open OQL Console", hint: "saved views" },
  { id: "intel", label: "Open Pattern-of-Life & Pivot", hint: "analytics" },
  { id: "dossier", label: "Open Intelligence Dossier Composer", hint: "brief · export" },
  { id: "snapshots", label: "Open Snapshots & Delta Diff", hint: "collector runs" },
  { id: "proposals", label: "Open Proposal Review Queue", hint: "HITL approve" },
  { id: "governance", label: "Open Governance Studio", hint: "watches · release" },
];

export function CommandPalette({
  open,
  onClose,
  cases,
  onNavigate,
  onSelectCase,
  searchHits,
  onSearch,
  onSelectHit,
  graphActions = [],
  governanceActions = [],
}: Props) {
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);

  const items = useMemo(() => {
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
      ...searchHits.map((hit) => ({
        id: `hit:${hit.kind}:${hit.item_id}`,
        label: hit.title,
        hint: `${hit.short_ref} · ${hit.kind}`,
        group: "Search",
        run: () => {
          onSelectHit(hit);
          onClose();
        },
      })),
    ];
    if (!q) {
      return base;
    }
    return base.filter(
      (item) =>
        item.label.toLowerCase().includes(q) ||
        item.hint.toLowerCase().includes(q) ||
        item.group.toLowerCase().includes(q),
    );
  }, [
    cases,
    governanceActions,
    graphActions,
    onClose,
    onNavigate,
    onSelectCase,
    onSelectHit,
    query,
    searchHits,
  ]);

  useEffect(() => {
    if (!open) {
      return;
    }
    setQuery("");
    setIndex(0);
    const timer = window.setTimeout(() => inputRef.current?.focus(), 10);
    return () => window.clearTimeout(timer);
  }, [open]);

  useEffect(() => {
    setIndex(0);
  }, [query, searchHits]);

  useEffect(() => {
    onSearch(query);
  }, [onSearch, query]);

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
        setIndex((value) => Math.min(value + 1, Math.max(items.length - 1, 0)));
        return;
      }
      if (event.key === "ArrowUp") {
        event.preventDefault();
        setIndex((value) => Math.max(value - 1, 0));
        return;
      }
      if (event.key === "Enter") {
        event.preventDefault();
        items[index]?.run();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [index, items, onClose, open]);

  if (!open) {
    return null;
  }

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
          placeholder="Jump to case, view, or search entities…"
          className="w-full border-b bg-transparent px-4 py-3 text-[13px] outline-none"
          style={{ borderColor: "var(--border)" }}
          data-testid="palette-input"
        />
        <ul className="max-h-[360px] overflow-auto scroll-thin py-1" data-testid="palette-list">
          {items.length === 0 && (
            <li className="px-4 py-3 text-[12px]" style={{ color: "var(--text-faint)" }}>
              No matches
            </li>
          )}
          {items.map((item, itemIndex) => {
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
                  <span className="w-16 text-[10px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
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
        </ul>
      </div>
    </div>
  );
}

export function filterPaletteItems(
  items: Array<{ label: string; hint: string; group: string }>,
  query: string,
): Array<{ label: string; hint: string; group: string }> {
  const q = query.trim().toLowerCase();
  if (!q) {
    return items;
  }
  return items.filter(
    (item) =>
      item.label.toLowerCase().includes(q) ||
      item.hint.toLowerCase().includes(q) ||
      item.group.toLowerCase().includes(q),
  );
}
