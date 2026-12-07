import { screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { renderWith } from "../test/render";
import { PanelSlot } from "./PanelSlot";
import { ThemeScreen } from "./theme/ThemeScreen";

// Two manifests replaced by test ones: panels in two slots, an order tie between features (home before imaging, by
// id), and the props each panel is given.
const probe = vi.hoisted(
  () =>
    (name: string) =>
    ({ view, computer }: { view: string; computer: string | null }) => (
      <p data-testid="probe">{`${name} ${view} ${computer ?? "-"}`}</p>
    ),
);
vi.mock("./imaging/index.ts", () => ({
  default: {
    id: "imaging",
    panels: [
      { slot: "appearance", order: 5, component: probe("imaging 5") },
      { slot: "elsewhere", order: 1, component: probe("other slot") },
    ],
  },
}));
vi.mock("./home/index.ts", () => ({
  default: {
    id: "home",
    panels: [
      { slot: "appearance", order: 5, component: probe("home 5") },
      { slot: "appearance", order: 1, component: probe("home 1") },
    ],
  },
}));

const probes = () => screen.queryAllByTestId("probe").map((p) => p.textContent);

describe("PanelSlot (the UI panel slot)", () => {
  it("renders one slot's panels in ascending order, ties by feature id, with the page's view and computer", () => {
    renderWith(<PanelSlot slot="appearance" view="this_computer" computer="Studio" />);
    expect(probes()).toEqual(["home 1 this_computer Studio", "home 5 this_computer Studio", "imaging 5 this_computer Studio"]);
  });

  it("renders nothing for a slot nobody fills", () => {
    renderWith(<PanelSlot slot="nowhere" view="global" computer={null} />);
    expect(probes()).toEqual([]);
  });

  it("is on the Appearance page after its Theme panel, with the page's scope view and computer", async () => {
    renderWith(<ThemeScreen />, { themeProfile: { name: "Work Mac" } });
    const theme = await screen.findByRole("region", { name: "Theme" });
    await within(theme).findAllByRole("button", { name: /Graphite/ });
    expect(probes()).toEqual(["home 1 global Work Mac", "home 5 global Work Mac", "imaging 5 global Work Mac"]);
    const first = screen.getAllByTestId("probe")[0]!;
    expect(theme.compareDocumentPosition(first) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });
});
