import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { LeftRail } from "./LeftRail";
import { groupedViewIds } from "./leftRailGroups";

describe("LeftRail", () => {
  it("shows the Bastion brand mark and Ontology Workbench subtitle", () => {
    render(<LeftRail active="workspace" onSelect={() => undefined} />);
    expect(screen.getByText("Bastion")).toBeInTheDocument();
    expect(screen.getByText("Ontology Workbench")).toBeInTheDocument();
    expect(screen.getByTestId("brand-mark")).toBeInTheDocument();
    expect(screen.queryByText("os-int")).not.toBeInTheDocument();
  });

  it("renders six domain groups with every studio", () => {
    render(<LeftRail active="workspace" onSelect={() => undefined} />);
    expect(screen.getByTestId("rail-group-command")).toBeInTheDocument();
    expect(screen.getByTestId("rail-group-ontology")).toBeInTheDocument();
    expect(screen.getByTestId("rail-group-graph")).toBeInTheDocument();
    expect(screen.getByTestId("rail-group-temporal")).toBeInTheDocument();
    expect(screen.getByTestId("rail-group-analysis")).toBeInTheDocument();
    expect(screen.getByTestId("rail-group-governance")).toBeInTheDocument();
    expect(screen.getByText("Command")).toBeInTheDocument();
    expect(screen.getByText("Ontology & Identity")).toBeInTheDocument();
    expect(screen.getByText("Graph & Spatial")).toBeInTheDocument();
    expect(screen.getByText("Temporal & Detection")).toBeInTheDocument();
    expect(screen.getByText("Analysis & Reporting")).toBeInTheDocument();
    expect(screen.getByText("Governance & Collection")).toBeInTheDocument();
    expect(screen.getByTestId("rail-group-count-command")).toHaveTextContent("5");
    expect(screen.getByTestId("rail-group-count-governance")).toHaveTextContent("13");
    for (const viewId of groupedViewIds()) {
      expect(screen.getByTestId(`nav-${viewId}`)).toBeInTheDocument();
    }
  });

  it("marks the active studio with aria-current and keeps the proposal badge", () => {
    render(
      <LeftRail active="proposals" onSelect={() => undefined} pendingProposalCount={4} />,
    );
    expect(screen.getByTestId("nav-proposals")).toHaveAttribute("aria-current", "page");
    expect(screen.getByTestId("nav-workspace")).not.toHaveAttribute("aria-current");
    expect(screen.getByTestId("rail-proposal-badge")).toHaveTextContent("4");
  });

  it("selects a studio when its rail button is clicked", async () => {
    const user = userEvent.setup();
    const onSelect = vi.fn();
    render(<LeftRail active="workspace" onSelect={onSelect} />);
    await user.click(screen.getByTestId("nav-graph"));
    expect(onSelect).toHaveBeenCalledWith("graph");
  });

  it("collapses and expands a domain group", async () => {
    const user = userEvent.setup();
    render(<LeftRail active="workspace" onSelect={() => undefined} />);
    const commandToggle = screen.getByTestId("rail-group-toggle-command");
    expect(commandToggle).toHaveAttribute("aria-expanded", "true");
    expect(screen.getByTestId("nav-workspace")).toBeInTheDocument();
    await user.click(commandToggle);
    expect(commandToggle).toHaveAttribute("aria-expanded", "false");
    expect(screen.queryByTestId("nav-workspace")).not.toBeInTheDocument();
    expect(screen.getByTestId("rail-group-active-command")).toBeInTheDocument();
    await user.click(commandToggle);
    expect(commandToggle).toHaveAttribute("aria-expanded", "true");
    expect(screen.getByTestId("nav-workspace")).toBeInTheDocument();
  });

  it("auto-expands a collapsed group when its studio becomes active", async () => {
    const user = userEvent.setup();
    const { rerender } = render(<LeftRail active="graph" onSelect={() => undefined} />);
    await user.click(screen.getByTestId("rail-group-toggle-command"));
    expect(screen.queryByTestId("nav-workspace")).not.toBeInTheDocument();
    rerender(<LeftRail active="workspace" onSelect={() => undefined} />);
    expect(screen.getByTestId("nav-workspace")).toBeInTheDocument();
    expect(screen.getByTestId("rail-group-toggle-command")).toHaveAttribute("aria-expanded", "true");
  });

  it("filters studios instantly by label and shows a matching count", async () => {
    const user = userEvent.setup();
    render(<LeftRail active="workspace" onSelect={() => undefined} />);
    await user.type(screen.getByTestId("rail-filter"), "path");
    expect(screen.getByTestId("nav-pathfinding")).toBeInTheDocument();
    expect(screen.queryByTestId("nav-workspace")).not.toBeInTheDocument();
    expect(screen.getByTestId("rail-group-graph")).toBeInTheDocument();
    expect(screen.queryByTestId("rail-group-command")).not.toBeInTheDocument();
    expect(screen.getByTestId("rail-group-count-graph")).toHaveTextContent("1");
    expect(screen.getByTestId("rail-group-toggle-graph")).toHaveAttribute("aria-expanded", "true");
  });

  it("filters by group name and expands matching groups", async () => {
    const user = userEvent.setup();
    render(<LeftRail active="workspace" onSelect={() => undefined} />);
    await user.click(screen.getByTestId("rail-group-toggle-temporal"));
    expect(screen.queryByTestId("nav-timeline")).not.toBeInTheDocument();
    await user.type(screen.getByTestId("rail-filter"), "Temporal");
    expect(screen.getByTestId("nav-timeline")).toBeInTheDocument();
    expect(screen.getByTestId("nav-temporalReplay")).toBeInTheDocument();
    expect(screen.getByTestId("nav-temporalAnomalies")).toBeInTheDocument();
    expect(screen.getByTestId("nav-snapshots")).toBeInTheDocument();
    expect(screen.getByTestId("rail-group-count-temporal")).toHaveTextContent("4");
  });

  it("shows a clean empty state when the filter matches nothing", async () => {
    const user = userEvent.setup();
    render(<LeftRail active="workspace" onSelect={() => undefined} />);
    await user.type(screen.getByTestId("rail-filter"), "zzzz-no-studio");
    expect(screen.getByTestId("rail-filter-empty")).toHaveTextContent("No studios match");
    expect(screen.queryByTestId("nav-workspace")).not.toBeInTheDocument();
  });

  it("clears the filter with the clear button and Escape", async () => {
    const user = userEvent.setup();
    render(<LeftRail active="workspace" onSelect={() => undefined} />);
    const filter = screen.getByTestId("rail-filter");
    await user.type(filter, "path");
    expect(screen.queryByTestId("nav-workspace")).not.toBeInTheDocument();
    await user.click(screen.getByTestId("rail-filter-clear"));
    expect(filter).toHaveValue("");
    expect(screen.getByTestId("nav-workspace")).toBeInTheDocument();
    await user.type(filter, "ego");
    expect(screen.getByTestId("nav-egoNetwork")).toBeInTheDocument();
    expect(screen.queryByTestId("nav-workspace")).not.toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(filter).toHaveValue("");
    expect(screen.getByTestId("nav-workspace")).toBeInTheDocument();
  });
});
