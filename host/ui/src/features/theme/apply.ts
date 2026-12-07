// The runtime theme applier's DOM side (docs/contracts/theme/README.md "Desktop app"): the 49 colours as
// inline custom properties `--m80-<key>` on <html>, and the switches as `data-*` attributes on the same
// element. Radius px values, font families and the neutral hue aliases come from the generated
// `styles/tokens.css`, which keys them off these attributes.
import type { ResolvedTheme } from "./types";

const BASE_KEYS = [
  "bg", "bg-app", "bg-side", "surface", "surface-2", "raise", "line", "track", "text", "text-2", "muted", "off",
  "accent", "on-accent", "ok", "warn", "error",
] as const;
const HUES = ["red", "orange", "yellow", "green", "teal", "blue", "purple", "pink"] as const;

/** `COLOR_KEYS` of the theme contract, in token-id order (append-only there). 49 entries. */
export const COLOR_KEYS: readonly string[] = [
  ...BASE_KEYS,
  ...HUES.flatMap((h) => [`hue-${h}`, `hue-${h}-fill`, `hue-${h}-edge`, `hue-${h}-on`]),
];

/** data attribute -> switch member. */
const SWITCH_ATTRS: readonly (readonly [string, "tile-style" | "radius" | "bar-style" | "typeface"])[] = [
  ["data-tile", "tile-style"],
  ["data-radius", "radius"],
  ["data-bar", "bar-style"],
  ["data-typeface", "typeface"],
];

const isColour = (v: unknown): v is string => typeof v === "string" && v.length === 7 && v.startsWith("#");

/** The inline custom properties for a theme: `--m80-<key>` for every known colour key it carries. */
export function themeVars(theme: ResolvedTheme): Record<string, string> {
  const vars: Record<string, string> = {};
  for (const key of COLOR_KEYS) {
    const v = theme.colors?.[key];
    if (isColour(v)) vars[`--m80-${key}`] = v;
  }
  return vars;
}

/** The attributes for a theme: `data-theme` and one per switch (missing switches are left out). */
export function themeAttrs(theme: ResolvedTheme): Record<string, string> {
  const attrs: Record<string, string> = { "data-theme": theme.id };
  for (const [attr, key] of SWITCH_ATTRS) {
    const v = theme.switches?.[key];
    if (typeof v === "string") attrs[attr] = v;
  }
  return attrs;
}

/** Applies `theme` to <html> (or `root`). Colours the theme lacks are removed, so nothing stale stays. */
export function applyTheme(theme: ResolvedTheme, root: HTMLElement = document.documentElement): void {
  const vars = themeVars(theme);
  for (const key of COLOR_KEYS) {
    const name = `--m80-${key}`;
    if (name in vars) root.style.setProperty(name, vars[name]!);
    else root.style.removeProperty(name);
  }
  const attrs = themeAttrs(theme);
  for (const attr of ["data-theme", ...SWITCH_ATTRS.map(([a]) => a)]) {
    if (attr in attrs) root.setAttribute(attr, attrs[attr]!);
    else root.removeAttribute(attr);
  }
  root.style.colorScheme = theme.scheme;
}

/** Back to the built-in default (`tokens.css` `:root`, graphite). */
export function clearTheme(root: HTMLElement = document.documentElement): void {
  for (const key of COLOR_KEYS) root.style.removeProperty(`--m80-${key}`);
  for (const attr of ["data-theme", ...SWITCH_ATTRS.map(([a]) => a)]) root.removeAttribute(attr);
  root.style.removeProperty("color-scheme");
}
