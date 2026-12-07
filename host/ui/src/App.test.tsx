import { act, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { App } from "./App";
import { DEMO_WAITING_LINK } from "./service/mockClient";
import { renderWith } from "./test/render";
import { PLANNED, ROUTES, routeFromHash } from "./routes";
import { expectServiceRow } from "./lifecycle/testing";

describe("App shell", () => {
  it("navigates between screens with links and marks the current one", async () => {
    renderWith(<App />);
    const nav = screen.getByRole("navigation", { name: "Sections" });
    expect(within(nav).getByRole("link", { name: "Overview" })).toHaveAttribute("aria-current", "page");
    await userEvent.click(within(nav).getByRole("link", { name: "Stats" }));
    expect(await screen.findByRole("heading", { level: 1, name: "Stats" })).toBeInTheDocument();
    expect(within(nav).getByRole("link", { name: "Stats" })).toHaveAttribute("aria-current", "page");
    expect(within(nav).getByRole("link", { name: "Overview" })).not.toHaveAttribute("aria-current");
  });

  it("is keyboard navigable", async () => {
    renderWith(<App />);
    const nav = screen.getByRole("navigation", { name: "Sections" });
    within(nav).getByRole("link", { name: "Device" }).focus();
    await userEvent.keyboard("{Enter}");
    expect(await screen.findByRole("heading", { level: 1, name: "Device" })).toBeInTheDocument();
  });

  it("leaves planned screens out of the sidebar: nothing in it is disabled (sidebar.md)", () => {
    renderWith(<App />);
    // Planned screens that have no page yet have no item; the design has no "Soon" form.
    const nav = screen.getByRole("navigation", { name: "Sections" });
    for (const { label } of ROUTES.filter((r) => r.comingSoon)) {
      expect(within(nav).queryByText(new RegExp(label))).toBeNull();
    }
    expect(within(nav).queryByRole("button")).toBeNull();
    expect(nav.querySelector("[aria-disabled]")).toBeNull();
  });

  it("falls back to Overview for unknown or planned routes", () => {
    expect(routeFromHash("#/nope")).toBe("overview");
    expect(routeFromHash("#/deck", PLANNED)).toBe("overview");
    expect(routeFromHash("#/plugins")).toBe("plugins");
  });

  it("shows keyboard and service state in the sidebar", async () => {
    const { client } = renderWith(<App />);
    const card = screen.getByRole("status", { name: "Keyboard" });
    const service = screen.getByRole("status", { name: "Service" });
    await within(service).findByText("Service running");
    expect(within(card).getByText("MASS 80")).toBeInTheDocument();
    expect(within(card).getByText("Connected")).toBeInTheDocument();
    await act(async () => client.emit({ type: "link", link: DEMO_WAITING_LINK }));
    expect(within(card).getByText("Not connected")).toBeInTheDocument();
    await act(async () => client.setConnected(false));
    await expectServiceRow(screen, "not_running");
    expect(within(card).getByText("Unknown")).toBeInTheDocument();
  });
});
