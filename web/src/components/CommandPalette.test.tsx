import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { AppView, GlobalSearchHit, InvestigationSummary } from "../api/types";
import { NAV_CHORDS } from "../lib/shortcuts";
import {
  CommandPalette,
  filterPaletteItems,
  listStudioPaletteEntries,
  resolveGlobalHitNavigation,
} from "./CommandPalette";
import { LEFT_RAIL_GROUPS, LEFT_RAIL_STUDIO_LABELS, groupedViewIds } from "./leftRailGroups";

describe("filterPaletteItems", () => {
  const items = [
    { label: "Open Workspace Overview", hint: "case KPIs", group: "Views" },
    { label: "Example Corp", hint: "01234567", group: "Cases" },
    { label: "example.com", hint: "E-1 · entity", group: "Search" },
  ];

  it("returns all items for empty query", () => {
    expect(filterPaletteItems(items, "")).toHaveLength(3);
  });

  it("filters by label and hint", () => {
    expect(filterPaletteItems(items, "example")).toEqual([items[1], items[2]]);
    expect(filterPaletteItems(items, "workspace")).toEqual([items[0]]);
  });

  it("finds collectors by plural query and ranks the studio above snapshot hints", () => {
    const views = [
      {
        label: "Open Snapshot Delta-Diffing Studio",
        hint: "passive collector runs",
        group: "Views",
      },
      {
        label: "Open Collector & Sidecar Registry Studio",
        hint: "collectors · passive catalog · dry-run manifests",
        group: "Views",
      },
    ];
    expect(filterPaletteItems(views, "collectors").map((item) => item.label)).toEqual([
      "Open Collector & Sidecar Registry Studio",
    ]);
    expect(filterPaletteItems(views, "collector").map((item) => item.label)).toEqual([
      "Open Collector & Sidecar Registry Studio",
      "Open Snapshot Delta-Diffing Studio",
    ]);
  });
});

describe("resolveGlobalHitNavigation", () => {
  const base: GlobalSearchHit = {
    investigation_id: "case-1",
    investigation_name: "Case One",
    investigation_marking: "tlp:green",
    record_kind: "entity",
    record_id: "entity-1",
    title: "example.com",
    snippet: "snippet",
    marking: "unmarked",
  };

  it("routes entities to ontology with selection", () => {
    expect(resolveGlobalHitNavigation(base)).toEqual({
      caseId: "case-1",
      view: "ontology",
      selectedEntityId: "entity-1",
    });
  });

  it("routes events to timeline", () => {
    expect(
      resolveGlobalHitNavigation({ ...base, record_kind: "event", record_id: "event-1" }),
    ).toEqual({
      caseId: "case-1",
      view: "timeline",
      selectedEntityId: null,
    });
  });

  it("routes findings and sources to dossier", () => {
    expect(
      resolveGlobalHitNavigation({ ...base, record_kind: "finding", record_id: "finding-1" }),
    ).toEqual({
      caseId: "case-1",
      view: "dossier",
      selectedEntityId: null,
    });
    expect(
      resolveGlobalHitNavigation({ ...base, record_kind: "source", record_id: "source-1" }),
    ).toEqual({
      caseId: "case-1",
      view: "dossier",
      selectedEntityId: null,
    });
  });
});

describe("CommandPalette live cross-case search", () => {
  const cases: InvestigationSummary[] = [
    {
      investigation: {
        id: "case-a",
        name: "Alpha Case",
        description: "",
        tags: [],
        marking: "tlp:green",
        created_at: "2024-01-01T00:00:00Z",
        updated_at: "2024-01-01T00:00:00Z",
      },
      page_count: 0,
      source_count: 0,
      finding_count: 0,
      entity_count: 0,
    },
  ];

  const hit: GlobalSearchHit = {
    investigation_id: "case-b",
    investigation_name: "Bravo Case",
    investigation_marking: "tlp:green",
    record_kind: "entity",
    record_id: "entity-99",
    title: "shared.example",
    snippet: "dns hit",
    marking: "tlp:green",
  };

  beforeEach(() => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("debounces fetch, aborts prior requests, renders case badges, and selects a hit", async () => {
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    const signals: AbortSignal[] = [];
    let resolveSecond: ((value: { hits: GlobalSearchHit[] }) => void) | null = null;
    const searchAll = vi.fn((_query: string, signal: AbortSignal) => {
      signals.push(signal);
      if (searchAll.mock.calls.length === 1) {
        return new Promise<{ hits: GlobalSearchHit[] }>((_resolve, reject) => {
          signal.addEventListener("abort", () => {
            reject(Object.assign(new Error("aborted"), { name: "AbortError" }));
          });
        });
      }
      return new Promise<{ hits: GlobalSearchHit[] }>((resolve, reject) => {
        resolveSecond = resolve;
        signal.addEventListener("abort", () => {
          reject(Object.assign(new Error("aborted"), { name: "AbortError" }));
        });
      });
    });
    const onSelectGlobalHit = vi.fn();
    const onSelectCase = vi.fn();

    render(
      <CommandPalette
        open
        onClose={() => undefined}
        cases={cases}
        onNavigate={() => undefined}
        onSelectCase={onSelectCase}
        searchAll={searchAll}
        onSelectGlobalHit={onSelectGlobalHit}
      />,
    );

    const input = screen.getByTestId("palette-input");
    await user.type(input, "s");
    expect(searchAll).not.toHaveBeenCalled();
    await user.type(input, "h");
    await act(async () => {
      vi.advanceTimersByTime(180);
    });
    await waitFor(() => expect(searchAll).toHaveBeenCalledTimes(1));
    expect(screen.getByTestId("palette-search-loading")).toBeInTheDocument();

    await user.type(input, "a");
    await act(async () => {
      vi.advanceTimersByTime(180);
    });
    await waitFor(() => expect(searchAll).toHaveBeenCalledTimes(2));
    expect(signals[0]?.aborted).toBe(true);
    expect(screen.getByTestId("palette-search-loading")).toBeInTheDocument();

    await act(async () => {
      resolveSecond?.({ hits: [hit] });
    });
    await waitFor(() => expect(screen.getByTestId("palette-global-hit-0")).toBeInTheDocument());
    expect(screen.getByText("Bravo Case")).toBeInTheDocument();
    expect(screen.getByText("shared.example")).toBeInTheDocument();
    expect(screen.getByText("entity")).toBeInTheDocument();

    await user.click(screen.getByTestId("palette-global-hit-0"));
    expect(onSelectGlobalHit).toHaveBeenCalledWith(hit);
    expect(onSelectCase).not.toHaveBeenCalled();
  });

  it("keeps local command navigation usable when search fails", async () => {
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    const searchAll = vi.fn(async () => {
      throw new Error("network down");
    });
    const onNavigate = vi.fn();

    render(
      <CommandPalette
        open
        onClose={() => undefined}
        cases={cases}
        onNavigate={onNavigate}
        onSelectCase={() => undefined}
        searchAll={searchAll}
        onSelectGlobalHit={() => undefined}
      />,
    );

    await user.type(screen.getByTestId("palette-input"), "workspace");
    await act(async () => {
      vi.advanceTimersByTime(180);
    });
    await waitFor(() => expect(searchAll).toHaveBeenCalled());
    await waitFor(() => expect(screen.getByText("Search unavailable")).toBeInTheDocument());
    await user.click(screen.getByText("Workspace"));
    expect(onNavigate).toHaveBeenCalledWith("workspace");
  });
});

const PALETTE_CASES: InvestigationSummary[] = [
  {
    investigation: {
      id: "case-a",
      name: "Alpha Case",
      description: "",
      tags: [],
      marking: "tlp:green",
      created_at: "2024-01-01T00:00:00Z",
      updated_at: "2024-01-01T00:00:00Z",
    },
    page_count: 0,
    source_count: 0,
    finding_count: 0,
    entity_count: 0,
  },
];

function renderStudioPalette() {
  const onNavigate = vi.fn();
  const onNavigateSplit = vi.fn();
  const onClose = vi.fn();
  render(
    <CommandPalette
      open
      onClose={onClose}
      cases={PALETTE_CASES}
      onNavigate={onNavigate}
      onNavigateSplit={onNavigateSplit}
      onSelectCase={() => undefined}
      searchAll={async () => ({ hits: [] })}
      onSelectGlobalHit={() => undefined}
    />,
  );
  return { onNavigate, onNavigateSplit, onClose };
}

function chordByView(): Map<AppView, string> {
  const chords = new Map<AppView, string>();
  for (const [key, view] of Object.entries(NAV_CHORDS)) {
    chords.set(view, `g ${key}`);
  }
  return chords;
}

describe("listStudioPaletteEntries", () => {
  it("indexes every left-rail studio with its domain label and canonical chord", () => {
    const entries = listStudioPaletteEntries();
    const expectedIds = groupedViewIds();
    const chords = chordByView();
    expect(entries).toHaveLength(44);
    expect(entries.map((entry) => entry.viewId)).toEqual(expectedIds);
    for (const group of LEFT_RAIL_GROUPS) {
      for (const viewId of group.viewIds) {
        const entry = entries.find((item) => item.viewId === viewId);
        expect(entry).toEqual({
          viewId,
          label: LEFT_RAIL_STUDIO_LABELS[viewId],
          domain: group.label,
          groupId: group.id,
          chord: chords.get(viewId) ?? null,
        });
      }
    }
    expect(entries.find((entry) => entry.viewId === "views")?.chord).toBe("g w");
    expect(entries.find((entry) => entry.viewId === "egoNetwork")?.chord).toBe("g ]");
    expect(entries.find((entry) => entry.viewId === "temporalAnomalies")?.chord).toBe("g ;");
    expect(entries.find((entry) => entry.viewId === "audit")?.chord).toBeNull();
  });
});

describe("filterPaletteItems studio matching", () => {
  it("matches studio label, domain group, view id, and chord text case-insensitively", () => {
    const items = listStudioPaletteEntries().map((entry) => ({
      label: entry.label,
      hint: entry.chord ?? entry.viewId,
      group: entry.domain,
      viewId: entry.viewId,
      chord: entry.chord,
    }));
    expect(filterPaletteItems(items, "SAVED VIEWS").map((item) => item.viewId)).toEqual(["views"]);
    expect(filterPaletteItems(items, "temporal & detection").map((item) => item.viewId)).toEqual([
      "timeline",
      "temporalReplay",
      "temporalAnomalies",
      "snapshots",
    ]);
    expect(filterPaletteItems(items, "egoNetwork").map((item) => item.viewId)).toEqual(["egoNetwork"]);
    expect(filterPaletteItems(items, "G ]").map((item) => item.viewId)).toEqual(["egoNetwork"]);
    expect(filterPaletteItems(items, "g ;").map((item) => item.viewId)).toEqual(["temporalAnomalies"]);
    expect(filterPaletteItems(items, "g w").map((item) => item.viewId)).toEqual(["views"]);
  });
});

describe("CommandPalette studio launch", () => {
  it("renders all 44 studios with domain badges, chord pills, and the footer legend", () => {
    renderStudioPalette();
    expect(screen.getAllByTestId(/^palette-studio-/)).toHaveLength(44);
    for (const viewId of groupedViewIds()) {
      expect(screen.getByTestId(`palette-studio-${viewId}`)).toBeInTheDocument();
    }
    expect(screen.getByTestId("palette-domain-command")).toHaveTextContent("Command");
    expect(screen.getByTestId("palette-domain-ontology")).toHaveTextContent("Ontology & Identity");
    expect(screen.getByTestId("palette-domain-graph")).toHaveTextContent("Graph & Spatial");
    expect(screen.getByTestId("palette-domain-temporal")).toHaveTextContent("Temporal & Detection");
    expect(screen.getByTestId("palette-domain-analysis")).toHaveTextContent("Analysis & Reporting");
    expect(screen.getByTestId("palette-domain-governance")).toHaveTextContent(
      "Governance & Collection",
    );
    expect(screen.getByTestId("palette-badge-views")).toHaveTextContent("Command");
    expect(screen.getByTestId("palette-chord-views")).toHaveTextContent("g w");
    expect(screen.getByTestId("palette-chord-egoNetwork")).toHaveTextContent("g ]");
    expect(screen.getByTestId("palette-chord-temporalAnomalies")).toHaveTextContent("g ;");
    expect(screen.queryByTestId("palette-chord-audit")).not.toBeInTheDocument();
    expect(screen.getByTestId("palette-footer")).toHaveTextContent("↑↓ navigate");
    expect(screen.getByTestId("palette-footer")).toHaveTextContent("↵ open");
    expect(screen.getByTestId("palette-footer")).toHaveTextContent("⇧↵ split view");
    expect(screen.getByTestId("palette-footer")).toHaveTextContent("esc close");
  });

  it("filters visible studios by domain name and chord text", async () => {
    const user = userEvent.setup();
    renderStudioPalette();
    await user.type(screen.getByTestId("palette-input"), "Temporal & Detection");
    expect(screen.getByTestId("palette-studio-timeline")).toBeInTheDocument();
    expect(screen.getByTestId("palette-studio-temporalReplay")).toBeInTheDocument();
    expect(screen.getByTestId("palette-studio-temporalAnomalies")).toBeInTheDocument();
    expect(screen.getByTestId("palette-studio-snapshots")).toBeInTheDocument();
    expect(screen.queryByTestId("palette-studio-workspace")).not.toBeInTheDocument();
    expect(screen.getAllByTestId(/^palette-studio-/)).toHaveLength(4);

    await user.clear(screen.getByTestId("palette-input"));
    await user.type(screen.getByTestId("palette-input"), "g ]");
    expect(screen.getByTestId("palette-studio-egoNetwork")).toBeInTheDocument();
    expect(screen.getAllByTestId(/^palette-studio-/)).toHaveLength(1);
  });

  it("opens the highlighted studio in the primary pane on Enter or row click", async () => {
    const user = userEvent.setup();
    const { onNavigate, onNavigateSplit, onClose } = renderStudioPalette();
    await user.type(screen.getByTestId("palette-input"), "Saved Views");
    await user.keyboard("{Enter}");
    expect(onNavigate).toHaveBeenCalledWith("views");
    expect(onNavigateSplit).not.toHaveBeenCalled();
    expect(onClose).toHaveBeenCalled();

    onNavigate.mockClear();
    onClose.mockClear();
    await user.click(screen.getByTestId("palette-studio-views"));
    expect(onNavigate).toHaveBeenCalledWith("views");
    expect(onNavigateSplit).not.toHaveBeenCalled();
  });

  it("opens the highlighted studio in Split View on Shift+Enter", async () => {
    const user = userEvent.setup();
    const { onNavigate, onNavigateSplit, onClose } = renderStudioPalette();
    await user.type(screen.getByTestId("palette-input"), "Ego Net");
    await user.keyboard("{Shift>}{Enter}{/Shift}");
    expect(onNavigateSplit).toHaveBeenCalledWith("egoNetwork");
    expect(onNavigate).not.toHaveBeenCalled();
    expect(onClose).toHaveBeenCalled();
  });

  it("opens Split View from the inline Split pill without changing the primary pane", async () => {
    const user = userEvent.setup();
    const { onNavigate, onNavigateSplit, onClose } = renderStudioPalette();
    await user.click(screen.getByTestId("palette-split-temporalAnomalies"));
    expect(onNavigateSplit).toHaveBeenCalledWith("temporalAnomalies");
    expect(onNavigate).not.toHaveBeenCalled();
    expect(onClose).toHaveBeenCalled();
  });
});
