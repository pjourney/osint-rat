import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { GraphExportPopover } from "./GraphExportPopover";
import * as graphExport from "./graphExport";

const nodes = [
  {
    id: "e1",
    label: "Alpha",
    kind: "domain",
    provenance: "COL" as const,
    marking: "tlp:green" as const,
    x: 10,
    y: 20,
  },
];

const edges = [
  {
    id: "r1",
    fromId: "e1",
    toId: "e1",
    kind: "mentions",
  },
];

describe("GraphExportPopover", () => {
  it("shows live preview and runs SVG / GraphML / copy actions", async () => {
    const user = userEvent.setup();
    const downloadSvg = vi.spyOn(graphExport, "downloadSvgPresentation").mockImplementation(() => undefined);
    const downloadGraphMl = vi.spyOn(graphExport, "downloadGraphMlSubgraph").mockImplementation(() => undefined);
    const copySvg = vi.spyOn(graphExport, "copySvgMarkup").mockResolvedValue(null);

    render(
      <GraphExportPopover
        caseName="Gotham Showcase"
        caseMarking="tlp:amber"
        lensCaption="As-Of: 2024-01-01"
        nodes={nodes}
        edges={edges}
        open
        onOpenChange={() => undefined}
      />,
    );

    expect(screen.getByTestId("graph-export-preview-nodes").textContent).toBe("1");
    expect(screen.getByTestId("graph-export-preview-edges").textContent).toBe("1");
    expect(screen.getByTestId("graph-export-preview-tlp").textContent).toBe("TLP:AMBER");
    expect(Number(screen.getByTestId("graph-export-preview-bytes").textContent)).toBeGreaterThan(100);

    await user.click(screen.getByTestId("graph-export-opt-banner"));
    await user.click(screen.getByTestId("graph-export-svg"));
    expect(downloadSvg).toHaveBeenCalled();
    await user.click(screen.getByTestId("graph-export-graphml"));
    expect(downloadGraphMl).toHaveBeenCalled();
    await user.click(screen.getByTestId("graph-export-copy"));
    expect(copySvg).toHaveBeenCalled();
    expect(screen.getByTestId("graph-export-status").textContent).toMatch(/copied|downloaded/i);

    downloadSvg.mockRestore();
    downloadGraphMl.mockRestore();
    copySvg.mockRestore();
  });

  it("toggles open via the toolbar button", async () => {
    const user = userEvent.setup();
    const onOpenChange = vi.fn();
    render(
      <GraphExportPopover
        caseName="Case"
        caseMarking="tlp:clear"
        lensCaption=""
        nodes={[]}
        edges={[]}
        open={false}
        onOpenChange={onOpenChange}
      />,
    );
    expect(screen.queryByTestId("graph-export-popover")).toBeNull();
    await user.click(screen.getByTestId("graph-export-toggle"));
    expect(onOpenChange).toHaveBeenCalledWith(true);
  });
});
