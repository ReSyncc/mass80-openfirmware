import { act, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { App } from "../App";
import { GLYPHS } from "../assets/icons/glyphs";
import type { RouteDef } from "../features/feature";
import { NAV, visibleNav } from "../nav";
import { ROUTES } from "../routes";
import { DEMO_WAITING_LINK } from "../service/mockClient";
import { renderWith } from "../test/render";
import { keyboardState } from "./Sidebar";

const nav = () => screen.getByRole("navigation", { name: "Sections" });
const links = () => within(nav()).getAllByRole("link");
const names = () => links().map((l) => l.textContent);

describe("Sidebar structure (SPEC section 11, sidebar.md)", () => {
  it("is a nav named Sections with Overview, Screen and Keyboard in the design's order", () => {
    renderWith(<App />);
    // Device has no page yet, so it has no item (sidebar.md: nothing is disabled).
    expect(names()).toEqual([
      "Overview",
      "Appearance",
      "Stats",
      "Quick Actions",
      "Plugins",
      "Display & Sleep",
      "Files",
      "Computers",
      "Device",
    ]);
    expect(within(nav()).getByRole("group", { name: "Screen" })).toBeInTheDocument();
    expect(within(nav()).getByRole("group", { name: "Keyboard" })).toBeInTheDocument();
    const screenGroup = within(nav()).getByRole("group", { name: "Screen" });
    expect(within(screenGroup).getAllByRole("link").map((l) => l.textContent)).toEqual(["Appearance", "Stats", "Quick Actions", "Plugins"]);
    const keyboardGroup = within(nav()).getByRole("group", { name: "Keyboard" });
    expect(within(keyboardGroup).getAllByRole("link").map((l) => l.textContent)).toEqual([
      "Display & Sleep",
      "Files",
      "Computers",
      "Device",
    ]);
  });

  it("every item opens its route by id and every real route has an item", () => {
    renderWith(<App />);
    const hrefs = links().map((l) => l.getAttribute("href"));
    expect(hrefs).toEqual(["#/overview", "#/appearance", "#/stats", "#/deck", "#/plugins", "#/sleep", "#/files", "#/profiles", "#/device"]);
    const real = ROUTES.filter((r) => !r.comingSoon).map((r) => r.id);
    expect([...real].sort()).toEqual(hrefs.map((h) => h!.slice(2)).sort());
  });

  it("marks exactly the open page with aria-current and follows navigation", async () => {
    renderWith(<App />);
    const current = () => links().filter((l) => l.getAttribute("aria-current") === "page").map((l) => l.textContent);
    expect(current()).toEqual(["Overview"]);
    await userEvent.click(within(nav()).getByRole("link", { name: "Files" }));
    expect(current()).toEqual(["Files"]);
    expect(window.location.hash).toBe("#/files");
    await userEvent.click(within(nav()).getByRole("link", { name: "Appearance" }));
    expect(current()).toEqual(["Appearance"]);
  });

  it("draws a Lucide glyph in a hue chip for every item", () => {
    renderWith(<App />);
    for (const l of links()) {
      expect(l.querySelector("svg")).not.toBeNull();
      expect(l.querySelector("svg")).toHaveAttribute("aria-hidden", "true");
    }
    expect(links()[0]!.querySelector("span")!.getAttribute("style")).toContain("--m80-hue-blue");
  });
});

describe("Sidebar keyboard", () => {
  it("is one tab stop, on the open page", () => {
    renderWith(<App />);
    const stops = links().filter((l) => l.tabIndex === 0);
    expect(stops.map((l) => l.textContent)).toEqual(["Overview"]);
  });

  it("Up and Down move focus between items, skipping the section labels; Home and End jump", async () => {
    renderWith(<App />);
    links()[0]!.focus();
    await userEvent.keyboard("{ArrowDown}");
    expect(document.activeElement).toBe(links()[1]);
    await userEvent.keyboard("{ArrowDown}{ArrowDown}");
    expect(document.activeElement).toBe(links()[3]);
    await userEvent.keyboard("{ArrowDown}");
    expect(document.activeElement).toBe(links()[4]); // Quick Actions -> Plugins
    await userEvent.keyboard("{ArrowDown}");
    expect(document.activeElement).toBe(links()[5]); // Plugins -> Display & Sleep, across the section label
    await userEvent.keyboard("{ArrowUp}");
    expect(document.activeElement).toBe(links()[4]);
    await userEvent.keyboard("{End}");
    expect(document.activeElement).toBe(links()[8]);
    await userEvent.keyboard("{ArrowDown}");
    expect(document.activeElement).toBe(links()[8]); // stays at the end
    await userEvent.keyboard("{Home}");
    expect(document.activeElement).toBe(links()[0]);
    await userEvent.keyboard("{ArrowUp}");
    expect(document.activeElement).toBe(links()[0]);
  });

  it("Enter and Space open the focused page", async () => {
    renderWith(<App />);
    links()[0]!.focus();
    await userEvent.keyboard("{ArrowDown}{ArrowDown}{Enter}");
    expect(await screen.findByRole("heading", { level: 1, name: "Stats" })).toBeInTheDocument();
    expect(within(nav()).getByRole("link", { name: "Stats" })).toHaveAttribute("aria-current", "page");
    await userEvent.keyboard("{ArrowDown}{ArrowDown}{ArrowDown}");
    expect(document.activeElement).toBe(within(nav()).getByRole("link", { name: "Display & Sleep" }));
    await userEvent.keyboard(" ");
    expect(await screen.findByRole("heading", { level: 1, name: "Display & Sleep" })).toBeInTheDocument();
    expect(within(nav()).getByRole("link", { name: "Display & Sleep" })).toHaveAttribute("aria-current", "page");
    // the tab stop follows the open page
    expect(links().filter((l) => l.tabIndex === 0).map((l) => l.textContent)).toEqual(["Display & Sleep"]);
  });
});

describe("Sidebar status", () => {
  it("shows the keyboard card and the service row as polite status regions", async () => {
    const { client } = renderWith(<App />);
    const card = screen.getByRole("status", { name: "Keyboard" });
    const service = screen.getByRole("status", { name: "Service" });
    expect(await within(service).findByText("Service running")).toBeInTheDocument();
    expect(within(service).getByText(/^\d+\.\d+\.\d+/)).toBeInTheDocument();
    expect(within(card).getByText("Connected")).toBeInTheDocument();
    await act(async () => client.emit({ type: "link", link: DEMO_WAITING_LINK }));
    expect(within(card).getByText("Not connected")).toBeInTheDocument();
  });

  it("the keyboard card is status only in every state: no link, no button, no tab stop, a click goes nowhere", async () => {
    const { client } = renderWith(<App />);
    const card = screen.getByRole("status", { name: "Keyboard" });
    const check = async () => {
      expect(card.closest("a, button")).toBeNull();
      expect(card.querySelector("a, button, [tabindex], [role=button], [role=link]")).toBeNull();
      expect(card.tabIndex).toBe(-1);
      const before = window.location.hash;
      await userEvent.click(card);
      expect(window.location.hash).toBe(before);
    };
    await check(); // connected
    await act(async () => client.emit({ type: "link", link: DEMO_WAITING_LINK }));
    await check(); // not connected
  });

  it("maps availability to the dot and the word", () => {
    expect(keyboardState("linked", null)).toEqual({ dot: "ok", word: "Connected" });
    expect(keyboardState("connecting", null)).toEqual({ dot: "off", word: "Connecting" });
    expect(keyboardState("service-down", null)).toEqual({ dot: "off", word: "Unknown" });
    expect(keyboardState("no-device", { state: "waiting", endpoint: "x", generation: 0 })).toEqual({ dot: "off", word: "Not connected" });
    expect(keyboardState("no-device", { state: "handshaking", endpoint: "x", generation: 0 })).toEqual({ dot: "off", word: "Connecting" });
    // safe mode: the chip's own port is listed with the link down (the card's dot is warn)
    expect(keyboardState("no-device", { state: "waiting", endpoint: "x", generation: 0 }, true)).toEqual({ dot: "warn", word: "Safe mode" });
    expect(keyboardState("linked", null, true)).toEqual({ dot: "ok", word: "Connected" });
    // (serviceState's cases moved to src/lifecycle/ServiceRow.test.tsx with it)
  });
});

describe("nav table", () => {
  const Screen = () => null;
  const route = (id: string, extra: Partial<RouteDef> = {}): RouteDef => ({ id, label: id, order: 1, component: Screen, ...extra });

  it("leaves out items with no route and planned routes, and drops empty sections", () => {
    const shown = visibleNav([route("overview"), route("deck", { comingSoon: true }), route("stats")]);
    expect(shown.map((s) => [s.label, s.items.map((i) => i.route)])).toEqual([
      [undefined, ["overview"]],
      ["Screen", ["stats"]],
    ]);
  });

  it("puts a route the table does not know in a last unlabelled section, so no page is unreachable", () => {
    const shown = visibleNav([route("overview"), route("newthing", { label: "New thing" })]);
    expect(shown.at(-1)).toEqual({ items: [{ route: "newthing", label: "New thing", icon: "about", hue: "neutral" }] });
  });

  it("uses a glyph that exists and a hue the tokens define, for every item", () => {
    const tokens = readFileSync(resolve(__dirname, "../styles/tokens.css"), "utf8");
    for (const item of NAV.flatMap((s) => s.items)) {
      expect(GLYPHS[item.icon], item.route).toBeDefined();
      expect(tokens, item.route).toContain(`--m80-hue-${item.hue}:`);
      expect(tokens, item.route).toContain(`--m80-hue-${item.hue}-fill:`);
    }
  });

  it("matches the design: item order, glyphs and hues of sidebar.md", () => {
    expect(NAV.flatMap((s) => s.items.map((i) => [i.label, i.icon, i.hue]))).toEqual([
      ["Overview", "home", "blue"],
      ["Appearance", "theme", "pink"],
      ["Stats", "chart", "green"],
      ["Quick Actions", "grid", "orange"],
      ["Plugins", "plug", "purple"],
      ["Display & Sleep", "moon", "yellow"],
      ["Files", "dir", "teal"],
      ["Computers", "monitor", "neutral"],
      ["Device", "chip", "red"],
    ]);
    expect(NAV.map((s) => s.label)).toEqual([undefined, "Screen", "Keyboard"]);
  });
});

describe("window band", () => {
  it("is absent normally; with ?band=on the card starts under an empty drag band", () => {
    const { container, unmount } = renderWith(<App />);
    expect(container.querySelector("[data-tauri-drag-region]")).toBeNull();
    unmount();
    window.history.replaceState(null, "", "/?band=on");
    try {
      const r = renderWith(<App />);
      const bands = r.container.querySelectorAll("[data-tauri-drag-region]");
      expect(bands).toHaveLength(2); // the sidebar's and the content's
      for (const b of bands) expect(b).toBeEmptyDOMElement();
      expect(r.container.querySelector("aside")!.firstElementChild).toBe(bands[0]);
    } finally {
      window.history.replaceState(null, "", "/");
    }
  });
});
