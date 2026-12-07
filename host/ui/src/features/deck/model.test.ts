import { describe, expect, it } from "vitest";
import {
  applyMoves, commandLine, cutBytes, defaultAction, draftKey, duplicateButton, firstFreeCell, gridHolds, hotkeyCaps,
  mapServerKey, misfits, movePage, pageIsFull, planDrop, removePage, toSetParams, validate,
} from "./model";
import { actionTypes, fixture, getResult, pluginTypes } from "./testing";
import type { ButtonCfg, PageCfg } from "./types";

const pages = () => getResult().pages;
const main = () => pages()[0]!;

describe("drops", () => {
  it("moves into an empty cell", () => {
    const p = planDrop(main(), 0, "mute", 0, 2);
    expect(p.fit).toEqual({ ok: true });
    expect(p.moves).toEqual([{ id: "mute", x: 0, y: 2 }]);
  });

  it("swaps with the button standing in the target cell", () => {
    const p = planDrop(main(), 0, "mute", 1, 0);
    expect(p.swapWith?.id).toBe("term");
    expect(p.moves).toEqual([{ id: "mute", x: 1, y: 0 }, { id: "term", x: 0, y: 0 }]);
    const next = applyMoves(main(), p.moves);
    expect(next.buttons.find((b) => b.id === "mute")).toMatchObject({ x: 1, y: 0 });
    expect(next.buttons.find((b) => b.id === "term")).toMatchObject({ x: 0, y: 0 });
  });

  it("names an unlabelled button 'Button' in the invalid-drop reason", () => {
    const page = main();
    page.buttons.find((b) => b.id === "deploy")!.label = "";
    expect(planDrop(page, 0, "deploy", 3, 1).fit).toEqual({ ok: false, reason: "Button needs 2 by 1 cells." });
  });

  it("refuses a span whose footprint is not free, naming the cells it needs", () => {
    const p = planDrop(main(), 0, "deploy", 3, 1);
    expect(p.fit).toEqual({ ok: false, reason: "Deploy needs 2 by 1 cells." });
    expect(p.moves).toEqual([]);
  });

  it("lets a span use cells freed by the swap", () => {
    // Deploy (2 x 1 at 0,1) onto Mute (0,0): Deploy would need (0,0) and (1,0), where Term stands.
    expect(planDrop(main(), 0, "deploy", 0, 0).fit.ok).toBe(false);
    // Moving it down one row is free.
    expect(planDrop(main(), 0, "deploy", 0, 2).fit.ok).toBe(true);
  });

  it("never covers the Back tile of a page after the first", () => {
    const media = pages()[1]!;
    const p = planDrop(media, 1, "play", 0, 0);
    expect(p.fit.ok).toBe(false);
  });
});

describe("cells and grid size", () => {
  it("finds the first empty cell, row by row, and skips Back", () => {
    expect(firstFreeCell(main(), 0)).toEqual({ x: 3, y: 1 });
    expect(firstFreeCell(pages()[1]!, 1)).toEqual({ x: 3, y: 0 });
    expect(firstFreeCell({ ...main(), buttons: [] }, 1)).toEqual({ x: 1, y: 0 });
  });

  it("knows when a page is full", () => {
    const one: PageCfg = { id: "p", name: "P", cols: 1, rows: 1, buttons: [{ ...main().buttons[0]!, x: 0, y: 0 }] };
    expect(pageIsFull(one, 0)).toBe(true);
    expect(pageIsFull(main(), 0)).toBe(false);
  });

  it("disables sizes that would not fit the buttons", () => {
    expect(gridHolds(main(), 3, 3)).toBe(false);
    expect(misfits(main(), 3, 3)).toBe(2); // Lock (column 4) and More (row 4, column 4)
    expect(gridHolds(main(), 4, 4)).toBe(true);
  });

  it("duplicates into the next empty cell as '<Label> copy', never imported", () => {
    const r = duplicateButton(pages(), 0, "mute")!;
    const copy = r.pages[0]!.buttons.find((b) => b.id === r.id)!;
    expect(copy).toMatchObject({ x: 3, y: 1, label: "Mute copy", imported: false });
    expect(copy.action).toEqual(main().buttons[0]!.action);
  });

  it("cuts a label to 48 bytes on a character boundary", () => {
    expect(cutBytes("é".repeat(30), 48)).toBe("é".repeat(24));
  });
});

describe("pages", () => {
  it("reorders and deletes; a folder loses the deleted target", () => {
    expect(movePage(pages(), 0, 1).map((p) => p.id)).toEqual(["media", "main"]);
    expect(movePage(pages(), 0, -1).map((p) => p.id)).toEqual(["main", "media"]);
    const after = removePage(pages(), 1);
    expect(after.map((p) => p.id)).toEqual(["main"]);
    expect(after[0]!.buttons.find((b) => b.id === "more")!.target).toBeNull();
  });
});

describe("deck.set params", () => {
  it("equals ipc_deck_set.json for the same edit (term renamed Shell)", () => {
    const set = fixture("ipc_deck_set");
    const draft = pages();
    draft[0]!.buttons.find((b) => b.id === "term")!.label = "Shell";
    expect(toSetParams(draft, new Set())).toEqual(set.params.pages);
  });

  it("sends imported:false exactly for imported buttons that were opened", () => {
    const imp = fixture("ipc_deck_get_imported").result.pages as PageCfg[];
    const out = toSetParams(imp, new Set(["mute", "more"]));
    const flat = out.flatMap((p) => p.buttons);
    expect(flat.filter((b) => b.imported === false).map((b) => b.id)).toEqual(["mute"]); // "more" is not imported
  });

  it("orders buttons by (y, x) and drops the read-only members", () => {
    const draft = pages();
    draft[0]!.buttons.reverse();
    const out = toSetParams(draft, new Set());
    expect(out[0]!.buttons.map((b) => b.id)).toEqual(["mute", "term", "lights", "lock", "deploy", "cover", "more"]);
    expect(Object.keys(out[0]!.buttons[0]!)).not.toContain("icon");
    expect(draftKey(pages())).toBe(draftKey(pages()));
  });
});

describe("validation messages (design: quick-actions.md)", () => {
  const types = actionTypes();
  const one = (patch: Partial<ButtonCfg>, extra: PageCfg[] = []) => {
    const base: ButtonCfg = { ...main().buttons[0]!, ...patch };
    return validate([{ ...main(), buttons: [base] }, ...extra], types).map((e) => e.message);
  };
  it("label and icon", () => {
    expect(one({ label: "", icon_src: null })).toEqual(["Give the button a label or an icon."]);
    expect(one({ label: "", icon_src: "lib:lucide/play" })).toEqual([]);
    expect(one({ label: "x".repeat(49) })).toEqual(["Use a shorter label."]);
    expect(one({ label: "é".repeat(25) })).toEqual(["Use a shorter label."]);
  });
  it("each action type", () => {
    const a = (type: string, params: Record<string, unknown>) => one({ action: { type, params } });
    expect(a("command", { program: "" })).toEqual(["Choose the program to run."]);
    expect(a("open", { target: " " })).toEqual(["Choose what to open."]);
    expect(a("hotkey", { keys: [] })).toEqual(["Record a shortcut."]);
    expect(a("text", { text: "" })).toEqual(["Type the text to send."]);
    expect(a("page", { page: "" })).toEqual(["Choose a page."]);
    expect(a("multi", { steps: [] })).toEqual(["Add at least one step."]);
    expect(a("multi", { steps: [{ type: "command", params: { program: "" } }] })).toEqual(["Choose the program to run."]);
    expect(a("media", { key: "mute" })).toEqual([]);
  });
  it("folders need a target other than the first page", () => {
    const f = { kind: "folder" as const, action: null };
    const media: PageCfg = { id: "media", name: "Media", cols: 4, rows: 4, buttons: [] };
    expect(one({ ...f, target: null }, [media])).toEqual(["Choose the page this folder opens."]);
    expect(one({ ...f, target: "main" }, [media])).toEqual(["Choose the page this folder opens."]);
    expect(one({ ...f, target: "media" }, [media])).toEqual([]);
  });
  it("required fields of a plugin type", () => {
    const weather = pluginTypes().find((t) => t.id === "weather.refresh")!;
    const e = validate([{ ...main(), buttons: [{ ...main().buttons[0]!, action: { type: "weather.refresh", params: {} } }] }], [weather]);
    expect(e.map((x) => x.message)).toEqual(["City is required."]);
  });
  it("the first cell of a later page is Back", () => {
    const media: PageCfg = { id: "media", name: "Media", cols: 4, rows: 4, buttons: [{ ...main().buttons[0]!, x: 0, y: 0 }] };
    expect(validate([main(), media], types).map((e) => e.message)).toContain("That cell is the Back tile.");
  });
});

describe("-32602 data.key mapping (fixtures/ipc_deck_set_error_*.json)", () => {
  const sent = toSetParams(pages(), new Set());
  for (const [name, field, button, page] of [
    ["hue", "hue", "lights", "main"],
    ["program", "program", "term", "main"],
    ["overlap", "cell", "cover", "main"],
    ["back", "cell", "play", "media"],
  ] as const) {
    it(`${name}: lands on ${button}'s ${field}`, () => {
      const e = fixture(`ipc_deck_set_error_${name}`).error;
      const m = mapServerKey(e.data.key, e.data.reason, e.message, sent);
      expect(m).toMatchObject({ field, buttonId: button, pageId: page, message: e.message });
    });
  }
  it("says 'That path does not exist.' for reason missing", () => {
    const m = mapServerKey("pages[0].buttons[1].action.params.program", "missing", "msg", sent);
    expect(m?.message).toBe("That path does not exist.");
  });
  it("page-level keys have no button; unknown keys map to nothing", () => {
    expect(mapServerKey("pages[1].name", undefined, "bad", sent)).toMatchObject({ pageId: "media", buttonId: null });
    expect(mapServerKey("limit", undefined, "bad", sent)).toBeNull();
  });
});

describe("actions", () => {
  it("builds the exact command line, quoting only where it is unclear", () => {
    expect(commandLine({ program: "/usr/bin/open", args: ["-a", "Terminal"] })).toBe("/usr/bin/open -a Terminal");
    expect(commandLine({ program: "/bin/sh", args: ["-c", "echo nope >&2; exit 1", ""] })).toBe('/bin/sh -c "echo nope >&2; exit 1" ""');
  });
  it("starts each type with params that validate as 'empty'", () => {
    expect(defaultAction("command", [])).toEqual({ type: "command", params: { program: "" } });
    expect(defaultAction("media", [])).toEqual({ type: "media", params: { key: "play_pause" } });
    const w = pluginTypes().find((t) => t.id === "weather.refresh")!;
    expect(defaultAction("weather.refresh", [w]).params).toEqual({ units: "metric", every_min: 5, alerts: false });
  });
  it("draws hotkeys in the platform's order and symbols", () => {
    expect(hotkeyCaps(["m", "meta", "shift"], "macos")).toEqual({ legends: ["⇧", "⌘", "M"], name: "Shift Command M", joined: "⇧⌘M" });
    expect(hotkeyCaps(["m", "meta", "shift", "ctrl", "alt"], "windows")).toMatchObject({ legends: ["Ctrl", "Alt", "Shift", "Win", "M"], joined: "Ctrl+Alt+Shift+Win+M" });
    expect(hotkeyCaps(["m", "meta"], "linux")).toEqual({ legends: ["Super", "M"], name: "Super M", joined: "Super+M" });
    expect(hotkeyCaps(["escape"], "macos").legends).toEqual(["Esc"]);
  });
});
