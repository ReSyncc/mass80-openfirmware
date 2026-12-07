import { act, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { TOOLTIP_DELAY_MS, Tooltip } from "./Tooltip";

describe("Tooltip", () => {
  beforeEach(() => vi.useFakeTimers({ shouldAdvanceTime: false }));
  afterEach(() => vi.useRealTimers());

  it("describes its anchor even while hidden (aria-describedby), without being visible", () => {
    render(<Tooltip text="Why it is off"><button type="button">Go</button></Tooltip>);
    const b = screen.getByRole("button", { name: "Go" });
    expect(b).toHaveAccessibleDescription("Why it is off");
    expect(screen.queryByRole("tooltip")).toBeNull();
  });

  it("shows after the pointer rests 500 ms and hides 100 ms after it leaves", async () => {
    render(<Tooltip text="Why"><button type="button">Go</button></Tooltip>);
    const b = screen.getByRole("button");
    await act(async () => void b.dispatchEvent(new MouseEvent("mouseover", { bubbles: true })));
    await act(async () => void (await vi.advanceTimersByTimeAsync(TOOLTIP_DELAY_MS - 1)));
    expect(screen.queryByRole("tooltip")).toBeNull();
    await act(async () => void (await vi.advanceTimersByTimeAsync(1)));
    expect(screen.getByRole("tooltip")).toHaveTextContent("Why");
    await act(async () => void b.dispatchEvent(new MouseEvent("mouseout", { bubbles: true })));
    await act(async () => void (await vi.advanceTimersByTimeAsync(100)));
    expect(screen.queryByRole("tooltip")).toBeNull();
  });

  it("shows at once on keyboard focus; hides on blur and on Escape", async () => {
    render(
      <>
        <Tooltip text="Reason"><button type="button" aria-disabled="true">Locked</button></Tooltip>
        <button type="button">Other</button>
      </>,
    );
    await act(async () => screen.getByRole("button", { name: "Locked" }).focus());
    expect(screen.getByRole("tooltip")).toHaveTextContent("Reason");
    await act(async () => void document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })));
    expect(screen.queryByRole("tooltip")).toBeNull();
    await act(async () => screen.getByRole("button", { name: "Locked" }).blur());
    await act(async () => screen.getByRole("button", { name: "Locked" }).focus());
    expect(screen.getByRole("tooltip")).toBeInTheDocument();
    await act(async () => screen.getByRole("button", { name: "Other" }).focus());
    expect(screen.queryByRole("tooltip")).toBeNull();
  });

  it("hides when the anchor is activated and on scroll; keeps the anchor's own handlers", async () => {
    const onClick = vi.fn();
    render(<Tooltip text="Reason"><button type="button" onClick={onClick}>Go</button></Tooltip>);
    const b = screen.getByRole("button");
    await act(async () => b.focus());
    expect(screen.getByRole("tooltip")).toBeInTheDocument();
    await act(async () => void b.click());
    expect(onClick).toHaveBeenCalled();
    expect(screen.queryByRole("tooltip")).toBeNull();
    await act(async () => b.blur());
    await act(async () => b.focus());
    await act(async () => void window.dispatchEvent(new Event("scroll")));
    expect(screen.queryByRole("tooltip")).toBeNull();
  });

  it("one at a time, and the next anchor shows at once while one is showing", async () => {
    render(
      <>
        <Tooltip text="First"><button type="button">A</button></Tooltip>
        <Tooltip text="Second"><button type="button">B</button></Tooltip>
      </>,
    );
    await act(async () => screen.getByRole("button", { name: "A" }).focus());
    expect(screen.getAllByRole("tooltip")).toHaveLength(1);
    await act(async () => void screen.getByRole("button", { name: "B" }).dispatchEvent(new MouseEvent("mouseover", { bubbles: true })));
    expect(screen.getAllByRole("tooltip")).toHaveLength(1);
    expect(screen.getByRole("tooltip")).toHaveTextContent("Second");
  });

  it("without text the child is untouched", () => {
    render(<Tooltip text={undefined}><button type="button">Go</button></Tooltip>);
    expect(screen.getByRole("button")).not.toHaveAttribute("aria-describedby");
  });

  it("merges an existing aria-describedby", () => {
    render(<Tooltip text="T"><button type="button" aria-describedby="x">Go</button></Tooltip>);
    expect(screen.getByRole("button").getAttribute("aria-describedby")).toMatch(/^x /);
  });
});
