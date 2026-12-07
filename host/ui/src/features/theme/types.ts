// Wire types of the `theme.*` IPC methods (docs/contracts/theme/ipc.md).

export type Scope = "global" | "this_computer";

export interface ThemeSwitches {
  "tile-style": "glyph" | "tinted";
  radius: "sharp" | "soft" | "round";
  "bar-style": "segmented" | "solid";
  typeface: "geist" | "alexandria";
}

/** The resolved theme (`fixtures/resolved_<id>.json`): 49 snapped colours keyed by `COLOR_KEYS`. */
export interface ResolvedTheme {
  format: 1;
  id: string;
  name: string;
  scheme: "dark" | "light";
  switches: ThemeSwitches;
  colors: Record<string, string>;
  "default-wallpaper": string | null;
}

/** The theme source object (format 1). The page never reads into it. */
export type ThemeSource = Record<string, unknown>;

export interface Problem {
  rule: string;
  keys: string[];
  message: string;
}

export interface Active {
  id: string;
  scope: Scope;
  theme: ResolvedTheme;
}

export interface ThemeInfo {
  id: string;
  name: string;
  scheme: "dark" | "light";
  builtin: boolean;
  on_keyboard: boolean;
  /** Null exactly when `errors` is not empty. */
  theme: ResolvedTheme | null;
  errors: Problem[];
}

export interface ThemeList {
  themes: ThemeInfo[];
}

export interface ThemeGetResult {
  id: string;
  builtin: boolean;
  source: ThemeSource;
  theme: ResolvedTheme | null;
  errors: Problem[];
  active: Active;
  /**
   * The id each slot holds as stored; `this_computer` is null while that slot was never set (gaps1 row 7).
   * Absent from a service before it: no `slot` parameter then.
   */
  slots?: ThemeSlots;
}

export interface ThemeSlots {
  global: string;
  this_computer: string | null;
}

export interface ThemeSetParams {
  id?: string;
  scope?: Scope;
  /** Sets that slot's theme without switching the scope (gaps1 row 7); never together with `scope`. */
  slot?: Scope;
}

export interface ThemeValidateResult {
  valid: boolean;
  errors: Problem[];
  theme: ResolvedTheme | null;
}

/** Params of a `theme` notification: exactly one member. */
export type ThemeNotification = { active: Active } | { themes: ThemeInfo[] };
