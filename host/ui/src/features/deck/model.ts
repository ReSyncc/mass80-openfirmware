// The draft: pure operations on the pages being edited (nothing is sent until Save), the serialisation to the
// params of `deck.set`, the client-side validation of the design's messages, and the mapping of a -32602 `data.key`
// back to a button and field. No React here.

import { S } from "./strings";
import type { Action, ActionType, ButtonCfg, ButtonSet, JsonSchema, Kind, PageCfg, PageSet } from "./types";

export const MAX_PAGES = 16;
export const MAX_BUTTONS = 36;
export const LABEL_MAX_BYTES = 48;

const encoder = new TextEncoder();
export const byteLength = (s: string) => encoder.encode(s).length;

export const clone = <T,>(v: T): T => structuredClone(v);

// ---- cells ----

/** Buttons in the order the service stores them: (y, x). */
export const sortButtons = (bs: ButtonCfg[]): ButtonCfg[] => [...bs].sort((a, b) => a.y - b.y || a.x - b.x);

export function buttonAt(page: PageCfg, x: number, y: number, ignore: readonly string[] = []): ButtonCfg | undefined {
  return page.buttons.find((b) => !ignore.includes(b.id) && x >= b.x && x < b.x + b.w && y >= b.y && y < b.y + b.h);
}

/** Pages after the first reserve cell (0, 0) for the Back tile. */
export const reservesBack = (pageIndex: number) => pageIndex > 0;

export type Fit = { ok: true } | { ok: false; reason: string };

/** Can `b` (w x h cells) stand with its top-left at (x, y), ignoring the buttons in `ignore`? */
export function fits(
  page: PageCfg,
  pageIndex: number,
  b: Pick<ButtonCfg, "w" | "h" | "label">,
  x: number,
  y: number,
  ignore: readonly string[],
): Fit {
  const label = b.label || S.unnamedButton;
  if (x < 0 || y < 0 || x + b.w > page.cols || y + b.h > page.rows) return { ok: false, reason: S.needsCells(label, b.w, b.h) };
  for (let yy = y; yy < y + b.h; yy++) {
    for (let xx = x; xx < x + b.w; xx++) {
      if (reservesBack(pageIndex) && xx === 0 && yy === 0) return { ok: false, reason: S.backCell };
      if (buttonAt(page, xx, yy, ignore)) return { ok: false, reason: S.needsCells(label, b.w, b.h) };
    }
  }
  return { ok: true };
}

export interface DropPlan {
  fit: Fit;
  /** The button standing in the target cell that would swap places, if any. */
  swapWith: ButtonCfg | null;
  moves: { id: string; x: number; y: number }[];
}

/** Dropping `id` on cell (x, y): moves into an empty cell, or swaps with the button standing there. */
export function planDrop(page: PageCfg, pageIndex: number, id: string, x: number, y: number): DropPlan {
  const a = page.buttons.find((b) => b.id === id)!;
  const occupant = buttonAt(page, x, y, [id]);
  if (!occupant) {
    const fit = fits(page, pageIndex, a, x, y, [id]);
    return { fit, swapWith: null, moves: fit.ok ? [{ id, x, y }] : [] };
  }
  const fa = fits(page, pageIndex, a, occupant.x, occupant.y, [id, occupant.id]);
  if (!fa.ok) return { fit: fa, swapWith: occupant, moves: [] };
  const fb = fits(page, pageIndex, occupant, a.x, a.y, [id, occupant.id]);
  if (!fb.ok) return { fit: fb, swapWith: occupant, moves: [] };
  return {
    fit: { ok: true },
    swapWith: occupant,
    moves: [
      { id, x: occupant.x, y: occupant.y },
      { id: occupant.id, x: a.x, y: a.y },
    ],
  };
}

export function applyMoves(page: PageCfg, moves: DropPlan["moves"]): PageCfg {
  return {
    ...page,
    buttons: sortButtons(
      page.buttons.map((b) => {
        const m = moves.find((mv) => mv.id === b.id);
        return m ? { ...b, x: m.x, y: m.y } : b;
      }),
    ),
  };
}

/** First empty cell, row by row, where a w x h button fits. */
export function firstFreeCell(page: PageCfg, pageIndex: number, w = 1, h = 1): { x: number; y: number } | null {
  for (let y = 0; y < page.rows; y++) {
    for (let x = 0; x < page.cols; x++) {
      if (fits(page, pageIndex, { w, h, label: "" }, x, y, []).ok) return { x, y };
    }
  }
  return null;
}

export const pageIsFull = (page: PageCfg, pageIndex: number) =>
  page.buttons.length >= MAX_BUTTONS || firstFreeCell(page, pageIndex) === null;

/** Does a cols x rows grid hold every button of the page? */
export const gridHolds = (page: PageCfg, cols: number, rows: number) =>
  page.buttons.every((b) => b.x + b.w <= cols && b.y + b.h <= rows);

/** The number of buttons that would not fit a cols x rows grid. */
export const misfits = (page: PageCfg, cols: number, rows: number) =>
  page.buttons.filter((b) => b.x + b.w > cols || b.y + b.h > rows).length;

/** A button id unused anywhere in `pages`. */
export function newButtonId(pages: PageCfg[]): string {
  const used = new Set(pages.flatMap((p) => p.buttons.map((b) => b.id)));
  for (let n = 1; ; n++) if (!used.has(`button-${n}`)) return `button-${n}`;
}

export function newPageId(pages: PageCfg[]): string {
  const used = new Set(pages.map((p) => p.id));
  for (let n = 1; ; n++) if (!used.has(`page-${n}`)) return `page-${n}`;
}

export function blankButton(id: string, x: number, y: number): ButtonCfg {
  return {
    id, x, y, w: 1, h: 1, label: "", hue: 0, bg: null, fg: null, kind: "push", target: null,
    action: null, icon_src: null, icon_fill: false, icon: null, imported: false, state: null,
  };
}

export function blankPage(pages: PageCfg[]): PageCfg {
  return { id: newPageId(pages), name: S.pageName(pages.length + 1), cols: 4, rows: 4, buttons: [] };
}

/** Cuts `s` to at most `max` bytes of UTF-8 on a character boundary. */
export function cutBytes(s: string, max: number): string {
  let out = "";
  for (const ch of s) {
    if (byteLength(out + ch) > max) break;
    out += ch;
  }
  return out;
}

export function duplicateButton(pages: PageCfg[], pageIndex: number, id: string): { pages: PageCfg[]; id: string } | null {
  const page = pages[pageIndex]!;
  const src = page.buttons.find((b) => b.id === id);
  if (!src || page.buttons.length >= MAX_BUTTONS) return null;
  const cell = firstFreeCell(page, pageIndex, src.w, src.h) ?? (src.w * src.h > 1 ? firstFreeCell(page, pageIndex) : null);
  if (!cell) return null;
  const multi = !!firstFreeCell(page, pageIndex, src.w, src.h);
  const copy: ButtonCfg = {
    ...clone(src),
    id: newButtonId(pages),
    x: cell.x,
    y: cell.y,
    w: multi ? src.w : 1,
    h: multi ? src.h : 1,
    label: src.label ? cutBytes(S.copyLabel(src.label), LABEL_MAX_BYTES) : "",
    imported: false,
    icon: null,
    state: null,
  };
  const next = pages.map((p, i) => (i === pageIndex ? { ...p, buttons: sortButtons([...p.buttons, copy]) } : p));
  return { pages: next, id: copy.id };
}

export function updateButton(pages: PageCfg[], id: string, patch: Partial<ButtonCfg>): PageCfg[] {
  return pages.map((p) => (p.buttons.some((b) => b.id === id) ? { ...p, buttons: p.buttons.map((b) => (b.id === id ? { ...b, ...patch } : b)) } : p));
}

export function removeButton(pages: PageCfg[], id: string): PageCfg[] {
  return pages.map((p) => ({ ...p, buttons: p.buttons.filter((b) => b.id !== id) }));
}

export function movePage(pages: PageCfg[], index: number, by: -1 | 1): PageCfg[] {
  const to = index + by;
  if (to < 0 || to >= pages.length) return pages;
  const next = [...pages];
  [next[index], next[to]] = [next[to]!, next[index]!];
  return next;
}

/** Removes a page; folders that opened it lose their target (the validation then asks for a new one). */
export function removePage(pages: PageCfg[], index: number): PageCfg[] {
  const gone = pages[index]!.id;
  return pages
    .filter((_, i) => i !== index)
    .map((p) => ({ ...p, buttons: p.buttons.map((b) => (b.target === gone ? { ...b, target: null } : b)) }));
}

export function findButton(pages: PageCfg[], id: string | null): { page: PageCfg; pageIndex: number; button: ButtonCfg } | null {
  if (!id) return null;
  for (let i = 0; i < pages.length; i++) {
    const b = pages[i]!.buttons.find((x) => x.id === id);
    if (b) return { page: pages[i]!, pageIndex: i, button: b };
  }
  return null;
}

// ---- serialisation ----

/** The params of `deck.set` for the draft: read-only members left out, `imported: false` for each imported button
 *  the person opened in the inspector, buttons in (y, x) order. */
export function toSetParams(pages: PageCfg[], opened: ReadonlySet<string>): PageSet[] {
  return pages.map((p) => ({
    id: p.id,
    name: p.name,
    cols: p.cols,
    rows: p.rows,
    buttons: sortButtons(p.buttons).map((b) => {
      const out: ButtonSet = {
        id: b.id, x: b.x, y: b.y, w: b.w, h: b.h, label: b.label, hue: b.hue, bg: b.bg, fg: b.fg, kind: b.kind,
        target: b.kind === "folder" ? b.target : null,
        action: b.kind === "folder" ? null : b.action,
        icon_src: b.icon_src, icon_fill: b.icon_fill,
      };
      if (b.imported && opened.has(b.id)) out.imported = false;
      return out;
    }),
  }));
}

/** Compares drafts ignoring the read-only members. */
export const draftKey = (pages: PageCfg[]) => JSON.stringify(toSetParams(pages, new Set()));

// ---- validation ----

export type FieldKey = "cell" | "label" | "icon" | "hue" | "kind" | "target" | "action" | "program" | "cwd" | "env" | "args" | "open" | "keys" | "text" | "page" | "steps" | "key" | `param:${string}` | "other";

export interface FieldError {
  buttonId: string;
  field: FieldKey;
  message: string;
  /** For errors inside a multi step: the step index. */
  step?: number;
}

const isBlank = (v: unknown) => typeof v !== "string" || v.trim() === "";

function actionProblems(a: Action, types: ActionType[], step?: number): { field: FieldKey; message: string; step?: number }[] {
  const out: { field: FieldKey; message: string; step?: number }[] = [];
  const p = a.params;
  switch (a.type) {
    case "command":
      if (isBlank(p.program)) out.push({ field: "program", message: S.vNoProgram, step });
      break;
    case "open":
      if (isBlank(p.target)) out.push({ field: "open", message: S.vNoTarget, step });
      break;
    case "hotkey":
      if (!Array.isArray(p.keys) || p.keys.length === 0) out.push({ field: "keys", message: S.vNoShortcut, step });
      break;
    case "text":
      if (typeof p.text !== "string" || p.text === "") out.push({ field: "text", message: S.vNoText, step });
      break;
    case "page":
      if (isBlank(p.page)) out.push({ field: "page", message: S.vNoPage, step });
      break;
    case "multi": {
      const steps = Array.isArray(p.steps) ? (p.steps as Action[]) : [];
      if (steps.length === 0) out.push({ field: "steps", message: S.vNoSteps, step });
      steps.forEach((s, i) => out.push(...actionProblems(s, types, i)));
      break;
    }
    default: {
      const t = types.find((x) => x.id === a.type);
      for (const req of t?.params.required ?? []) {
        const v = p[req];
        if (v === undefined || v === null || v === "") {
          out.push({ field: `param:${req}`, message: S.vRequired(t?.params.properties?.[req]?.title ?? req), step });
        }
      }
    }
  }
  return out;
}

/** The design's client-side validation ("Validation messages"), in page and button order. */
export function validate(pages: PageCfg[], types: ActionType[]): FieldError[] {
  const out: FieldError[] = [];
  pages.forEach((page, pi) => {
    for (const b of sortButtons(page.buttons)) {
      const add = (field: FieldKey, message: string, step?: number) => out.push({ buttonId: b.id, field, message, step });
      if (byteLength(b.label) > LABEL_MAX_BYTES) add("label", S.vLabelLong);
      else if (b.label === "" && !b.icon_src) add("label", S.vNoLabel);
      if (b.kind === "folder") {
        const first = pages[0]?.id;
        if (!b.target || b.target === first || !pages.some((p) => p.id === b.target)) add("target", S.vNoFolderTarget);
      } else if (b.action) {
        for (const pr of actionProblems(b.action, types)) add(pr.field, pr.message, pr.step);
      }
      if (reservesBack(pi) && b.x === 0 && b.y === 0) add("cell", S.backCell);
    }
  });
  return out;
}

// ---- -32602 data.key mapping ----

/** Maps the `data.key` of a `deck.set` error (`pages[1].buttons[2].action.params.program`) to the draft. */
export function mapServerKey(
  key: string,
  reason: string | undefined,
  message: string,
  sent: PageSet[],
): { pageId: string; buttonId: string | null; field: FieldKey; message: string } | null {
  const m = /^pages\[(\d+)\](?:\.buttons\[(\d+)\])?(?:\.(.+))?$/.exec(key);
  if (!m) return null;
  const page = sent[Number(m[1])];
  if (!page) return null;
  const button = m[2] === undefined ? null : page.buttons[Number(m[2])];
  const rest = m[3] ?? "";
  const text = reason === "missing" && rest.startsWith("action") ? S.vPathMissing : message;
  let field: FieldKey = "other";
  if (/^(x|y|w|h|id)$/.test(rest)) field = "cell";
  else if (rest === "label") field = "label";
  else if (rest === "hue" || rest === "bg" || rest === "fg") field = "hue";
  else if (rest.startsWith("icon")) field = "icon";
  else if (rest === "kind") field = "kind";
  else if (rest === "target") field = "target";
  else if (rest === "action.params.program") field = "program";
  else if (rest === "action.params.cwd") field = "cwd";
  else if (rest === "action.params.target") field = "open";
  else if (rest === "action.params.keys") field = "keys";
  else if (rest === "action.params.text") field = "text";
  else if (rest === "action.params.page") field = "page";
  else if (rest.startsWith("action.params.steps")) field = "steps";
  else if (rest.startsWith("action.params.env")) field = "env";
  else if (rest.startsWith("action.params.args")) field = "args";
  else if (rest.startsWith("action.params.")) field = `param:${rest.slice("action.params.".length)}`;
  else if (rest.startsWith("action")) field = "action";
  return { pageId: page.id, buttonId: button ? button.id : null, field, message: text };
}

// ---- actions ----

export const BUILTIN_IDS = ["command", "open", "hotkey", "media", "text", "page", "multi"] as const;

export const MEDIA_KEYS = ["play_pause", "next", "previous", "stop", "volume_up", "volume_down", "mute"];

/** Starting params for a newly chosen action type. */
export function defaultAction(typeId: string, types: ActionType[]): Action {
  switch (typeId) {
    case "command": return { type: typeId, params: { program: "" } };
    case "open": return { type: typeId, params: { target: "" } };
    case "hotkey": return { type: typeId, params: { keys: [] } };
    case "media": return { type: typeId, params: { key: "play_pause" } };
    case "text": return { type: typeId, params: { text: "" } };
    case "page": return { type: typeId, params: { page: "" } };
    case "multi": return { type: typeId, params: { steps: [] } };
  }
  const params: Record<string, unknown> = {};
  const props = types.find((t) => t.id === typeId)?.params.properties ?? {};
  for (const [name, s] of Object.entries(props)) {
    if (s.default !== undefined) params[name] = s.default;
    else if (s.type === "boolean") params[name] = false;
    else if (s.type === "integer" || s.type === "number") params[name] = s.minimum ?? 0;
    else if (s.enum && s.enum.length) params[name] = s.enum[0];
  }
  return { type: typeId, params };
}

const needsQuote = (s: string) => s === "" || /[\s"'\\$`]/.test(s);
const quote = (s: string) => (needsQuote(s) ? `"${s.replace(/(["\\$`])/g, "\\$1")}"` : s);

/** The exact command line of a `command` action: program and each argument, quoted only where it would be unclear. */
export function commandLine(params: Record<string, unknown>): string {
  const args = Array.isArray(params.args) ? (params.args as string[]) : [];
  return [String(params.program ?? ""), ...args].map(quote).join(" ").trim();
}

// ---- hotkeys ----

const MODIFIERS = ["ctrl", "alt", "shift", "meta"] as const;
const MAC_SYMBOL: Record<string, string> = { ctrl: "⌃", alt: "⌥", shift: "⇧", meta: "⌘" };
const WORD: Record<Exclude<Platform, "macos">, Record<string, string>> = {
  windows: { ctrl: "Ctrl", alt: "Alt", shift: "Shift", meta: "Win" },
  linux: { ctrl: "Ctrl", alt: "Alt", shift: "Shift", meta: "Super" },
};
const MAC_WORD: Record<string, string> = { ctrl: "Control", alt: "Option", shift: "Shift", meta: "Command" };
const LONG_NAME: Record<Exclude<Platform, "macos">, Record<string, string>> = {
  windows: { ctrl: "Control", alt: "Alt", shift: "Shift", meta: "Windows" },
  linux: { ctrl: "Control", alt: "Alt", shift: "Shift", meta: "Super" },
};
const KEY_LEGEND: Record<string, string> = {
  space: "Space", tab: "Tab", escape: "Esc", enter: "Enter", backspace: "Backspace", delete: "Delete", left: "←", right: "→", up: "↑", down: "↓",
};

/** Keys in the platform's order: Control, Option, Shift, Command, then the rest as given. */
export function orderKeys(keys: string[]): string[] {
  const mods = MODIFIERS.filter((m) => keys.includes(m));
  return [...mods, ...keys.filter((k) => !(MODIFIERS as readonly string[]).includes(k))];
}

export function keyLegend(key: string, platform: Platform): string {
  if (key in MAC_SYMBOL) return platform === "macos" ? MAC_SYMBOL[key]! : WORD[platform][key]!;
  if (KEY_LEGEND[key]) return KEY_LEGEND[key]!;
  return /^f\d{1,2}$/.test(key) || key.length > 1 ? key.charAt(0).toUpperCase() + key.slice(1) : key.toUpperCase();
}

/** Caps legends (macOS: symbols; Windows and Linux: words, "Win" or "Super"), and the same keys in words for the accessible name. */
export function hotkeyCaps(keys: string[], platform: Platform): { legends: string[]; name: string; joined: string } {
  const ordered = orderKeys(keys);
  const legends = ordered.map((k) => keyLegend(k, platform));
  const names = ordered.map((k) => (k in MAC_SYMBOL ? (platform === "macos" ? MAC_WORD[k]! : LONG_NAME[platform][k]!) : keyLegend(k, platform)));
  return { legends, name: names.join(" "), joined: platform === "macos" ? legends.join("") : legends.join("+") };
}

export type Platform = "macos" | "windows" | "linux";

/** A guess from the web view, used until the lifecycle state (`app.platform`) answers. */
export function detectPlatform(): Platform {
  if (typeof navigator === "undefined") return "macos";
  const s = `${navigator.platform} ${navigator.userAgent}`;
  if (/Mac|iPhone|iPad/.test(s)) return "macos";
  if (/Linux|X11/.test(s) && !/Android/.test(s)) return "linux";
  return /Win/.test(s) ? "windows" : "macos";
}

// ---- misc ----

export const kindWord = (k: Kind) => S.kinds[k].toLowerCase();

/** `0xRRGGBB` as CSS (`#rrggbb`). */
export const cssHex = (n: number) => `#${(n & 0xffffff).toString(16).padStart(6, "0")}`;
export const parseHex = (s: string): number | null => (/^#?[0-9a-fA-F]{6}$/.test(s) ? parseInt(s.replace("#", ""), 16) : null);

export const HUE_VARS = ["neutral", "red", "orange", "yellow", "green", "teal", "blue", "purple", "pink"] as const;

/** Schema helpers for generated plugin forms. */
export type Prop = Omit<JsonSchema, "required"> & { name: string; required: boolean };
export function schemaProps(schema: JsonSchema): Prop[] {
  const req = new Set(schema.required ?? []);
  return Object.entries(schema.properties ?? {}).map(([name, s]) => ({ ...s, name, required: req.has(name) }) as Prop);
}
