import { X } from "lucide-react";
import type { ReactNode } from "react";
import type {
  Entity,
  Finding,
  PropertyAssertion,
  SearchAroundView,
} from "../api/types";
import { entityDisplay, formatTimestamp, kindOf } from "../lib/format";
import { ProvenanceBadge } from "./ProvenanceBadge";
import { MarkingPill } from "./MarkingPill";
import { fieldMap } from "../api/client";

type Props = {
  open: boolean;
  entity: Entity | null;
  assertions: PropertyAssertion[];
  neighborhood: SearchAroundView | null;
  findings: Finding[];
  onClose: () => void;
  onSelectNeighbor: (entityId: string) => void;
  onSearchAround?: (entityId: string) => void;
  onSetPathSource?: (entityId: string) => void;
  onSetPathTarget?: (entityId: string) => void;
  onEgoDiff?: (entityId: string) => void;
};

export function InspectorDrawer({
  open,
  entity,
  assertions,
  neighborhood,
  findings,
  onClose,
  onSelectNeighbor,
  onSearchAround,
  onSetPathSource,
  onSetPathTarget,
  onEgoDiff,
}: Props) {
  if (!open || !entity) {
    return null;
  }
  const hasGraphActions =
    onSearchAround || onSetPathSource || onSetPathTarget || onEgoDiff;
  const fields = fieldMap(entity.fields);
  const marking = fields.marking ?? "unmarked";
  const neighbors = (neighborhood?.nodes ?? []).filter(
    (node) => node.id !== entity.id && node.hop > 0,
  );
  const linkedFindings = findings.filter((finding) =>
    finding.source_ids.some((sourceId) => entity.source_ids.includes(sourceId)),
  );

  return (
    <aside
      className="flex h-full flex-col border-l animate-drawer-in"
      style={{
        width: "var(--inspector-width)",
        background: "var(--bg-1)",
        borderColor: "var(--border)",
      }}
      data-testid="inspector-drawer"
    >
      <div className="flex items-start gap-2 border-b px-3 py-3" style={{ borderColor: "var(--border)" }}>
        <div className="min-w-0 flex-1">
          <div className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
            E-{entity.seq} · {kindOf(entity)}
          </div>
          <h2 className="truncate text-[14px] font-semibold">{entityDisplay(entity)}</h2>
          <div className="mono mt-0.5 truncate text-[11px]" style={{ color: "var(--text-muted)" }}>
            {entity.value}
          </div>
        </div>
        <button
          type="button"
          onClick={onClose}
          className="rounded-[3px] p-1"
          style={{ color: "var(--text-muted)" }}
          aria-label="Close inspector"
        >
          <X size={14} />
        </button>
      </div>

      <div className="flex flex-wrap items-center gap-2 border-b px-3 py-2" style={{ borderColor: "var(--border)" }}>
        <ProvenanceBadge provenance={entity.provenance} />
        <MarkingPill marking={marking} />
      </div>

      {hasGraphActions && (
        <div
          className="flex flex-wrap gap-1.5 border-b px-3 py-2"
          style={{ borderColor: "var(--border)" }}
          data-testid="inspector-graph-actions"
        >
          {onSearchAround && (
            <ActionChip
              label="Search Around"
              onClick={() => onSearchAround(entity.id)}
              testId="inspector-search-around"
            />
          )}
          {onSetPathSource && (
            <ActionChip
              label="Set Path Source"
              onClick={() => onSetPathSource(entity.id)}
              testId="inspector-path-source"
            />
          )}
          {onSetPathTarget && (
            <ActionChip
              label="Set Path Target"
              onClick={() => onSetPathTarget(entity.id)}
              testId="inspector-path-target"
            />
          )}
          {onEgoDiff && (
            <ActionChip
              label="Ego Diff"
              onClick={() => onEgoDiff(entity.id)}
              testId="inspector-ego-diff"
            />
          )}
        </div>
      )}

      <div className="scroll-thin flex-1 overflow-auto p-3">
        <Section title="Property Assertions">
          {assertions.length === 0 ? (
            <Empty>No assertions</Empty>
          ) : (
            <table className="w-full text-left text-[11px]">
              <thead>
                <tr style={{ color: "var(--text-faint)" }}>
                  <th className="pb-1 font-medium">Key</th>
                  <th className="pb-1 font-medium">Value</th>
                  <th className="pb-1 font-medium">Prov</th>
                </tr>
              </thead>
              <tbody>
                {assertions.map((assertion) => (
                  <tr key={assertion.id} className="border-t" style={{ borderColor: "var(--border)" }}>
                    <td className="mono py-1.5 pr-2 align-top">{assertion.key}</td>
                    <td className="py-1.5 pr-2 align-top break-all">{assertion.value}</td>
                    <td className="py-1.5 align-top">
                      <ProvenanceBadge provenance={assertion.provenance} />
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </Section>

        <Section title="1-Hop Search Around">
          {neighbors.length === 0 ? (
            <Empty>No neighbors</Empty>
          ) : (
            <ul className="space-y-1">
              {neighbors.map((node) => (
                <li key={node.id}>
                  <button
                    type="button"
                    className="flex w-full items-center gap-2 rounded-[3px] border px-2 py-1.5 text-left hover:border-[var(--border-strong)]"
                    style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                    onClick={() => onSelectNeighbor(node.id)}
                  >
                    <span className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                      {node.reference}
                    </span>
                    <span className="min-w-0 flex-1 truncate text-[11px]">{node.label || node.value}</span>
                    <ProvenanceBadge provenance={node.provenance} />
                  </button>
                </li>
              ))}
            </ul>
          )}
        </Section>

        <Section title="Linked Findings / Evidence">
          {linkedFindings.length === 0 ? (
            <Empty>No linked findings</Empty>
          ) : (
            <ul className="space-y-2">
              {linkedFindings.map((finding) => (
                <li
                  key={finding.id}
                  className="rounded-[3px] border px-2 py-2"
                  style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
                >
                  <div className="flex items-center gap-2">
                    <span className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
                      F-{finding.seq}
                    </span>
                    <ProvenanceBadge provenance={finding.provenance} />
                  </div>
                  <div className="mt-1 text-[12px]">{finding.title}</div>
                  <div className="mono mt-1 text-[10px]" style={{ color: "var(--text-faint)" }}>
                    {formatTimestamp(finding.created_at)}
                  </div>
                </li>
              ))}
            </ul>
          )}
        </Section>
      </div>
    </aside>
  );
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="mb-4">
      <h3
        className="mb-2 text-[10px] font-semibold uppercase tracking-[0.14em]"
        style={{ color: "var(--text-faint)" }}
      >
        {title}
      </h3>
      {children}
    </section>
  );
}

function Empty({ children }: { children: ReactNode }) {
  return (
    <div className="text-[11px]" style={{ color: "var(--text-faint)" }}>
      {children}
    </div>
  );
}

function ActionChip({
  label,
  onClick,
  testId,
}: {
  label: string;
  onClick: () => void;
  testId: string;
}) {
  return (
    <button
      type="button"
      className="rounded-[3px] border px-2 py-1 text-[10px]"
      style={{ borderColor: "var(--border)", background: "var(--bg-2)", color: "var(--text-muted)" }}
      onClick={onClick}
      data-testid={testId}
    >
      {label}
    </button>
  );
}
