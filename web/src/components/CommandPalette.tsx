import { useEffect, useMemo, useRef, useState } from "react";
import type { AppView, GlobalSearchHit, InvestigationSummary, Marking } from "../api/types";
import { NAV_CHORDS } from "../lib/shortcuts";
import { MarkingPill } from "./MarkingPill";
import {
  LEFT_RAIL_GROUPS,
  LEFT_RAIL_STUDIO_LABELS,
  type LeftRailGroupId,
} from "./leftRailGroups";

export type PaletteItem = {
  id: string;
  label: string;
  hint: string;
  group: string;
  run: () => void;
  viewId?: AppView;
  chord?: string | null;
  split?: () => void;
};

export type StudioPaletteEntry = {
  viewId: AppView;
  label: string;
  domain: string;
  groupId: LeftRailGroupId;
  chord: string | null;
};

type Props = {
  open: boolean;
  onClose: () => void;
  cases: InvestigationSummary[];
  onNavigate: (view: AppView) => void;
  onNavigateSplit?: (view: AppView) => void;
  onSelectCase: (id: string) => void;
  searchAll: (query: string, signal: AbortSignal) => Promise<{ hits: GlobalSearchHit[] }>;
  onSelectGlobalHit: (hit: GlobalSearchHit) => void;
  graphActions?: PaletteItem[];
  governanceActions?: PaletteItem[];
  workbenchActions?: PaletteItem[];
};

const SEARCH_DEBOUNCE_MS = 180;
const MIN_LIVE_QUERY_CHARS = 2;

const VIEW_CHORDS: Partial<Record<AppView, string>> = Object.fromEntries(
  Object.entries(NAV_CHORDS).map(([key, view]) => [view, `g ${key}`]),
);

export function listStudioPaletteEntries(): StudioPaletteEntry[] {
  return LEFT_RAIL_GROUPS.flatMap((group) =>
    group.viewIds.map((viewId) => ({
      viewId,
      label: LEFT_RAIL_STUDIO_LABELS[viewId],
      domain: group.label,
      groupId: group.id,
      chord: VIEW_CHORDS[viewId] ?? null,
    })),
  );
}

function studioHint(entry: StudioPaletteEntry): string {
  return entry.chord ? `${entry.viewId} · ${entry.chord}` : entry.viewId;
}

function matchesStudioQuery(entry: StudioPaletteEntry, query: string): boolean {
  const needle = query.trim().toLowerCase();
  if (needle.length === 0) {
    return true;
  }
  const chord = entry.chord?.toLowerCase() ?? "";
  const compactChord = chord.replaceAll(" ", "");
  const compactNeedle = needle.replaceAll(" ", "");
  return (
    entry.label.toLowerCase().includes(needle) ||
    entry.domain.toLowerCase().includes(needle) ||
    entry.viewId.toLowerCase().includes(needle) ||
    chord.includes(needle) ||
    compactChord.includes(compactNeedle)
  );
}

export function CommandPalette({
  open,
  onClose,
  cases,
  onNavigate,
  onNavigateSplit,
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

  const studioEntries = useMemo(() => listStudioPaletteEntries(), []);

  const studioItems = useMemo(() => {
    const q = query.trim().toLowerCase();
    const matched = studioEntries.filter((entry) => matchesStudioQuery(entry, q));
    return matched.map((entry) => ({
      id: `view:${entry.viewId}`,
      label: entry.label,
      hint: studioHint(entry),
      group: entry.domain,
      viewId: entry.viewId,
      chord: entry.chord,
      groupId: entry.groupId,
      run: () => {
        onNavigate(entry.viewId);
        onClose();
      },
      split: () => {
        if (onNavigateSplit) {
          onNavigateSplit(entry.viewId);
        } else {
          onNavigate(entry.viewId);
        }
        onClose();
      },
    }));
  }, [onClose, onNavigate, onNavigateSplit, query, studioEntries]);

  const otherItems = useMemo(() => {
    const q = query.trim().toLowerCase();
    const base: PaletteItem[] = [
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
    onSelectCase,
    query,
  ]);

  const commandItems = useMemo(() => [...studioItems, ...otherItems], [otherItems, studioItems]);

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
        if (selected.kind === "command" && event.shiftKey && selected.item.split) {
          selected.item.split();
          return;
        }
        selected.item.run();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [flatItems, index, onClose, open]);

  if (!open) {
    return null;
  }

  const showGlobalSection = query.trim().length >= MIN_LIVE_QUERY_CHARS;
  const studioIndexById = new Map(studioItems.map((item, itemIndex) => [item.id, itemIndex]));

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
        className="w-full max-w-2xl overflow-hidden rounded-[4px] border shadow-2xl animate-fade-rise"
        style={{ background: "var(--bg-1)", borderColor: "var(--border-strong)" }}
      >
        <input
          ref={inputRef}
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          placeholder="Jump to studio, case, chord, or search across all cases…"
          className="w-full border-b bg-transparent px-4 py-3 text-[13px] outline-none"
          style={{ borderColor: "var(--border)" }}
          data-testid="palette-input"
        />
        <ul className="max-h-[min(560px,62vh)] overflow-auto scroll-thin py-1" data-testid="palette-list">
          {flatItems.length === 0 && !searchLoading && (
            <li className="px-4 py-3 text-[12px]" style={{ color: "var(--text-faint)" }}>
              {showGlobalSection && searchError
                ? searchError
                : showGlobalSection
                  ? "No matches across cases"
                  : "No matches"}
            </li>
          )}
          {LEFT_RAIL_GROUPS.map((group) => {
            const groupItems = studioItems.filter((item) => item.groupId === group.id);
            if (groupItems.length === 0) {
              return null;
            }
            return (
              <li key={`domain:${group.id}`}>
                <div
                  className="px-4 pb-1 pt-2 text-[10px] uppercase tracking-wider"
                  style={{ color: "var(--text-faint)" }}
                  data-testid={`palette-domain-${group.id}`}
                >
                  {group.label}
                </div>
                <ul>
                  {groupItems.map((item) => {
                    const itemIndex = studioIndexById.get(item.id) ?? 0;
                    const selected = itemIndex === index;
                    return (
                      <li key={item.id}>
                        <div
                          className="flex w-full items-center gap-2 px-3 py-1"
                          style={{
                            background: selected ? "var(--accent-soft)" : "transparent",
                          }}
                          onMouseEnter={() => setIndex(itemIndex)}
                        >
                          <button
                            type="button"
                            className="flex min-w-0 flex-1 items-center gap-3 px-1 py-1 text-left"
                            onClick={() => item.run()}
                            data-testid={`palette-studio-${item.viewId}`}
                          >
                            <span
                              className="w-[9.5rem] shrink-0 truncate rounded-[2px] border px-1.5 py-0.5 text-[10px]"
                              style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
                              data-testid={`palette-badge-${item.viewId}`}
                            >
                              {item.group}
                            </span>
                            <span className="min-w-0 flex-1 truncate text-[12px]">{item.label}</span>
                            {item.chord ? (
                              <span
                                className="mono shrink-0 rounded-[2px] border px-1.5 py-0.5 text-[10px]"
                                style={{
                                  borderColor: "var(--border)",
                                  background: "var(--bg-2)",
                                  color: "var(--accent)",
                                }}
                                data-testid={`palette-chord-${item.viewId}`}
                              >
                                {item.chord}
                              </span>
                            ) : null}
                          </button>
                          <button
                            type="button"
                            className="shrink-0 rounded-[2px] border px-1.5 py-0.5 text-[10px] uppercase tracking-wider"
                            style={{ borderColor: "var(--border)", color: "var(--text-faint)" }}
                            onClick={(event) => {
                              event.stopPropagation();
                              item.split();
                            }}
                            data-testid={`palette-split-${item.viewId}`}
                          >
                            Split
                          </button>
                        </div>
                      </li>
                    );
                  })}
                </ul>
              </li>
            );
          })}
          {otherItems.map((item, offset) => {
            const itemIndex = studioItems.length + offset;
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
        <div
          className="flex flex-wrap items-center gap-x-3 gap-y-1 border-t px-4 py-2 text-[10px]"
          style={{ borderColor: "var(--border)", color: "var(--text-faint)" }}
          data-testid="palette-footer"
        >
          <span>↑↓ navigate</span>
          <span>↵ open</span>
          <span>⇧↵ split view</span>
          <span>esc close</span>
        </div>
      </div>
    </div>
  );
}

export function filterPaletteItems<
  T extends {
    label: string;
    hint: string;
    group: string;
    viewId?: string;
    chord?: string | null;
  },
>(items: T[], query: string): T[] {
  const q = query.trim().toLowerCase();
  if (!q) {
    return items;
  }
  return items
    .filter((item) => paletteItemMatches(item, q))
    .slice()
    .sort((left, right) => paletteMatchRank(left, q) - paletteMatchRank(right, q));
}

function paletteItemMatches(
  item: {
    label: string;
    hint: string;
    group: string;
    viewId?: string;
    chord?: string | null;
  },
  query: string,
): boolean {
  const compactQuery = query.replaceAll(" ", "");
  const chord = item.chord?.toLowerCase() ?? "";
  return (
    item.label.toLowerCase().includes(query) ||
    item.hint.toLowerCase().includes(query) ||
    item.group.toLowerCase().includes(query) ||
    (item.viewId?.toLowerCase().includes(query) ?? false) ||
    chord.includes(query) ||
    chord.replaceAll(" ", "").includes(compactQuery)
  );
}

function paletteMatchRank(
  item: {
    label: string;
    hint: string;
    group: string;
    viewId?: string;
    chord?: string | null;
  },
  query: string,
): number {
  if (item.label.toLowerCase().includes(query)) {
    return 0;
  }
  if (item.viewId?.toLowerCase().includes(query) || item.chord?.toLowerCase().includes(query)) {
    return 1;
  }
  if (item.group.toLowerCase().includes(query)) {
    return 2;
  }
  return 3;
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
