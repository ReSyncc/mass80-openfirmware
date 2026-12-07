import { act, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { HOLD_DELAY_MS, HOLD_REPEAT_MS, Stepper, type InvalidReason } from "./Stepper";

function Harness({ start = 120, min = 5, max = 86400, lowest, onChange = () => undefined, onInvalid, disabled }: {
  start?: number | null; min?: number; max?: number; lowest?: number; onChange?: (v: number) => void; onInvalid?: (r: InvalidReason | null, t: string) => void; disabled?: boolean;
}) {
  const [v, setV] = useState<number | null>(start);
  return (
    <>
      <span id="l">Dim after</span>
      <Stepper aria-labelledby="l" value={v} min={min} max={max} lowest={lowest} disabled={disabled} onInvalid={onInvalid} onChange={(x) => { setV(x); onChange(x); }} />
    </>
  );
}
const spin = () => screen.getByRole("spinbutton", { name: "Dim after" });

afterEach(() => vi.useRealTimers());

describe("Stepper", () => {
  it("is a spin button named by its row label with the value in words and the range in seconds", () => {
    render(<Harness />);
    expect(spin()).toHaveValue("2 min");
    expect(spin()).toHaveAttribute("aria-valuenow", "120");
    expect(spin()).toHaveAttribute("aria-valuetext", "2 minutes");
    expect(spin()).toHaveAttribute("aria-valuemin", "5");
    expect(spin()).toHaveAttribute("aria-valuemax", "86400");
  });

  it("writes hours and minutes, never days", () => {
    render(<Harness start={11520} />);
    expect(spin()).toHaveValue("3 h 12 min");
  });

  it("minus and plus are buttons named Shorter and Longer, out of the tab order, one step each click", async () => {
    const onChange = vi.fn();
    render(<Harness onChange={onChange} />);
    expect(screen.getByRole("button", { name: "Shorter" })).toHaveAttribute("tabindex", "-1");
    expect(screen.getByRole("button", { name: "Longer" })).toHaveAttribute("tabindex", "-1");
    await userEvent.click(screen.getByRole("button", { name: "Longer" }));
    expect(spin()).toHaveValue("3 min");
    await userEvent.click(screen.getByRole("button", { name: "Shorter" }));
    await userEvent.click(screen.getByRole("button", { name: "Shorter" }));
    expect(spin()).toHaveValue("1 min");
    expect(onChange.mock.calls.map((c) => c[0])).toEqual([180, 120, 60]);
  });

  it("Up and Down step rungs, Page Up and Page Down three, Home and End the limits", async () => {
    render(<Harness start={300} min={5} max={3600} />);
    spin().focus();
    await userEvent.keyboard("{ArrowUp}");
    expect(spin()).toHaveValue("10 min");
    await userEvent.keyboard("{ArrowDown}{ArrowDown}");
    expect(spin()).toHaveValue("3 min");
    await userEvent.keyboard("{PageUp}");
    expect(spin()).toHaveValue("15 min");
    await userEvent.keyboard("{PageDown}");
    expect(spin()).toHaveValue("3 min");
    await userEvent.keyboard("{End}");
    expect(spin()).toHaveValue("1 h");
    await userEvent.keyboard("{Home}");
    expect(spin()).toHaveValue("5 s");
  });

  it("at a limit the glyph is off, the part ignores input and says aria-disabled", async () => {
    const onChange = vi.fn();
    render(<Harness start={5} onChange={onChange} />);
    const less = screen.getByRole("button", { name: "Shorter" });
    expect(less).toHaveAttribute("aria-disabled", "true");
    await userEvent.click(less);
    expect(onChange).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "Longer" })).not.toHaveAttribute("aria-disabled");
  });

  it("a linked lower limit (Turn off after at Dim after) stops minus there and Home goes to it", async () => {
    render(<Harness start={300} min={5} lowest={200} />);
    await userEvent.click(screen.getByRole("button", { name: "Shorter" }));
    expect(spin()).toHaveValue("3 min 20 s");
    expect(screen.getByRole("button", { name: "Shorter" })).toHaveAttribute("aria-disabled", "true");
    spin().focus();
    await userEvent.keyboard("{End}{Home}");
    expect(spin()).toHaveValue("3 min 20 s");
  });

  it("holding plus repeats after 400 ms, then every 100 ms, and release stops it; the click that follows adds no step", () => {
    vi.useFakeTimers();
    const onChange = vi.fn();
    render(<Harness start={5} onChange={onChange} />);
    const more = screen.getByRole("button", { name: "Longer" });
    fireEvent.pointerDown(more);
    expect(onChange).toHaveBeenCalledTimes(1);
    act(() => void vi.advanceTimersByTime(HOLD_DELAY_MS - 1));
    expect(onChange).toHaveBeenCalledTimes(1);
    act(() => void vi.advanceTimersByTime(1 + HOLD_REPEAT_MS * 3));
    expect(onChange).toHaveBeenCalledTimes(4);
    fireEvent.pointerUp(more);
    fireEvent.click(more);
    act(() => void vi.advanceTimersByTime(1000));
    expect(onChange).toHaveBeenCalledTimes(4);
  });

  it("typing a digit starts editing; Enter commits '7 min', '90 s', '1 h 30 min' and a bare number of the current unit", async () => {
    const onChange = vi.fn();
    render(<Harness onChange={onChange} />);
    spin().focus();
    await userEvent.keyboard("7 min{Enter}");
    expect(spin()).toHaveValue("7 min");
    await userEvent.keyboard("90 s{Enter}");
    expect(spin()).toHaveValue("1 min 30 s");
    await userEvent.keyboard("1 h 30 min{Enter}");
    expect(spin()).toHaveValue("1 h 30 min");
    await userEvent.keyboard("5{Enter}"); // 1 h 30 min shows in minutes, so a bare 5 is 5 min
    expect(onChange.mock.calls.map((c) => c[0])).toEqual([420, 90, 5400, 300]);
  });

  it("a bare number is read in the unit shown (minutes while minutes show)", async () => {
    const onChange = vi.fn();
    render(<Harness onChange={onChange} />);
    spin().focus();
    await userEvent.keyboard("4{Enter}");
    expect(onChange).toHaveBeenCalledWith(240);
  });

  it("Escape cancels the typing; leaving the field commits it", async () => {
    const onChange = vi.fn();
    render(<><Harness onChange={onChange} /><button type="button">Other</button></>);
    spin().focus();
    await userEvent.keyboard("9{Escape}");
    expect(spin()).toHaveValue("2 min");
    expect(onChange).not.toHaveBeenCalled();
    await userEvent.keyboard("9 min");
    await userEvent.click(screen.getByRole("button", { name: "Other" }));
    expect(onChange).toHaveBeenCalledWith(540);
  });

  it("a double click on the value starts editing it", async () => {
    render(<Harness />);
    await userEvent.dblClick(spin());
    expect(spin()).toHaveValue("2 min");
    await userEvent.keyboard("{Escape}");
    expect(spin()).toHaveValue("2 min");
  });

  it("an invalid typed value is not sent: the reason is reported, the field shows it and keeps the text", async () => {
    const onChange = vi.fn();
    const onInvalid = vi.fn();
    render(<Harness onChange={onChange} onInvalid={onInvalid} />);
    spin().focus();
    await userEvent.keyboard("3 s{Enter}");
    expect(onInvalid).toHaveBeenLastCalledWith("range", "3 s");
    expect(spin()).toHaveAttribute("aria-invalid", "true");
    expect(spin()).toHaveValue("3 s");
    await userEvent.clear(spin());
    await userEvent.keyboard("soon{Enter}");
    expect(onInvalid).toHaveBeenLastCalledWith("format", "soon");
    expect(onChange).not.toHaveBeenCalled();
    await userEvent.clear(spin());
    await userEvent.keyboard("10 s{Enter}");
    expect(onInvalid).toHaveBeenLastCalledWith(null, "10 s");
    expect(onChange).toHaveBeenCalledWith(10);
    expect(spin()).not.toHaveAttribute("aria-invalid");
  });

  it("disabled: nothing changes and the parts are native-disabled", async () => {
    const onChange = vi.fn();
    render(<Harness disabled onChange={onChange} />);
    expect(spin()).toBeDisabled();
    expect(screen.getByRole("button", { name: "Longer" })).toBeDisabled();
    await userEvent.click(screen.getByRole("button", { name: "Longer" }));
    expect(onChange).not.toHaveBeenCalled();
  });

  it("with no value read yet it is blank", () => {
    render(<Harness start={null} disabled />);
    expect(spin()).toHaveValue("");
    expect(spin()).not.toHaveAttribute("aria-valuenow");
  });
});
