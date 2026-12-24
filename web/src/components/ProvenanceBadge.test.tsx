import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { ProvenanceBadge } from "./ProvenanceBadge";

afterEach(() => {
  cleanup();
});

describe("ProvenanceBadge", () => {
  it("renders COL for collected provenance", () => {
    render(<ProvenanceBadge provenance="collected" />);
    const badge = screen.getByTestId("provenance-badge");
    expect(badge).toHaveTextContent("COL");
    expect(badge).toHaveAttribute("data-badge", "COL");
  });

  it("renders AI for agent provenance", () => {
    render(<ProvenanceBadge provenance="agent" />);
    expect(screen.getByTestId("provenance-badge")).toHaveTextContent("AI");
  });

  it("renders ANL for analytical provenance", () => {
    render(<ProvenanceBadge provenance="analytical" />);
    expect(screen.getByTestId("provenance-badge")).toHaveAttribute("data-badge", "ANL");
  });
});
