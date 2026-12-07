import { ServiceError } from "../../service/errors";
import type { MockOptions, MockServiceClient } from "../../service/mockClient";
import type { DeckClient } from "./client";
import type { ActionType, ButtonCfg, DeckState, IconInfo, LogEntry, TestResult } from "./types";

// This feature's mock state and constructor options, added to the shared mock.
declare module "../../service/mockClient" {
  interface MockOptions {
    deckState?: DeckState;
    /** What `deckActions` answers (default: the seven built-in types, with loose schemas). */
    deckActionTypes?: ActionType[];
    /** The icon library `deckIconsSearch` searches (default: a small built-in list). */
    deckLibrary?: IconInfo[];
    /** The run log, newest first. */
    deckLog?: LogEntry[];
    /** What `deckTest` answers. */
    deckTestResult?: TestResult;
  }
  interface MockServiceClient {
    /** What `deckGet` resolves to; `deckSet` and `deckTest` update it. */
    deckState: DeckState;
    deckActionTypes: ActionType[];
    deckLibrary: IconInfo[];
    /** The run log `deckLog` answers from, newest first; `deckLogClear` empties it. */
    deckEntries: LogEntry[];
    deckTestResult: TestResult;
  }
}

/** `deck.get` before the first `deck.set` (ipc.md): one empty page. */
export const emptyDeck = (): DeckState => ({
  pages: [{ id: "main", name: "Main", cols: 4, rows: 4, buttons: [] }],
  rev: 0,
  delivery: { state: "waiting", message: null },
});

const obj = (required: string[], properties: Record<string, unknown>) => ({ type: "object", required, properties });
const builtins = (): ActionType[] => [
  { id: "command", name: "Run a command", plugin: null, state: "press", params: obj(["program"], { program: { type: "string" } }) },
  { id: "open", name: "Open a file, app or link", plugin: null, state: "press", params: obj(["target"], { target: { type: "string" } }) },
  { id: "hotkey", name: "Press a hotkey", plugin: null, state: "press", params: obj(["keys"], { keys: { type: "array" } }) },
  { id: "media", name: "Press a media key", plugin: null, state: "press", params: obj(["key"], { key: { type: "string" } }) },
  { id: "text", name: "Type text", plugin: null, state: "press", params: obj(["text"], { text: { type: "string" } }) },
  { id: "page", name: "Go to a page", plugin: null, state: "press", params: obj(["page"], { page: { type: "string" } }) },
  { id: "multi", name: "Several steps", plugin: null, state: "press", params: obj(["steps"], { steps: { type: "array" } }) },
] as ActionType[];

const LIBRARY = ["square terminal", "mic off", "play", "lock", "lightbulb", "folder", "clock", "rocket", "volume 2", "globe", "mail", "video"].map(
  (name): IconInfo => ({ id: `lucide/${name.replace(/ /g, "-")}`, name, pack: "lucide" }),
);

// A 1 x 1 white PNG: the mock's stand-in for a rendered icon.
const PNG_1X1 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

/** Mock implementation (tests, browser demo). Every method starts with `m.enter(...)`. */
export function deckMock(m: MockServiceClient, opts: MockOptions): DeckClient {
  m.deckState = opts.deckState ?? emptyDeck();
  m.deckActionTypes = opts.deckActionTypes ?? builtins();
  m.deckLibrary = opts.deckLibrary ?? LIBRARY;
  m.deckEntries = opts.deckLog ?? [];
  m.deckTestResult = opts.deckTestResult ?? { ok: true, result: "ok", detail: "", ms: 12, log: "" };
  return {
    async deckGet() {
      await m.enter("deckGet", []);
      return structuredClone(m.deckState);
    },
    async deckSet(pages) {
      await m.enter("deckSet", [pages]);
      const before = new Map<string, ButtonCfg>(m.deckState.pages.flatMap((p) => p.buttons.map((b) => [b.id, b] as const)));
      const stored = pages.map((p) => ({
        ...p,
        buttons: p.buttons.map((b): ButtonCfg => {
          const old = before.get(b.id);
          const sameAction = old && JSON.stringify(old.action) === JSON.stringify(b.action);
          const imported = !!old?.imported && !!sameAction && b.imported !== false;
          const { imported: _drop, ...rest } = b;
          void _drop;
          return { ...rest, icon: old?.icon ?? null, imported, state: old?.state ?? null };
        }),
      }));
      const changed = JSON.stringify(stored) !== JSON.stringify(m.deckState.pages);
      m.deckState = { ...m.deckState, pages: stored, rev: m.deckState.rev + (changed ? 1 : 0) };
      return structuredClone({ rev: m.deckState.rev, pages: m.deckState.pages });
    },
    async deckActions() {
      await m.enter("deckActions", []);
      return structuredClone({ types: m.deckActionTypes });
    },
    async deckIconsSearch(q, limitArg) {
      await m.enter("deckIconsSearch", limitArg === undefined ? [q] : [q, limitArg]);
      const limit = limitArg ?? 48;
      if (limit < 1 || limit > 200) throw ServiceError.rpc(-32602, "limit must be 1-200", { key: "limit" });
      const words = q.trim().toLowerCase().split(/\s+/).filter(Boolean);
      const hits = m.deckLibrary.filter((i) => words.every((w) => i.name.toLowerCase().includes(w)));
      return { icons: hits.slice(0, limit), total: m.deckLibrary.length, matches: hits.length };
    },
    async deckIconsPreview(src, size) {
      await m.enter("deckIconsPreview", [src, size]);
      return { png_base64: PNG_1X1, tint: src.startsWith("lib:") };
    },
    async deckTest(action, button) {
      await m.enter("deckTest", button === undefined ? [action] : [action, button]);
      if (button !== undefined) {
        m.deckState = {
          ...m.deckState,
          pages: m.deckState.pages.map((p) => ({ ...p, buttons: p.buttons.map((b) => (b.id === button ? { ...b, imported: false } : b)) })),
        };
      }
      return { ...m.deckTestResult };
    },
    async deckLog(limitArg) {
      await m.enter("deckLog", limitArg === undefined ? [] : [limitArg]);
      const limit = limitArg ?? 200;
      return { entries: structuredClone(m.deckEntries.slice(0, limit)) };
    },
    async deckLogClear() {
      await m.enter("deckLogClear", []);
      m.deckEntries = [];
      return {};
    },
  };
}
