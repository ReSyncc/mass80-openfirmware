import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";
import { SegmentedControl } from "./SegmentedControl";

const OPTIONS = [
  { value: "off", label: "Turn off" },
  { value: "dim", label: "Dim" },
  { value: "stay", label: "Stay on" },
] as const;

function Harness({ onChange = () => undefined, ...p }: { onChange?: (v: string) => void; disabled?: boolean; refused?: boolean; reason?: string }) {
  const [v, setV] = useState<string>("off");
  return (
    <>
      <span id="lbl">When the computer locks</span>
      <SegmentedControl {...p} aria-labelledby="lbl" options={OPTIONS} value={v} onChange={(x) => { setV(x); onChange(x); }} />
    </>
  );
}

describe("SegmentedControl", () => {
  it("is a radio group named by its label, with the selected segment checked", () => {
    render(<Harness />);
    expect(screen.getByRole("radiogroup", { name: "When the computer locks" })).toBeInTheDocument();
    expect(screen.getAllByRole("radio")).toHaveLength(3);
    expect(screen.getByRole("radio", { name: "Turn off" })).toBeChecked();
    expect(screen.getByRole("radio", { name: "Dim" })).not.toBeChecked();
  });

  it("has one tab stop, on the selected segment", () => {
    render(<Harness />);
    expect(screen.getByRole("radio", { name: "Turn off" })).toHaveAttribute("tabindex", "0");
    expect(screen.getByRole("radio", { name: "Dim" })).toHaveAttribute("tabindex", "-1");
    expect(screen.getByRole("radio", { name: "Stay on" })).toHaveAttribute("tabindex", "-1");
  });

  it("a click selects and applies; clicking the selected one applies nothing", async () => {
    const onChange = vi.fn();
    render(<Harness onChange={onChange} />);
    await userEvent.click(screen.getByRole("radio", { name: "Stay on" }));
    expect(onChange).toHaveBeenCalledExactlyOnceWith("stay");
    expect(screen.getByRole("radio", { name: "Stay on" })).toBeChecked();
    await userEvent.click(screen.getByRole("radio", { name: "Stay on" }));
    expect(onChange).toHaveBeenCalledTimes(1);
  });

  it("arrows move the selection at once and wrap; Home and End jump", async () => {
    const onChange = vi.fn();
    render(<Harness onChange={onChange} />);
    screen.getByRole("radio", { name: "Turn off" }).focus();
    await userEvent.keyboard("{ArrowRight}");
    expect(screen.getByRole("radio", { name: "Dim" })).toBeChecked();
    expect(screen.getByRole("radio", { name: "Dim" })).toHaveFocus();
    await userEvent.keyboard("{ArrowDown}");
    expect(screen.getByRole("radio", { name: "Stay on" })).toBeChecked();
    await userEvent.keyboard("{ArrowRight}");
    expect(screen.getByRole("radio", { name: "Turn off" })).toBeChecked();
    await userEvent.keyboard("{ArrowLeft}");
    expect(screen.getByRole("radio", { name: "Stay on" })).toBeChecked();
    await userEvent.keyboard("{Home}");
    expect(screen.getByRole("radio", { name: "Turn off" })).toBeChecked();
    await userEvent.keyboard("{End}");
    expect(screen.getByRole("radio", { name: "Stay on" })).toBeChecked();
    expect(onChange.mock.calls.map((c) => c[0])).toEqual(["dim", "stay", "off", "stay", "off", "stay"]);
  });

  it("refused keeps aria-disabled and its reason as a description, and changes nothing", async () => {
    const onChange = vi.fn();
    render(<Harness refused reason="Not available yet" onChange={onChange} />);
    const dim = screen.getByRole("radio", { name: "Dim" });
    expect(dim).toHaveAttribute("aria-disabled", "true");
    expect(dim).toHaveAccessibleDescription("Not available yet");
    await userEvent.click(dim);
    screen.getByRole("radio", { name: "Turn off" }).focus();
    await userEvent.keyboard("{ArrowRight}");
    expect(onChange).not.toHaveBeenCalled();
  });

  it("disabled segments are native-disabled", async () => {
    const onChange = vi.fn();
    render(<Harness disabled onChange={onChange} />);
    expect(screen.getByRole("radio", { name: "Dim" })).toBeDisabled();
    await userEvent.click(screen.getByRole("radio", { name: "Dim" }));
    expect(onChange).not.toHaveBeenCalled();
  });

  it("a null value selects nothing; the one tab stop is on the first segment", async () => {
    const onChange = vi.fn();
    render(<SegmentedControl aria-label="Theme applies to" options={OPTIONS} value={null} onChange={onChange} />);
    expect(screen.queryByRole("radio", { checked: true })).toBeNull();
    const radios = screen.getAllByRole("radio");
    expect(radios.map((r) => r.getAttribute("tabindex"))).toEqual(["0", "-1", "-1"]);
    await userEvent.click(radios[1]!);
    expect(onChange).toHaveBeenCalledWith("dim");
  });
});
