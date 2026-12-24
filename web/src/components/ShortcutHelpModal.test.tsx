import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ShortcutHelpModal } from "./ShortcutHelpModal";

afterEach(() => {
  cleanup();
});

describe("ShortcutHelpModal", () => {
  it("opens with grouped shortcut rows when ? would reveal it", () => {
    render(<ShortcutHelpModal open onClose={() => undefined} />);
    expect(screen.getByTestId("shortcut-help")).toBeTruthy();
    expect(screen.getByText("Keyboard Shortcuts")).toBeTruthy();
    expect(screen.getByText("Navigation Chords")).toBeTruthy();
    expect(screen.getByText("Command Palette")).toBeTruthy();
    expect(screen.getByText("Inspector & Modals")).toBeTruthy();
    expect(screen.getByText("Overview")).toBeTruthy();
    expect(screen.getByText("g o")).toBeTruthy();
  });

  it("closes on Esc", () => {
    const onClose = vi.fn();
    render(<ShortcutHelpModal open onClose={onClose} />);
    fireEvent.keyDown(window, { key: "Escape" });
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("renders nothing when closed", () => {
    render(<ShortcutHelpModal open={false} onClose={() => undefined} />);
    expect(screen.queryByTestId("shortcut-help")).toBeNull();
  });
});
