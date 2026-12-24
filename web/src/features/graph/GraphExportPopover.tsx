/** Presentation export popover for Graph & Triad toolbars. */

import { useMemo, useState } from "react";
import { Download } from "lucide-react";
import {
  copySvgMarkup,
  defaultPresentationOptions,
  downloadGraphMlSubgraph,
  downloadPngFromSvg,
  downloadSvgPresentation,
  renderGraphPresentationSvg,
  renderGraphSubgraphGraphMl,
  summarizePresentation,
  type PresentationEdge,
  type PresentationNode,
  type PresentationOptions,
} from "./graphExport";
import type { Marking } from "../../api/types";

type Props = {
  caseName: string;
  caseMarking: Marking;
  lensCaption: string;
  nodes: PresentationNode[];
  edges: PresentationEdge[];
  open: boolean;
  onOpenChange: (open: boolean) => void;
};

export function GraphExportPopover({
  caseName,
  caseMarking,
  lensCaption,
  nodes,
  edges,
  open,
  onOpenChange,
}: Props) {
  const [options, setOptions] = useState<PresentationOptions>(defaultPresentationOptions);
  const [status, setStatus] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const input = useMemo(
    () => ({
      caseName,
      caseMarking,
      lensCaption,
      nodes,
      edges,
      options,
    }),
    [caseMarking, caseName, edges, lensCaption, nodes, options],
  );

  const preview = useMemo(() => summarizePresentation(input), [input]);
  const svg = useMemo(() => renderGraphPresentationSvg(input), [input]);
  const graphml = useMemo(
    () => renderGraphSubgraphGraphMl({ nodes, edges }),
    [edges, nodes],
  );

  const toggle = (key: keyof PresentationOptions) => {
    setOptions((current) => ({ ...current, [key]: !current[key] }));
    setStatus(null);
  };

  const runExport = async (action: "svg" | "png" | "graphml" | "copy") => {
    setBusy(true);
    setStatus(null);
    try {
      if (action === "svg") {
        downloadSvgPresentation(svg, caseName);
        setStatus("SVG downloaded.");
        return;
      }
      if (action === "graphml") {
        downloadGraphMlSubgraph(graphml, caseName);
        setStatus("GraphML downloaded.");
        return;
      }
      if (action === "copy") {
        const error = await copySvgMarkup(svg);
        setStatus(error ?? "SVG markup copied.");
        return;
      }
      const widthMatch = /width="([0-9.]+)"/.exec(svg);
      const heightMatch = /height="([0-9.]+)"/.exec(svg);
      const width = widthMatch ? Number(widthMatch[1]) : 960;
      const height = heightMatch ? Number(heightMatch[1]) : 640;
      const error = await downloadPngFromSvg(svg, caseName, width, height);
      setStatus(error ?? "PNG downloaded.");
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="relative" data-testid="graph-export-popover-root">
      <button
        type="button"
        className="inline-flex items-center gap-1 rounded-[3px] border px-2 py-1 text-[11px]"
        style={{
          borderColor: open ? "var(--accent)" : "var(--border)",
          background: open ? "var(--accent-soft)" : "var(--bg-2)",
          color: open ? "var(--text)" : "var(--text-muted)",
        }}
        onClick={() => onOpenChange(!open)}
        aria-expanded={open}
        data-testid="graph-export-toggle"
      >
        <Download size={13} />
        Export
      </button>
      {open && (
        <div
          className="absolute right-0 z-30 mt-1 w-[320px] rounded-[3px] border p-3 shadow-lg"
          style={{
            borderColor: "var(--border-strong)",
            background: "var(--bg-1)",
            color: "var(--text)",
          }}
          data-testid="graph-export-popover"
          role="dialog"
          aria-label="Export presentation"
        >
          <div className="text-[12px] font-semibold">Presentation Export</div>
          <p className="mt-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
            Deterministic SVG / PNG / GraphML of the visible subgraph. Passive only.
          </p>
          <div className="mt-3 space-y-1.5 text-[11px]" data-testid="graph-export-options">
            <ToggleRow
              label="Include TLP Classification Banner"
              checked={options.includeTlpBanner}
              onChange={() => toggle("includeTlpBanner")}
              testId="graph-export-opt-banner"
            />
            <ToggleRow
              label="Include Legend"
              checked={options.includeLegend}
              onChange={() => toggle("includeLegend")}
              testId="graph-export-opt-legend"
            />
            <ToggleRow
              label="Include Lens Caption"
              checked={options.includeLensCaption}
              onChange={() => toggle("includeLensCaption")}
              testId="graph-export-opt-caption"
            />
          </div>
          <dl
            className="mt-3 grid grid-cols-2 gap-x-2 gap-y-1 rounded-[3px] border p-2 text-[11px] mono"
            style={{ borderColor: "var(--border)", background: "var(--bg-0)", color: "var(--text-muted)" }}
            data-testid="graph-export-preview"
          >
            <dt>Visible nodes</dt>
            <dd data-testid="graph-export-preview-nodes">{preview.nodeCount}</dd>
            <dt>Visible edges</dt>
            <dd data-testid="graph-export-preview-edges">{preview.edgeCount}</dd>
            <dt>TLP banner</dt>
            <dd data-testid="graph-export-preview-tlp">{preview.tlpBannerText}</dd>
            <dt>Est. SVG bytes</dt>
            <dd data-testid="graph-export-preview-bytes">{preview.estimatedSvgBytes}</dd>
          </dl>
          <div className="mt-3 grid grid-cols-2 gap-1.5">
            <ActionButton
              label="Export SVG"
              disabled={busy}
              onClick={() => void runExport("svg")}
              testId="graph-export-svg"
            />
            <ActionButton
              label="Export PNG"
              disabled={busy}
              onClick={() => void runExport("png")}
              testId="graph-export-png"
            />
            <ActionButton
              label="Export GraphML"
              disabled={busy}
              onClick={() => void runExport("graphml")}
              testId="graph-export-graphml"
            />
            <ActionButton
              label="Copy SVG Markup"
              disabled={busy}
              onClick={() => void runExport("copy")}
              testId="graph-export-copy"
            />
          </div>
          {status && (
            <div
              className="mt-2 text-[11px]"
              style={{ color: status.toLowerCase().includes("unavailable") || status.toLowerCase().includes("failed") ? "var(--danger)" : "var(--text-muted)" }}
              data-testid="graph-export-status"
            >
              {status}
            </div>
          )}
        </div>
      )}
    </div>
  );
}

function ToggleRow({
  label,
  checked,
  onChange,
  testId,
}: {
  label: string;
  checked: boolean;
  onChange: () => void;
  testId: string;
}) {
  return (
    <label className="flex items-center gap-2" data-testid={testId}>
      <input type="checkbox" checked={checked} onChange={onChange} />
      <span>{label}</span>
    </label>
  );
}

function ActionButton({
  label,
  disabled,
  onClick,
  testId,
}: {
  label: string;
  disabled: boolean;
  onClick: () => void;
  testId: string;
}) {
  return (
    <button
      type="button"
      className="rounded-[3px] border px-2 py-1.5 text-[11px]"
      style={{ borderColor: "var(--border)", background: "var(--bg-2)", color: "var(--text)" }}
      disabled={disabled}
      onClick={onClick}
      data-testid={testId}
    >
      {label}
    </button>
  );
}
