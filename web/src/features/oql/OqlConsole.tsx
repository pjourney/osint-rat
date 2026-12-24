import { useCallback, useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import type { Entity, Marking, OqlMatch, SavedView } from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import { formatTimestamp } from "../../lib/format";
import { OQL_EXAMPLES } from "./examples";

type Props = {
  client: ApiClient;
  caseId: string;
  entities: Entity[];
  onSelectEntity: (entityId: string) => void;
  onOpenInGraph?: (entityId: string) => void;
};

type SortKey = "label" | "kind" | "degree" | "created_at";

export function OqlConsole({
  client,
  caseId,
  entities,
  onSelectEntity,
  onOpenInGraph,
}: Props) {
  const [query, setQuery] = useState("kind = domain LIMIT 25");
  const [matches, setMatches] = useState<OqlMatch[]>([]);
  const [views, setViews] = useState<SavedView[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [viewName, setViewName] = useState("");
  const [sortKey, setSortKey] = useState<SortKey>("degree");
  const [sortAsc, setSortAsc] = useState(false);

  const entityById = useMemo(() => {
    const map = new Map<string, Entity>();
    for (const entity of entities) {
      map.set(entity.id, entity);
    }
    return map;
  }, [entities]);

  const loadViews = useCallback(async () => {
    try {
      const page = await client.listViews(caseId);
      setViews(page.views);
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to load saved views");
    }
  }, [caseId, client]);

  useEffect(() => {
    void loadViews();
  }, [loadViews]);

  const runQuery = useCallback(
    async (expression: string) => {
      setBusy(true);
      setError(null);
      try {
        const result = await client.evaluateOql(caseId, { query: expression });
        setMatches(result.matches);
        setQuery(expression);
      } catch (err) {
        setMatches([]);
        setError(err instanceof Error ? err.message : "OQL evaluation failed");
      } finally {
        setBusy(false);
      }
    },
    [caseId, client],
  );

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && event.key === "Enter") {
        const target = event.target as HTMLElement | null;
        if (target?.closest?.("[data-testid='oql-console']")) {
          event.preventDefault();
          void runQuery(query);
        }
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [query, runQuery]);

  const sortedMatches = useMemo(() => {
    const copy = [...matches];
    copy.sort((left, right) => {
      let cmp = 0;
      if (sortKey === "degree") {
        cmp = left.degree - right.degree;
      } else if (sortKey === "created_at") {
        cmp = left.created_at.localeCompare(right.created_at);
      } else if (sortKey === "kind") {
        cmp = left.kind.localeCompare(right.kind);
      } else {
        const leftLabel = left.label || left.value;
        const rightLabel = right.label || right.value;
        cmp = leftLabel.localeCompare(rightLabel);
      }
      return sortAsc ? cmp : -cmp;
    });
    return copy;
  }, [matches, sortAsc, sortKey]);

  const onSort = (key: SortKey) => {
    if (sortKey === key) {
      setSortAsc((value) => !value);
      return;
    }
    setSortKey(key);
    setSortAsc(key === "label" || key === "kind");
  };

  const onSaveView = async () => {
    if (!viewName.trim()) {
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await client.saveView(caseId, {
        name: viewName.trim(),
        query,
      });
      setViewName("");
      await loadViews();
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to save view");
    } finally {
      setBusy(false);
    }
  };

  const onRunView = async (name: string) => {
    setBusy(true);
    setError(null);
    try {
      const result = await client.runView(caseId, name);
      setQuery(result.view.query);
      setMatches(result.matches);
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to run view");
    } finally {
      setBusy(false);
    }
  };

  const onDeleteView = async (name: string) => {
    setBusy(true);
    setError(null);
    try {
      await client.deleteView(caseId, name);
      await loadViews();
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to delete view");
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="flex h-full min-h-0 animate-fade-rise" data-testid="oql-console">
      <aside
        className="flex w-[240px] shrink-0 flex-col border-r"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
        data-testid="oql-saved-views"
      >
        <div className="border-b px-3 py-3" style={{ borderColor: "var(--border)" }}>
          <div className="text-[10px] uppercase tracking-[0.14em]" style={{ color: "var(--text-faint)" }}>
            Saved Views
          </div>
          <div className="mt-2 flex gap-1">
            <input
              value={viewName}
              onChange={(event) => setViewName(event.target.value)}
              placeholder="Name"
              className="min-w-0 flex-1 rounded-[3px] border bg-transparent px-2 py-1 text-[11px] outline-none"
              style={{ borderColor: "var(--border)" }}
              data-testid="oql-view-name"
            />
            <button
              type="button"
              className="rounded-[3px] px-2 py-1 text-[10px] font-medium"
              style={{ background: "var(--accent)", color: "#f4f8ff" }}
              onClick={() => void onSaveView()}
              disabled={busy || !viewName.trim()}
              data-testid="oql-save-view"
            >
              Save
            </button>
          </div>
        </div>
        <ul className="min-h-0 flex-1 overflow-auto scroll-thin p-2">
          {views.length === 0 && (
            <li className="px-1 py-3 text-[11px]" style={{ color: "var(--text-faint)" }}>
              No saved views yet.
            </li>
          )}
          {views.map((view) => (
            <li
              key={view.id}
              className="mb-1 rounded-[3px] border px-2 py-2"
              style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
              data-testid={`oql-view-${view.name}`}
            >
              <div className="truncate text-[12px] font-medium">{view.name}</div>
              <div className="mono mt-1 truncate text-[10px]" style={{ color: "var(--text-muted)" }}>
                {view.query}
              </div>
              {view.default_max_marking ? (
                <div className="mt-1">
                  <MarkingPill marking={view.default_max_marking as Marking} />
                </div>
              ) : null}
              <div className="mt-2 flex gap-1">
                <button
                  type="button"
                  className="rounded-[2px] border px-2 py-0.5 text-[10px]"
                  style={{ borderColor: "var(--border)" }}
                  onClick={() => void onRunView(view.name)}
                  data-testid={`oql-run-view-${view.name}`}
                >
                  Run
                </button>
                <button
                  type="button"
                  className="rounded-[2px] border px-2 py-0.5 text-[10px]"
                  style={{ borderColor: "var(--border)", color: "var(--danger)" }}
                  onClick={() => void onDeleteView(view.name)}
                  data-testid={`oql-delete-view-${view.name}`}
                >
                  Delete
                </button>
              </div>
            </li>
          ))}
        </ul>
      </aside>

      <div className="flex min-w-0 flex-1 flex-col">
        <header className="border-b px-4 py-3" style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}>
          <div className="text-[10px] uppercase tracking-[0.14em]" style={{ color: "var(--text-faint)" }}>
            Ontology Query Language
          </div>
          <h1 className="text-[15px] font-semibold tracking-tight">OQL Console</h1>
          <p className="mt-0.5 text-[11px]" style={{ color: "var(--text-muted)" }}>
            Cmd/Ctrl+Enter executes. Results stay marking-aware; click a row to inspect the entity.
          </p>
        </header>

        <div className="border-b px-4 py-3" style={{ borderColor: "var(--border)" }}>
          <textarea
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            rows={3}
            spellCheck={false}
            className="mono w-full rounded-[3px] border bg-transparent px-3 py-2 text-[12px] outline-none"
            style={{ borderColor: "var(--border-strong)", background: "var(--bg-2)" }}
            data-testid="oql-editor"
          />
          <div className="mt-2 flex flex-wrap items-center gap-2">
            <button
              type="button"
              className="rounded-[3px] px-3 py-1.5 text-[11px] font-medium"
              style={{ background: "var(--accent)", color: "#f4f8ff" }}
              onClick={() => void runQuery(query)}
              disabled={busy}
              data-testid="oql-run"
            >
              Run query
            </button>
            <span className="text-[10px]" style={{ color: "var(--text-faint)" }}>
              ⌘/Ctrl+Enter
            </span>
          </div>
          <div className="mt-2 flex flex-wrap gap-1.5" data-testid="oql-examples">
            {OQL_EXAMPLES.map((example) => (
              <button
                key={example.label}
                type="button"
                className="rounded-[2px] border px-2 py-0.5 text-[10px]"
                style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
                onClick={() => void runQuery(example.query)}
                data-testid={`oql-example-${example.label}`}
              >
                {example.label}
              </button>
            ))}
          </div>
          {error && (
            <div
              className="mt-2 rounded-[3px] border px-2 py-1.5 text-[11px]"
              style={{
                borderColor: "rgba(205, 66, 70, 0.45)",
                color: "var(--danger)",
                background: "rgba(205, 66, 70, 0.08)",
              }}
              data-testid="oql-error"
            >
              {error}
            </div>
          )}
        </div>

        <div className="min-h-0 flex-1 overflow-auto scroll-thin">
          <table className="w-full border-collapse text-left" data-testid="oql-results">
            <thead>
              <tr>
                {(
                  [
                    ["label", "Entity"],
                    ["kind", "Kind"],
                    ["degree", "Degree"],
                    ["created_at", "Created"],
                  ] as Array<[SortKey, string]>
                ).map(([key, label]) => (
                  <th
                    key={key}
                    className="sticky top-0 border-b px-3 py-2 text-[10px] uppercase tracking-wider"
                    style={{
                      borderColor: "var(--border)",
                      background: "var(--bg-1)",
                      color: "var(--text-faint)",
                    }}
                  >
                    <button type="button" onClick={() => onSort(key)} data-testid={`oql-sort-${key}`}>
                      {label}
                      {sortKey === key ? (sortAsc ? " ↑" : " ↓") : ""}
                    </button>
                  </th>
                ))}
                <th
                  className="sticky top-0 border-b px-3 py-2 text-[10px] uppercase tracking-wider"
                  style={{
                    borderColor: "var(--border)",
                    background: "var(--bg-1)",
                    color: "var(--text-faint)",
                  }}
                >
                  Provenance
                </th>
              </tr>
            </thead>
            <tbody>
              {sortedMatches.length === 0 && (
                <tr>
                  <td colSpan={5} className="px-3 py-8 text-center text-[12px]" style={{ color: "var(--text-muted)" }}>
                    {busy ? "Running…" : "No matches. Run a query or saved view."}
                  </td>
                </tr>
              )}
              {sortedMatches.map((match) => {
                const entity = entityById.get(match.entity_id);
                const marking = entity
                  ? ((Array.isArray(entity.fields)
                      ? Object.fromEntries(entity.fields)
                      : entity.fields) as Record<string, string>).marking
                  : undefined;
                return (
                  <tr
                    key={match.entity_id}
                    className="border-b"
                    style={{ borderColor: "var(--border)" }}
                    data-testid={`oql-match-${match.entity_id}`}
                  >
                    <td className="px-3 py-2">
                      <button
                        type="button"
                        className="text-left text-[12px] font-medium hover:underline"
                        onClick={() => onSelectEntity(match.entity_id)}
                      >
                        {match.label || match.value}
                      </button>
                      <div className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                        {match.value}
                      </div>
                      {onOpenInGraph && (
                        <button
                          type="button"
                          className="mt-1 text-[10px]"
                          style={{ color: "var(--accent)" }}
                          onClick={() => onOpenInGraph(match.entity_id)}
                        >
                          Open in Graph
                        </button>
                      )}
                    </td>
                    <td className="mono px-3 py-2 text-[11px]">{match.kind}</td>
                    <td className="mono px-3 py-2 text-[11px]">{match.degree}</td>
                    <td className="mono px-3 py-2 text-[11px]">{formatTimestamp(match.created_at)}</td>
                    <td className="px-3 py-2">
                      <div className="flex flex-wrap items-center gap-1.5">
                        {entity && <ProvenanceBadge provenance={entity.provenance} />}
                        {marking && <MarkingPill marking={marking as Marking} />}
                      </div>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      </div>
    </div>
  );
}
