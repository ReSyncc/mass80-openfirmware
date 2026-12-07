import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";
import { Slider } from "./Slider";

function Harness({ start = 70, ...p }: { start?: number | null; onChange?: (v: number) => void; onCommit?: () => void; disabled?: boolean; min?: number; segments?: number }) {
  const [v, setV] = useState<number | null>(start);
  return <Slider aria-label="Brightness" {...p} value={v} onChange={(x) => { setV(x); p.onChange?.(x); }} />;
}

describe("Slider", () => {
  it("is a slider named by its label with the value as 'N percent'; the readout is hidden from assistive technology", () => {
    render(<Harness />);
    const s = screen.getByRole("slider", { name: "Brightness" });
    expect(s).toHaveValue("70");
    expect(s).toHaveAttribute("aria-valuetext", "70 percent");
    expect(s).toHaveAttribute("min", "0");
    expect(s).toHaveAttribute("max", "100");
    expect(screen.getByText("70%")).toHaveAttribute("aria-hidden", "true");
  });

  it("changes with the keys: Page Up and Page Down by 10, within the range", async () => {
    const onChange = vi.fn();
    render(<Harness start={95} onChange={onChange} />);
    screen.getByRole("slider").focus();
    await userEvent.keyboard("{PageUp}");
    expect(onChange).toHaveBeenLastCalledWith(100);
    await userEvent.keyboard("{PageDown}{PageDown}");
    expect(onChange).toHaveBeenLastCalledWith(80);
  });

  it("Page Down stops at the minimum of its range (Dim level 1 to 100)", async () => {
    const onChange = vi.fn();
    render(<Harness start={5} min={1} onChange={onChange} />);
    screen.getByRole("slider").focus();
    await userEvent.keyboard("{PageDown}");
    expect(onChange).toHaveBeenLastCalledWith(1);
    expect(screen.getByRole("slider")).toHaveAttribute("min", "1");
  });

  it("reports every change and a commit on release, key up and blur", () => {
    const onChange = vi.fn();
    const onCommit = vi.fn();
    render(<Harness onChange={onChange} onCommit={onCommit} />);
    const s = screen.getByRole("slider");
    fireEvent.change(s, { target: { value: "40" } });
    expect(onChange).toHaveBeenCalledWith(40);
    fireEvent.pointerUp(s);
    fireEvent.keyUp(s);
    fireEvent.blur(s);
    expect(onCommit).toHaveBeenCalledTimes(3);
  });

  it("draws the thumb at the boundary after the last lit segment while the readout stays exact", () => {
    const { container } = render(<Harness start={55} />);
    const thumb = container.querySelector<HTMLElement>('span[class*="thumb"]')!;
    expect(parseFloat(thumb.style.left)).toBeCloseTo((13 / 24) * 100, 3); // round(0.55 x 24) = 13
    expect(screen.getByText("55%")).toBeInTheDocument();
    expect(container.querySelectorAll('span[class*="lit"]')).toHaveLength(13);
  });

  it("Dim level draws 12 segments", () => {
    const { container } = render(<Harness start={15} min={1} segments={12} />);
    expect(container.querySelectorAll('span[class*="seg"]')).toHaveLength(12);
    expect(container.querySelectorAll('span[class*="lit"]')).toHaveLength(2); // round(1.8)
  });

  it("with no value yet the thumb is hidden, the bar unlit and the readout a dash; the first move sets it", () => {
    const onChange = vi.fn();
    const { container } = render(<Harness start={null} onChange={onChange} />);
    expect(screen.getByText("—")).toBeInTheDocument();
    expect(screen.getByRole("slider")).toHaveAttribute("aria-valuetext", "not set");
    expect(container.querySelector<HTMLElement>('span[class*="thumb"]')!.style.visibility).toBe("hidden");
    expect(container.querySelectorAll('span[class*="lit"]')).toHaveLength(0);
    fireEvent.change(screen.getByRole("slider"), { target: { value: "30" } });
    expect(onChange).toHaveBeenCalledWith(30);
  });

  it("a disabled slider takes no input", () => {
    render(<Harness disabled />);
    expect(screen.getByRole("slider")).toBeDisabled();
  });
});
