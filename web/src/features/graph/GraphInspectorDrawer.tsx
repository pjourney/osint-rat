import { useState } from "react";
import type { ApiClient } from "../../api/client";
import { provenanceBadge } from "../../api/client";
import type { Entity, Relationship } from "../../api/types";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import { entityDisplay, kindOf } from "../../lib/format";

type Props = {
  client: ApiClient;
  caseId: string;
  entity: Entity | null;
  relationship: Relationship | null;
  entities: Entity[];
  admiralty?: string | null;
  marking?: string | null;
  onClose: () => void;
  onSearchAround: (entityId: string) => void;
  onOpenObjectExplorer?: (entityId: string) => void;
  onOpenBiTemporal?: () => void;
  onOpenTimeline?: (entityId: string) => void;
};

function fieldValue(entity: Entity, key: string): string | null {
  if (Array.isArray(entity.fields)) {
    const match = entity.fields.find(([name]) => name === key);
    return match ? match[1] : null;
  }
  return entity.fields[key] ?? null;
}

export function GraphInspectorDrawer({
  client,
  caseId,
  entity,
  relationship,
  entities,
  admiralty,
  marking,
  onClose,
  onSearchAround,
  onOpenObjectExplorer,
  onOpenBiTemporal,
  onOpenTimeline,
}: Props) {
  const [targetId, setTargetId] = useState("");
  const [predicate, setPredicate] = useState("associated_with");
  const [confirmed, setConfirmed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState<string | null>(null);

  if (!entity && !relationship) {
    return null;
  }

  const submitLink = async () => {
    if (!entity || !targetId || !confirmed) {
      setStatus("Confirm the analyst link before writing.");
      return;
    }
    setBusy(true);
    setStatus(null);
    try {
      await client.createRelationship(caseId, {
        from_id: entity.id,
        to_id: targetId,
        predicate: predicate.trim() || "associated_with",
        provenance: "analyst",
        confidence: "medium",
      });
      setStatus("Analyst link recorded (ANL). Reload the case to refresh the canvas.");
      setConfirmed(false);
    } catch (err) {
      setStatus(err instanceof Error ? err.message : "Could not create analyst link");
    } finally {
      setBusy(false);
    }
  };

  return (
    <aside
      className="absolute bottom-3 left-3 z-10 w-[280px] rounded-[4px] border p-3 shadow-lg"
      style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      data-testid="graph-inspector-drawer"
    >
      <div className="flex items-center justify-between">
        <div className="text-[11px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
          Inspector
        </div>
        <button type="button" className="text-[11px]" onClick={onClose} data-testid="graph-inspector-close">
          Close
        </button>
      </div>
      {entity && (
        <div className="mt-2 space-y-1 text-[12px]">
          <div className="font-medium">{entityDisplay(entity)}</div>
          <div className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
            E-{entity.seq} · {kindOf(entity)}
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <ProvenanceBadge provenance={entity.provenance} />
            <span className="mono text-[10px]">{marking ?? fieldValue(entity, "marking") ?? "unmarked"}</span>
            <span className="mono text-[10px]">Admiralty {admiralty ?? "—"}</span>
          </div>
          <div className="flex flex-wrap gap-2 pt-1">
            <button
              type="button"
              className="text-[11px]"
              style={{ color: "var(--accent)" }}
              onClick={() => onOpenObjectExplorer?.(entity.id)}
              data-testid="graph-inspector-object"
            >
              Object Explorer
            </button>
            <button
              type="button"
              className="text-[11px]"
              style={{ color: "var(--accent)" }}
              onClick={() => onSearchAround(entity.id)}
              data-testid="graph-inspector-search-around"
            >
              Search Around
            </button>
            <button
              type="button"
              className="text-[11px]"
              style={{ color: "var(--accent)" }}
              onClick={() => onOpenBiTemporal?.()}
              data-testid="graph-inspector-bitemporal"
            >
              Bi-Temporal
            </button>
            <button
              type="button"
              className="text-[11px]"
              style={{ color: "var(--accent)" }}
              onClick={() => onOpenTimeline?.(entity.id)}
              data-testid="graph-inspector-timeline"
            >
              Timeline
            </button>
          </div>
          <div className="mt-2 border-t pt-2" style={{ borderColor: "var(--border)" }}>
            <div className="text-[10px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
              Add Analyst Link
            </div>
            <select
              className="mt-1 w-full rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
              style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
              value={targetId}
              onChange={(event) => setTargetId(event.target.value)}
              data-testid="graph-analyst-link-target"
            >
              <option value="">Target entity…</option>
              {entities
                .filter((item) => item.id !== entity.id)
                .map((item) => (
                  <option key={item.id} value={item.id}>
                    E-{item.seq} · {entityDisplay(item)}
                  </option>
                ))}
            </select>
            <input
              className="mt-1 w-full rounded-[3px] border bg-transparent px-2 py-1 text-[11px] mono"
              style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
              value={predicate}
              onChange={(event) => setPredicate(event.target.value)}
              data-testid="graph-analyst-link-predicate"
            />
            <label className="mt-1 flex items-center gap-1 text-[11px]">
              <input
                type="checkbox"
                checked={confirmed}
                onChange={(event) => setConfirmed(event.target.checked)}
                data-testid="graph-analyst-link-confirm"
              />
              Confirm ANL write
            </label>
            <button
              type="button"
              className="mt-1 w-full rounded-[3px] border px-2 py-1 text-[11px]"
              style={{ borderColor: "var(--accent)", background: "var(--accent-soft)" }}
              disabled={busy || !confirmed || !targetId}
              onClick={() => void submitLink()}
              data-testid="graph-analyst-link-submit"
            >
              {busy ? "Writing…" : "Add Analyst Link"}
            </button>
            {status && (
              <p className="mt-1 text-[10px]" style={{ color: "var(--text-muted)" }}>
                {status}
              </p>
            )}
          </div>
        </div>
      )}
      {relationship && !entity && (
        <div className="mt-2 space-y-1 text-[12px]" data-testid="graph-inspector-edge">
          <div className="mono">{relationship.kind}</div>
          <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
            {relationship.from_id} → {relationship.to_id}
          </div>
          <ProvenanceBadge provenance={relationship.provenance} />
          <div className="mono text-[10px]">{provenanceBadge(relationship.provenance)}</div>
        </div>
      )}
    </aside>
  );
}
