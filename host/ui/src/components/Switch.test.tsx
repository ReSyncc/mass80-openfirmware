import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";
import { Checkbox, Switch } from "./Switch";

function Row({ onChange = () => undefined, ...p }: { onChange?: (v: boolean) => void; disabled?: boolean; refused?: boolean }) {
  const [on, setOn] = useState(false);
  return (
    <>
      <span id="l">Wake on touch</span>
      <span id="d">The first touch only wakes the screen</span>
      <Switch {...p} aria-labelledby="l" aria-describedby="d" checked={on} onChange={(v) => { setOn(v); onChange(v); }} />
    </>
  );
}

describe("Switch", () => {
  it("is a switch named by its row label and described by its caption", () => {
    render(<Row />);
    const sw = screen.getByRole("switch", { name: "Wake on touch" });
    expect(sw).toHaveAccessibleDescription("The first touch only wakes the screen");
    expect(sw).toHaveAttribute("aria-checked", "false");
    expect(sw).not.toBeChecked();
  });

  it("toggles on click, Space and Enter, one tab stop", async () => {
    const onChange = vi.fn();
    render(<Row onChange={onChange} />);
    const sw = screen.getByRole("switch");
    await userEvent.click(sw);
    expect(sw).toBeChecked();
    sw.focus();
    await userEvent.keyboard(" ");
    expect(sw).not.toBeChecked();
    await userEvent.keyboard("{Enter}");
    expect(sw).toBeChecked();
    expect(onChange.mock.calls.map((c) => c[0])).toEqual([true, false, true]);
    expect(sw).not.toHaveAttribute("tabindex");
  });

  it("a refused switch keeps its tab stop and aria-disabled but does not change; a disabled one is inert", async () => {
    const onChange = vi.fn();
    const { unmount } = render(<Row refused onChange={onChange} />);
    const sw = screen.getByRole("switch");
    expect(sw).toHaveAttribute("aria-disabled", "true");
    expect(sw).not.toBeDisabled();
    await userEvent.click(sw);
    expect(onChange).not.toHaveBeenCalled();
    unmount();
    render(<Row disabled onChange={onChange} />);
    fireEvent.click(screen.getByRole("switch"));
    expect(onChange).not.toHaveBeenCalled();
    expect(screen.getByRole("switch")).toBeDisabled();
  });

  it("the row's label toggles it", async () => {
    const onChange = vi.fn();
    render(
      <label>
        <span id="l2">Pixel shift</span>
        <Switch aria-labelledby="l2" checked={false} onChange={onChange} />
      </label>,
    );
    await userEvent.click(screen.getByText("Pixel shift"));
    expect(onChange).toHaveBeenCalledWith(true);
  });
});

describe("Checkbox", () => {
  it("is a native checkbox named by its label, and changes only the value it holds", async () => {
    const onChange = vi.fn();
    render(<Checkbox checked={false} onChange={onChange}>Enable after install</Checkbox>);
    const box = screen.getByRole("checkbox", { name: "Enable after install" });
    expect(box).not.toBeChecked();
    await userEvent.click(screen.getByText("Enable after install"));
    expect(onChange).toHaveBeenCalledWith(true);
  });

  it("Space toggles it and a disabled one does not", async () => {
    const onChange = vi.fn();
    const { unmount } = render(<Checkbox checked onChange={onChange}>Option</Checkbox>);
    screen.getByRole("checkbox").focus();
    await userEvent.keyboard(" ");
    expect(onChange).toHaveBeenCalledWith(false);
    unmount();
    onChange.mockClear();
    render(<Checkbox checked disabled onChange={onChange}>Option</Checkbox>);
    await userEvent.click(screen.getByRole("checkbox"));
    expect(onChange).not.toHaveBeenCalled();
  });
});
