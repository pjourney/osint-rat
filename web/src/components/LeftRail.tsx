import {
  Binary,
  BookOpenCheck,
  Boxes,
  FileSearch,
  GitBranch,
  Network,
  Scale,
  Shield,
} from "lucide-react";
import type { AppView } from "../api/types";

type NavItem = {
  id: AppView;
  label: string;
  icon: typeof Boxes;
  ready: boolean;
};

const ITEMS: NavItem[] = [
  { id: "workspace", label: "Workspace", icon: Boxes, ready: true },
  { id: "ontology", label: "Ontology", icon: Binary, ready: true },
  { id: "graph", label: "Graph", icon: Network, ready: false },
  { id: "ach", label: "ACH", icon: Scale, ready: false },
  { id: "oql", label: "OQL", icon: FileSearch, ready: false },
  { id: "intel", label: "Intel", icon: GitBranch, ready: false },
  { id: "audit", label: "Audit", icon: BookOpenCheck, ready: true },
  { id: "governance", label: "Governance", icon: Shield, ready: false },
];

type Props = {
  active: AppView;
  onSelect: (view: AppView) => void;
};

export function LeftRail({ active, onSelect }: Props) {
  return (
    <nav
      className="flex h-full flex-col border-r"
      style={{
        width: "var(--rail-width)",
        background: "var(--bg-1)",
        borderColor: "var(--border)",
      }}
      aria-label="Primary"
    >
      <div className="flex items-center gap-2 border-b px-3 py-3" style={{ borderColor: "var(--border)" }}>
        <div
          className="flex h-7 w-7 items-center justify-center rounded-[3px] text-[11px] font-bold tracking-tight"
          style={{ background: "var(--accent)", color: "#f4f8ff" }}
        >
          oi
        </div>
        <div className="min-w-0">
          <div className="truncate text-[12px] font-semibold tracking-wide">os-int</div>
          <div className="truncate text-[10px]" style={{ color: "var(--text-faint)" }}>
            Ontology Workbench
          </div>
        </div>
      </div>
      <ul className="flex flex-1 flex-col gap-0.5 p-2">
        {ITEMS.map((item) => {
          const Icon = item.icon;
          const isActive = active === item.id;
          return (
            <li key={item.id}>
              <button
                type="button"
                onClick={() => onSelect(item.id)}
                className="flex w-full items-center gap-2 rounded-[3px] px-2 py-1.5 text-left transition-colors"
                style={{
                  background: isActive ? "var(--accent-soft)" : "transparent",
                  color: isActive ? "var(--text)" : "var(--text-muted)",
                  boxShadow: isActive ? "inset 2px 0 0 var(--accent)" : "none",
                }}
                data-testid={`nav-${item.id}`}
              >
                <Icon size={14} strokeWidth={1.75} />
                <span className="flex-1 text-[12px]">{item.label}</span>
                {!item.ready && (
                  <span className="text-[9px] uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
                    soon
                  </span>
                )}
              </button>
            </li>
          );
        })}
      </ul>
    </nav>
  );
}
