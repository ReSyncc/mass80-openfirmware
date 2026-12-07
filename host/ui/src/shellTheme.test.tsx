import { act, screen, waitFor } from "@testing-library/react";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { App } from "./App";
import { COLOR_KEYS, clearTheme } from "./features/theme/apply";
import type { ResolvedTheme } from "./features/theme/types";
import { NAV } from "./nav";
import { renderWith } from "./test/render";

// The shell wears the active theme: every colour variable the shell's CSS reads is one of the theme's 49 colours,
// and applying each built-in theme through the applier (the one the app mounts) changes the computed value of
// each of them to that theme's colour. Fixtures: docs/contracts/theme/fixtures/resolved_*.json.
const FIXTURES = join(process.cwd(), "../../docs/contracts/theme/fixtures");
const themes = readdirSync(FIXTURES)
  .filter((n) => /^resolved_.*\.json$/.test(n))
  .map((n) => JSON.parse(readFileSync(join(FIXTURES, n), "utf8")) as ResolvedTheme);

const SHELL_CSS = [
  "styles/global.css",
  "App.module.css",
  "components/Sidebar.module.css",
  "components/PageHeader.module.css",
  "components/States.module.css",
  "components/ConfirmDialog.module.css",
  "state/Toasts.module.css",
].map((f) => readFileSync(join(process.cwd(), "src", f), "utf8"));
const referenced = [...new Set(SHELL_CSS.flatMap((css) => [...css.matchAll(/var\(--m80-([a-z0-9-]+)\)/g)].map((m) => m[1]!)))];
// the sidebar chips read `--m80-hue-<hue>` and `-fill` of their item's hue from the TSX; neutral is the aliases
const navHues = [...new Set(NAV.flatMap((s) => s.items.map((i) => i.hue)))].filter((h) => h !== "neutral");
const colourVars = [...new Set([...referenced.filter((k) => COLOR_KEYS.includes(k)), ...navHues.flatMap((h) => [`hue-${h}`, `hue-${h}-fill`])])];
// not in the 49 but defined by tokens.css next to them, derived from them or from `bg`
const derived = referenced.filter((k) => !COLOR_KEYS.includes(k) && /^(on-error|desktop-scrim|hue-neutral.*)$/.test(k));

const computed = (name: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();
afterEach(() => clearTheme());
/** Lets the applier's first `theme.get` finish, so it cannot overwrite what the test applies next. */
const settle = async (client: { callsOf(m: string): unknown[] }) => {
  await waitFor(() => expect(client.callsOf("themeGet").length).toBeGreaterThan(0));
  await act(async () => { await new Promise((r) => setTimeout(r, 30)); });
};

describe("the shell reads only theme colours", () => {
  it("has the five built-in themes to try", () => {
    expect(themes.map((t) => t.id).sort()).toEqual(["ember", "graphite", "midnight", "paper", "slate"]);
  });

  it("reads the neutrals, the accent, the status colours and the hues, and nothing else colour-like", () => {
    for (const k of ["bg-app", "bg-side", "surface", "surface-2", "raise", "line", "track", "text", "text-2", "muted", "off", "accent", "on-accent", "ok", "warn", "error"]) {
      expect(colourVars, k).toContain(k);
    }
    expect(navHues.length).toBeGreaterThanOrEqual(7);
    for (const k of colourVars) expect(COLOR_KEYS, k).toContain(k);
    const unknown = referenced.filter((k) => /^(bg|surface|raise|line|track|text|muted|off|accent|ok|warn|error|hue|on|image|fixed)\b/.test(k))
      .filter((k) => !COLOR_KEYS.includes(k) && !derived.includes(k));
    expect(unknown).toEqual([]);
  });

  it.each(themes.map((t) => [t.id, t] as const))("applying %s through the applier sets what the shell reads", async (_id, theme) => {
    const { client } = renderWith(<App />);
    await screen.findByRole("navigation", { name: "Sections" });
    // the theme feature's root, mounted by the shell, applies a `theme` notification
    await settle(client);
    act(() => client.notify("theme", { active: { theme } }));
    await waitFor(() => expect(document.documentElement.dataset.theme).toBe(theme.id));
    for (const key of colourVars) expect(computed(`--m80-${key}`), `${theme.id} ${key}`).toBe(theme.colors[key]);
    expect(document.documentElement.dataset.theme).toBe(theme.id);
    expect(document.documentElement.getAttribute("data-radius")).toBe(theme.switches.radius);
    expect(document.documentElement.style.colorScheme).toBe(theme.scheme);
  });

  it("changes the shell's variables from one theme to the next", async () => {
    const { client } = renderWith(<App />);
    await screen.findByRole("navigation", { name: "Sections" });
    await settle(client);
    const seen = new Map<string, Set<string>>();
    for (const theme of themes) {
      act(() => client.notify("theme", { active: { theme } }));
      await waitFor(() => expect(document.documentElement.dataset.theme).toBe(theme.id));
      for (const key of ["bg-side", "bg-app", "surface-2", "accent", "text"]) {
        seen.set(key, (seen.get(key) ?? new Set()).add(computed(`--m80-${key}`)));
      }
    }
    for (const [key, values] of seen) expect(values.size, key).toBeGreaterThanOrEqual(4);
  });
});
