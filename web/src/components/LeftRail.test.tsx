import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { LeftRail } from "./LeftRail";

describe("LeftRail", () => {
  it("shows the Bastion brand mark and Ontology Workbench subtitle", () => {
    render(<LeftRail active="workspace" onSelect={() => undefined} />);
    expect(screen.getByText("Bastion")).toBeInTheDocument();
    expect(screen.getByText("Ontology Workbench")).toBeInTheDocument();
    expect(screen.getByTestId("brand-mark")).toBeInTheDocument();
    expect(screen.queryByText("os-int")).not.toBeInTheDocument();
  });
});
