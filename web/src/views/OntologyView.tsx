import { useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../api/client";
import type {
  CaseEvent,
  Entity,
  Finding,
  Relationship,
  SearchHit,
  Source,
} from "../api/types";
import { ProvenanceBadge } from "../components/ProvenanceBadge";
import { entityDisplay, entityTags, formatTimestamp, kindOf } from "../lib/format";
import { provenanceBadge } from "../api/client";

type Tab = "entities" | "relationships" | "sources" | "events";
type SortKey = "value" | "kind" | "provenance" | "rels";

type Props = {
  client: ApiClient;
  caseId: string;
  entities: Entity[];
  relationships: Relationship[];
  sources: Source[];
  findings: Finding[];
  events: CaseEvent[];
  selectedEntityId: string | null;
  onSelectEntity: (entityId: string | null) => void;
};

export function OntologyView({
  client,
  caseId,
  entities,
  relationships,
  sources,
  findings,
  events,
  selectedEntityId,
  onSelectEntity,
}: Props) {
  const [tab, setTab] = useState<Tab>("entities");
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<SearchHit[]>([]);
  const [kindFacet, setKindFacet] = useState<string>("all");
  const [provFacet, setProvFacet] = useState<string>("all");
  const [sortKey, setSortKey] = useState<SortKey>("value");
  const [sortAsc, setSortAsc] = useState(true);

  const relCount = useMemo(() => {
    const counts = new Map<string, number>();
    for (const rel of relationships) {
      counts.set(rel.from_id, (counts.get(rel.from_id) ?? 0) + 1);
      counts.set(rel.to_id, (counts.get(rel.to_id) ?? 0) + 1);
    }
    return counts;
  }, [relationships]);

  const entityById = useMemo(() => {
    const map = new Map<string, Entity>();
    for (const entity of entities) {
      map.set(entity.id, entity);
    }
    return map;
  }, [entities]);

  useEffect(() => {
    const q = query.trim();
    if (!q) {
      setHits([]);
      return;
    }
    const timer = window.setTimeout(() => {
      void client
        .search(caseId, q, { limit: 80 })
        .then((page) => setHits(page.hits))
        .catch(() => setHits([]));
    }, 180);
    return () => window.clearTimeout(timer);
  }, [caseId, client, query]);

  const hitEntityIds = useMemo(() => {
    if (!query.trim()) {
      return null;
    }
    return new Set(
      hits.filter((hit) => hit.kind === "entity").map((hit) => hit.item_id),
    );
  }, [hits, query]);

  const filteredEntities = useMemo(() => {
    let rows = entities;
    if (hitEntityIds) {
      rows = rows.filter((entity) => hitEntityIds.has(entity.id));
    }
    if (kindFacet !== "all") {
      rows = rows.filter((entity) => kindOf(entity) === kindFacet);
    }
    if (provFacet !== "all") {
      rows = rows.filter((entity) => provenanceBadge(entity.provenance) === provFacet);
    }
    const sorted = [...rows].sort((left, right) => {
      const leftRels = relCount.get(left.id) ?? 0;
      const rightRels = relCount.get(right.id) ?? 0;
      let cmp = 0;
      switch (sortKey) {
        case "kind":
          cmp = kindOf(left).localeCompare(kindOf(right));
          break;
        case "provenance":
          cmp = left.provenance.localeCompare(right.provenance);
          break;
        case "rels":
          cmp = leftRels - rightRels;
          break;
        case "value":
        default:
          cmp = entityDisplay(left).localeCompare(entityDisplay(right));
          break;
      }
      return sortAsc ? cmp : -cmp;
    });
    return sorted;
  }, [entities, hitEntityIds, kindFacet, provFacet, relCount, sortAsc, sortKey]);

  const kinds = useMemo(() => {
    const set = new Set(entities.map((entity) => kindOf(entity)));
    return ["all", ...[...set].sort()];
  }, [entities]);

  function toggleSort(key: SortKey) {
    if (sortKey === key) {
      setSortAsc((value) => !value);
      return;
    }
    setSortKey(key);
    setSortAsc(true);
  }

  return (
    <div className="flex h-full flex-col animate-fade-rise" data-testid="ontology-view">
      <div className="border-b px-4 py-3" style={{ borderColor: "var(--border)" }}>
        <div className="mb-2 text-[10px] uppercase tracking-[0.16em]" style={{ color: "var(--text-faint)" }}>
          Ontology Explorer
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <input
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder="FTS5 search entities, sources, findings…"
            className="min-w-[240px] flex-1 rounded-[3px] border bg-transparent px-3 py-1.5 text-[12px] outline-none"
            style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
            data-testid="ontology-search"
          />
          <Facet
            label="Kind"
            value={kindFacet}
            options={kinds}
            onChange={setKindFacet}
          />
          <Facet
            label="Prov"
            value={provFacet}
            options={["all", "COL", "EXT", "ANL", "AI"]}
            onChange={setProvFacet}
          />
        </div>
        <div className="mt-3 flex gap-1">
          {(
            [
              ["entities", "Entities"],
              ["relationships", "Relationships"],
              ["sources", "Sources & Findings"],
              ["events", "Events"],
            ] as const
          ).map(([id, label]) => (
            <button
              key={id}
              type="button"
              onClick={() => setTab(id)}
              className="rounded-[3px] px-2.5 py-1 text-[11px]"
              style={{
                background: tab === id ? "var(--accent-soft)" : "transparent",
                color: tab === id ? "var(--text)" : "var(--text-muted)",
                boxShadow: tab === id ? "inset 0 -1px 0 var(--accent)" : "none",
              }}
              data-testid={`ontology-tab-${id}`}
            >
              {label}
            </button>
          ))}
        </div>
      </div>

      <div className="scroll-thin min-h-0 flex-1 overflow-auto">
        {tab === "entities" && (
          <table className="w-full text-left text-[12px]" data-testid="entity-table">
            <thead className="sticky top-0" style={{ background: "var(--bg-1)" }}>
              <tr style={{ color: "var(--text-faint)" }}>
                <SortTh label="Kind" active={sortKey === "kind"} onClick={() => toggleSort("kind")} />
                <SortTh label="Canonical Value" active={sortKey === "value"} onClick={() => toggleSort("value")} />
                <SortTh label="Prov" active={sortKey === "provenance"} onClick={() => toggleSort("provenance")} />
                <th className="px-3 py-2 font-medium">Grade</th>
                <th className="px-3 py-2 font-medium">Confidence</th>
                <th className="px-3 py-2 font-medium">Tags</th>
                <SortTh label="Rels" active={sortKey === "rels"} onClick={() => toggleSort("rels")} />
              </tr>
            </thead>
            <tbody>
              {filteredEntities.map((entity) => {
                const selected = entity.id === selectedEntityId;
                const tags = entityTags(entity);
                return (
                  <tr
                    key={entity.id}
                    className="cursor-pointer border-t"
                    style={{
                      borderColor: "var(--border)",
                      background: selected ? "var(--accent-soft)" : "transparent",
                    }}
                    onClick={() => onSelectEntity(entity.id)}
                    data-testid={`entity-row-${entity.seq}`}
                  >
                    <td className="mono px-3 py-2 text-[11px]" style={{ color: "var(--text-muted)" }}>
                      {kindOf(entity)}
                    </td>
                    <td className="px-3 py-2">
                      <div className="font-medium">{entityDisplay(entity)}</div>
                      <div className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                        E-{entity.seq} · {entity.value}
                      </div>
                    </td>
                    <td className="px-3 py-2">
                      <ProvenanceBadge provenance={entity.provenance} />
                    </td>
                    <td className="mono px-3 py-2 text-[11px]" style={{ color: "var(--text-faint)" }}>
                      —
                    </td>
                    <td className="mono px-3 py-2 text-[11px]" style={{ color: "var(--text-muted)" }}>
                      —
                    </td>
                    <td className="px-3 py-2 text-[11px]" style={{ color: "var(--text-muted)" }}>
                      {tags.length === 0 ? "—" : tags.join(", ")}
                    </td>
                    <td className="mono px-3 py-2 text-[11px]">{relCount.get(entity.id) ?? 0}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        )}

        {tab === "relationships" && (
          <table className="w-full text-left text-[12px]" data-testid="relationship-table">
            <thead className="sticky top-0" style={{ background: "var(--bg-1)" }}>
              <tr style={{ color: "var(--text-faint)" }}>
                <th className="px-3 py-2 font-medium">From</th>
                <th className="px-3 py-2 font-medium">Kind</th>
                <th className="px-3 py-2 font-medium">To</th>
                <th className="px-3 py-2 font-medium">Prov</th>
                <th className="px-3 py-2 font-medium">Valid</th>
              </tr>
            </thead>
            <tbody>
              {relationships.map((rel) => {
                const from = entityById.get(rel.from_id);
                const to = entityById.get(rel.to_id);
                return (
                  <tr key={rel.id} className="border-t" style={{ borderColor: "var(--border)" }}>
                    <td className="px-3 py-2">
                      <button
                        type="button"
                        className="text-left hover:underline"
                        onClick={() => onSelectEntity(rel.from_id)}
                      >
                        {from ? entityDisplay(from) : rel.from_id.slice(0, 8)}
                      </button>
                    </td>
                    <td className="mono px-3 py-2 text-[11px]">{rel.kind}</td>
                    <td className="px-3 py-2">
                      <button
                        type="button"
                        className="text-left hover:underline"
                        onClick={() => onSelectEntity(rel.to_id)}
                      >
                        {to ? entityDisplay(to) : rel.to_id.slice(0, 8)}
                      </button>
                    </td>
                    <td className="px-3 py-2">
                      <ProvenanceBadge provenance={rel.provenance} />
                    </td>
                    <td className="mono px-3 py-2 text-[10px]" style={{ color: "var(--text-faint)" }}>
                      {formatTimestamp(rel.valid_from)} → {formatTimestamp(rel.valid_to)}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        )}

        {tab === "sources" && (
          <div className="grid gap-4 p-4 lg:grid-cols-2">
            <div>
              <h3 className="mb-2 text-[10px] uppercase tracking-[0.14em]" style={{ color: "var(--text-faint)" }}>
                Sources
              </h3>
              <ul className="space-y-1">
                {sources.map((source) => (
                  <li
                    key={source.id}
                    className="rounded-[3px] border px-3 py-2"
                    style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
                  >
                    <div className="flex items-center gap-2">
                      <span className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                        S-{source.seq}
                      </span>
                      <ProvenanceBadge provenance={source.provenance} />
                      {source.admiralty && (
                        <span className="mono text-[10px]" style={{ color: "var(--text-muted)" }}>
                          {source.admiralty}
                        </span>
                      )}
                    </div>
                    <div className="mt-1 text-[12px]">{source.title}</div>
                  </li>
                ))}
              </ul>
            </div>
            <div>
              <h3 className="mb-2 text-[10px] uppercase tracking-[0.14em]" style={{ color: "var(--text-faint)" }}>
                Findings
              </h3>
              <ul className="space-y-1">
                {findings.map((finding) => (
                  <li
                    key={finding.id}
                    className="rounded-[3px] border px-3 py-2"
                    style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
                  >
                    <div className="flex items-center gap-2">
                      <span className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                        F-{finding.seq}
                      </span>
                      <ProvenanceBadge provenance={finding.provenance} />
                      <span className="mono text-[10px]" style={{ color: "var(--text-muted)" }}>
                        {finding.confidence}
                      </span>
                    </div>
                    <div className="mt-1 text-[12px]">{finding.title}</div>
                  </li>
                ))}
              </ul>
            </div>
          </div>
        )}

        {tab === "events" && (
          <table className="w-full text-left text-[12px]">
            <thead className="sticky top-0" style={{ background: "var(--bg-1)" }}>
              <tr style={{ color: "var(--text-faint)" }}>
                <th className="px-3 py-2 font-medium">Ref</th>
                <th className="px-3 py-2 font-medium">Title</th>
                <th className="px-3 py-2 font-medium">Prov</th>
                <th className="px-3 py-2 font-medium">When</th>
              </tr>
            </thead>
            <tbody>
              {events.map((event) => (
                <tr key={event.id} className="border-t" style={{ borderColor: "var(--border)" }}>
                  <td className="mono px-3 py-2 text-[11px]">C-{event.seq}</td>
                  <td className="px-3 py-2">{event.title}</td>
                  <td className="px-3 py-2">
                    <ProvenanceBadge provenance={event.provenance} />
                  </td>
                  <td className="mono px-3 py-2 text-[10px]" style={{ color: "var(--text-faint)" }}>
                    {formatTimestamp(event.started_at ?? event.created_at)}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>
    </div>
  );
}

function Facet({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: string;
  options: string[];
  onChange: (value: string) => void;
}) {
  return (
    <label className="inline-flex items-center gap-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
      <span>{label}</span>
      <select
        value={value}
        onChange={(event) => onChange(event.target.value)}
        className="rounded-[3px] border bg-transparent px-2 py-1 outline-none"
        style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
      >
        {options.map((option) => (
          <option key={option} value={option}>
            {option}
          </option>
        ))}
      </select>
    </label>
  );
}

function SortTh({
  label,
  active,
  onClick,
}: {
  label: string;
  active: boolean;
  onClick: () => void;
}) {
  return (
    <th className="px-3 py-2 font-medium">
      <button
        type="button"
        onClick={onClick}
        className="inline-flex items-center gap-1"
        style={{ color: active ? "var(--text)" : "inherit" }}
      >
        {label}
        {active ? " ▾" : ""}
      </button>
    </th>
  );
}
