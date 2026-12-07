import { screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { PAGE_DESCRIPTIONS, PageHeader } from "./PageHeader";
import { renderWith } from "../test/render";

describe("PageHeader", () => {
  it("shows the page's description under its title, from its spec", () => {
    renderWith(<PageHeader title="Overview" />);
    expect(screen.getByRole("heading", { level: 1, name: "Overview" })).toBeInTheDocument();
    expect(screen.getByText("The keyboard, the MASS80 service and what the screen shows right now.")).toBeInTheDocument();
  });

  it("a description passed by the page wins; a page whose spec gives none shows none", () => {
    const { unmount } = renderWith(<PageHeader title="Overview" description="Mine." />);
    expect(screen.getByText("Mine.")).toBeInTheDocument();
    expect(screen.queryByText(PAGE_DESCRIPTIONS.Overview!)).toBeNull();
    unmount();
    const { container } = renderWith(<PageHeader title="Settings" />);
    expect(container.querySelector("header p")).toBeNull();
  });

  it("has the line of every desktop page the specs describe", () => {
    expect(Object.keys(PAGE_DESCRIPTIONS)).not.toContain("System stats");
    expect(Object.keys(PAGE_DESCRIPTIONS)).not.toContain("Sleep");
    expect(PAGE_DESCRIPTIONS["Display & Sleep"]).toBe("Brightness, when the screen dims and sleeps, and how it avoids burn-in.");
    expect(PAGE_DESCRIPTIONS.Files).toBe("The keyboard’s SD card: pictures, icons and plugin files.");
    expect(Object.keys(PAGE_DESCRIPTIONS)).toEqual(expect.arrayContaining(["Appearance", "Stats", "Quick Actions", "Plugins", "Computers", "Device"]));
  });
});
