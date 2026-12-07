import { act, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { App } from "../../App";
import { FEATURE_ROOTS } from "../registry";
import notification from "../../../../../docs/contracts/theme/fixtures/ipc_theme_notification.json";
import getDusk from "../../../../../docs/contracts/theme/fixtures/ipc_theme_get.json";
import list from "../../../../../docs/contracts/theme/fixtures/ipc_theme_list.json";
import setScopeOnly from "../../../../../docs/contracts/theme/fixtures/ipc_theme_set_scope_only.json";
import graphite from "../../../../../docs/contracts/theme/fixtures/resolved_graphite.json";
import paper from "../../../../../docs/contracts/theme/fixtures/resolved_paper.json";
import { MockServiceClient } from "../../service/mockClient";
import { renderWith } from "../../test/render";
import { COLOR_KEYS } from "./apply";
import { ThemeApplier } from "./ThemeApplier";
import type { Active, ThemeInfo } from "./types";

const root = document.documentElement;
const inlineVars = () => Array.from(root.style).filter((p) => p.startsWith("--m80-"));
const colours = (t: { colors: Record<string, string> }) => COLOR_KEYS.map((k) => [k, t.colors[k]]);
const expectApplied = (t: { id: string; colors: Record<string, string> }) => {
  for (const [k, v] of colours(t)) expect(root.style.getPropertyValue(`--m80-${k}`)).toBe(v);
  expect(root.dataset.theme).toBe(t.id);
};

afterEach(() => {
  document.documentElement.removeAttribute("style");
});

describe("ThemeApplier", () => {
  it("is the theme feature's root, so the shell mounts it once", () => {
    expect(FEATURE_ROOTS.find((r) => r.id === "theme")?.Root).toBe(ThemeApplier);
  });

  it("applies the active theme of theme.get (graphite, then paper) as 49 variables and the switch attributes", async () => {
    const first = renderWith(<ThemeApplier />, { themeActive: setScopeOnly.result.active as Active });
    await waitFor(() => expectApplied(graphite));
    expect(inlineVars()).toHaveLength(49);
    expect(root.getAttribute("data-tile")).toBe("tinted");
    expect(root.getAttribute("data-radius")).toBe("soft");
    expect(root.getAttribute("data-bar")).toBe("segmented");
    expect(root.getAttribute("data-typeface")).toBe("geist");
    first.unmount();
    expect(inlineVars()).toEqual([]);

    renderWith(<ThemeApplier />, { themeActive: { id: "paper", scope: "global", theme: paper } as unknown as Active });
    await waitFor(() => expectApplied(paper));
    expect(inlineVars()).toHaveLength(49);
  });

  it("applies a user theme's switches (dusk: round, solid)", async () => {
    renderWith(<ThemeApplier />, { themeList: list.result.themes as ThemeInfo[], themeActive: getDusk.result.active as Active });
    await waitFor(() => expect(root.dataset.theme).toBe("dusk"));
    expect(root.getAttribute("data-radius")).toBe("round");
    expect(root.getAttribute("data-bar")).toBe("solid");
  });

  it("service down: the app keeps the built-in default (no inline variables, no switch attributes)", async () => {
    const { client } = renderWith(<ThemeApplier />, { connected: false });
    await act(async () => {
      await Promise.resolve();
    });
    expect(inlineVars()).toEqual([]);
    expect(root.hasAttribute("data-theme")).toBe(false);
    expect(root.hasAttribute("data-radius")).toBe(false);
    expect(client.callsOf("themeGet")).toHaveLength(0);
  });

  it("a theme notification updates the variables without a reload", async () => {
    const { client } = renderWith(<ThemeApplier />, { themeActive: setScopeOnly.result.active as Active });
    await waitFor(() => expectApplied(graphite));
    act(() => client.notify("theme", notification));
    expectApplied(paper);
    expect(root.style.colorScheme).toBe("light");
    // a `themes` notification changes nothing here
    act(() => client.notify("theme", { themes: [] }));
    expectApplied(paper);
  });

  it("a notification is not overwritten by a slower theme.get", async () => {
    const client = new MockServiceClient({ themeActive: setScopeOnly.result.active as Active });
    const release = client.hold("themeGet");
    renderWith(<ThemeApplier />, {}, client);
    await waitFor(() => expect(client.callsOf("themeGet")).toHaveLength(1));
    act(() => client.notify("theme", notification));
    release();
    await act(async () => {
      await Promise.resolve();
    });
    expectApplied(paper);
  });

  it("keeps the applied theme while the service is down and reads theme.get again when it returns", async () => {
    const { client } = renderWith(<ThemeApplier />, { themeActive: setScopeOnly.result.active as Active });
    await waitFor(() => expectApplied(graphite));
    act(() => client.notify("theme", notification));
    await act(async () => client.setConnected(false));
    expectApplied(paper);
    await act(async () => client.setConnected(true));
    await waitFor(() => expect(client.callsOf("themeGet").length).toBeGreaterThanOrEqual(2));
    // the mock's active theme is still graphite (the notification did not change its state)
    await waitFor(() => expectApplied(graphite));
  });

  it("is mounted by the real App", async () => {
    renderWith(<App />, { themeActive: { id: "paper", scope: "global", theme: paper } as unknown as Active });
    await waitFor(() => expectApplied(paper));
  });
});
