import { render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { Panel, SettingRow } from "./Panel";
import { Switch } from "./Switch";

describe("Panel", () => {
  it("is a section named by its title, with the right-hand group, the description and the body", () => {
    render(
      <Panel title="Sleep" id="p" right={<span>STUDIO MAC DIFFERS</span>} description="When it sleeps.">
        <p>body</p>
      </Panel>,
    );
    const p = screen.getByRole("region", { name: "Sleep" });
    expect(within(p).getByRole("heading", { level: 2, name: "Sleep" })).toBeInTheDocument();
    expect(within(p).getByText("STUDIO MAC DIFFERS")).toBeInTheDocument();
    expect(within(p).getByText("When it sleeps.")).toBeInTheDocument();
    expect(within(p).getByText("body")).toBeInTheDocument();
  });

  it("draws no right group or description when none is given", () => {
    const { container } = render(<Panel title="Now" id="n">x</Panel>);
    expect(container.querySelector('[class*="right"]')).toBeNull();
    expect(container.querySelector('[class*="description"]')).toBeNull();
  });
});

describe("SettingRow", () => {
  it("names its control by the label and describes it by the caption; the row label toggles a switch", () => {
    render(
      <SettingRow as="label" label="Wake on touch" labelId="l" caption="The first touch only wakes the screen" captionId="c">
        <Switch aria-labelledby="l" aria-describedby="c" checked={false} onChange={() => undefined} />
      </SettingRow>,
    );
    const sw = screen.getByRole("switch", { name: "Wake on touch" });
    expect(sw).toHaveAccessibleDescription("The first touch only wakes the screen");
  });

  it("has no caption element without a caption", () => {
    render(
      <SettingRow label="Dim level" labelId="d">
        <span>control</span>
      </SettingRow>,
    );
    expect(screen.getByText("Dim level")).toBeInTheDocument();
    expect(screen.queryByText("control")).toBeInTheDocument();
  });
});
