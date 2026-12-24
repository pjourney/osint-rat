import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { GlobalSearchHit, InvestigationSummary } from "../api/types";
import {
  CommandPalette,
  filterPaletteItems,
  resolveGlobalHitNavigation,
} from "./CommandPalette";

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
    await user.click(screen.getByText("Open Workspace Overview"));
    expect(onNavigate).toHaveBeenCalledWith("workspace");
  });
});
