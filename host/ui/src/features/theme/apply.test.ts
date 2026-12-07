import { afterEach, describe, expect, it } from "vitest";
import ember from "../../../../../docs/contracts/theme/fixtures/resolved_ember.json";
import graphite from "../../../../../docs/contracts/theme/fixtures/resolved_graphite.json";
import midnight from "../../../../../docs/contracts/theme/fixtures/resolved_midnight.json";
import paper from "../../../../../docs/contracts/theme/fixtures/resolved_paper.json";
import slate from "../../../../../docs/contracts/theme/fixtures/resolved_slate.json";
import { COLOR_KEYS, applyTheme, clearTheme } from "./apply";
import type { ResolvedTheme } from "./types";

const root = document.documentElement;
const inlineVars = () => Array.from(root.style).filter((p) => p.startsWith("--m80-"));
afterEach(() => clearTheme());

describe("COLOR_KEYS", () => {
  it("is the contract's 49 keys in token-id order, for every built-in", () => {
    expect(COLOR_KEYS).toHaveLength(49);
    for (const t of [graphite, slate, midnight, ember, paper]) {
      expect(Object.keys(t.colors)).toEqual([...COLOR_KEYS]);
    }
    expect(COLOR_KEYS.indexOf("hue-red-fill")).toBe(18);
    expect(COLOR_KEYS.indexOf("hue-pink-on")).toBe(48);
  });
});

describe("applyTheme", () => {
  it.each([
    ["graphite", graphite],
    ["paper", paper],
  ])("sets all 49 --m80-<key> properties and the switch attributes for %s", (_, theme) => {
    applyTheme(theme as unknown as ResolvedTheme);
    expect(inlineVars()).toHaveLength(49);
    for (const [key, value] of Object.entries(theme.colors)) {
      expect(root.style.getPropertyValue(`--m80-${key}`)).toBe(value);
    }
    expect(root.dataset.theme).toBe(theme.id);
    expect(root.getAttribute("data-tile")).toBe(theme.switches["tile-style"]);
    expect(root.getAttribute("data-radius")).toBe(theme.switches.radius);
    expect(root.getAttribute("data-bar")).toBe(theme.switches["bar-style"]);
    expect(root.getAttribute("data-typeface")).toBe(theme.switches.typeface);
    expect(root.style.colorScheme).toBe(theme.scheme);
  });

  it("replaces the previous theme and ignores colour keys it does not know", () => {
    applyTheme(graphite as unknown as ResolvedTheme);
    const next = { ...paper, colors: { ...paper.colors, "future-key": paper.colors.bg } } as unknown as ResolvedTheme;
    applyTheme(next);
    expect(inlineVars()).toHaveLength(49);
    expect(root.style.getPropertyValue("--m80-future-key")).toBe("");
    expect(root.style.getPropertyValue("--m80-bg")).toBe(paper.colors.bg);
  });

  it("clearTheme returns to the built-in default: no inline property, no switch attribute", () => {
    applyTheme(paper as unknown as ResolvedTheme);
    clearTheme();
    expect(inlineVars()).toEqual([]);
    for (const a of ["data-theme", "data-tile", "data-radius", "data-bar", "data-typeface"]) {
      expect(root.hasAttribute(a)).toBe(false);
    }
  });
});
