// Wire types of the `deck.*` IPC methods (docs/contracts/deck/ipc.md "Types").

export type Kind = "push" | "toggle" | "folder";

/** `{"type": text, "params": object}` (README "Action types"). */
export interface Action {
  type: string;
  params: Record<string, unknown>;
}

/** `"lib:<icon id>"`, `"img:<sha256 hex>"`, or (in `deck.set` / `deck.icons.preview` only) an absolute local path. */
export type IconSrc = string;

export interface ButtonState {
  on?: boolean;
  label?: string;
  hue?: number;
  badge?: string;
  progress?: number;
}

export interface ButtonCfg {
  id: string;
  x: number;
  y: number;
  w: number;
  h: number;
  label: string;
  hue: number;
  bg: number | null;
  fg: number | null;
  kind: Kind;
  target: string | null;
  action: Action | null;
  icon_src: IconSrc | null;
  icon_fill: boolean;
  /** Read-only: the SHA-256 of the rendered icon file. */
  icon: string | null;
  /** Read-only, except that `false` in `deck.set` confirms an imported button. */
  imported: boolean;
  /** Read-only live state. */
  state: ButtonState | null;
}

export interface PageCfg {
  id: string;
  name: string;
  cols: number;
  rows: number;
  buttons: ButtonCfg[];
}

/** A button as `deck.set` takes it: the read-only members are left out (`imported: false` only to confirm). */
export interface ButtonSet {
  id: string;
  x: number;
  y: number;
  w: number;
  h: number;
  label: string;
  hue: number;
  bg: number | null;
  fg: number | null;
  kind: Kind;
  target: string | null;
  action: Action | null;
  icon_src: IconSrc | null;
  icon_fill: boolean;
  imported?: false;
}

export interface PageSet {
  id: string;
  name: string;
  cols: number;
  rows: number;
  buttons: ButtonSet[];
}

export type DeliveryState = "delivered" | "sending" | "waiting" | "unsupported" | "failed";
export interface Delivery {
  state: DeliveryState;
  message: string | null;
}

/** Result of `deck.get`. */
export interface DeckState {
  pages: PageCfg[];
  rev: number;
  delivery: Delivery;
}

export interface DeckSetResult {
  rev: number;
  pages: PageCfg[];
}

export interface ActionType {
  id: string;
  name: string;
  plugin: string | null;
  /** JSON-Schema of `params`; plugin types use only the form subset. */
  params: JsonSchema;
  state: "press" | "reported";
}

export interface JsonSchema {
  type?: string;
  title?: string;
  description?: string;
  default?: unknown;
  enum?: unknown[];
  minimum?: number;
  maximum?: number;
  maxLength?: number;
  required?: string[];
  properties?: Record<string, JsonSchema>;
}

export interface IconInfo {
  id: string;
  name: string;
  pack: string;
}
export interface IconSearchResult {
  icons: IconInfo[];
  total: number;
  matches: number;
}
export interface IconPreview {
  png_base64: string;
  tint: boolean;
}

export type RunResult = "ok" | "failed" | "refused";
export interface TestResult {
  ok: boolean;
  result: RunResult;
  detail: string;
  ms: number | null;
  log: string;
}

export interface LogEntry {
  t_ms: number;
  button: string | null;
  label: string;
  page: string | null;
  action: Action | null;
  source: "press" | "long" | "test";
  ok: boolean;
  result: RunResult;
  detail: string;
  ms: number | null;
}

/** Params of a `deck` notification: exactly one member. */
export type DeckNotification =
  | { rev: number }
  | { delivery: Delivery }
  | { result: LogEntry }
  | { state: { button: string; state: ButtonState | null } }
  | { input: { page: string; button: string; ev: string; press: number } }
  | { log_cleared: true };
