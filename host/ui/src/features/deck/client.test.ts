import { describe, expect, it, vi } from "vitest";
import { MockServiceClient } from "../../service/mockClient";
import type { Transport } from "../../service/transport";
import { deckClient, deckProfileName } from "./client";
import { fixture } from "./testing";

function transport(result: unknown = {}) {
  const rpc = vi.fn(async () => result);
  const t: Transport = { rpc: rpc as Transport["rpc"], command: () => Promise.reject(new Error("unused")) };
  return { t, rpc };
}

describe("the deck client calls the wire methods through the generic passthrough", () => {
  const cases: [string, (c: ReturnType<typeof deckClient>) => Promise<unknown>, unknown[]][] = [
    ["deckGet", (c) => c.deckGet(), ["deck.get"]],
    ["deckSet", (c) => c.deckSet(fixture("ipc_deck_set").params.pages), ["deck.set", fixture("ipc_deck_set").params]],
    ["deckActions", (c) => c.deckActions(), ["deck.actions"]],
    ["deckIconsSearch", (c) => c.deckIconsSearch("vol", 15), ["deck.icons.search", { q: "vol", limit: 15 }]],
    ["deckIconsSearch without limit", (c) => c.deckIconsSearch("vol"), ["deck.icons.search", { q: "vol" }]],
    ["deckIconsPreview", (c) => c.deckIconsPreview("lib:lucide/play", 40), ["deck.icons.preview", { src: "lib:lucide/play", size: 40 }]],
    ["deckTest", (c) => c.deckTest(fixture("ipc_deck_test").params.action, "term"), ["deck.test", fixture("ipc_deck_test").params]],
    ["deckTest without a button", (c) => c.deckTest(fixture("ipc_deck_test_failed").params.action), ["deck.test", fixture("ipc_deck_test_failed").params]],
    ["deckLog", (c) => c.deckLog(200), ["deck.log", { limit: 200 }]],
    ["deckLog without a limit", (c) => c.deckLog(), ["deck.log", undefined]],
    ["deckLogClear", (c) => c.deckLogClear(), ["deck.log_clear"]],
  ];
  for (const [name, call, want] of cases) {
    it(name, async () => {
      const { t, rpc } = transport();
      await call(deckClient(t));
      expect(rpc.mock.calls[0]).toEqual(want.length === 1 ? want : want);
    });
  }
});

describe("deckProfileName", () => {
  it("is profile.get's name", async () => {
    expect(await deckProfileName(new MockServiceClient())).toBe("Studio Mac");
  });
  it("is null when the profile cannot be read", async () => {
    expect(await deckProfileName({ profileGet: () => Promise.reject(new Error("down")) })).toBeNull();
  });
});

describe("the mock keeps to the contract's rules for deck.set", () => {
  it("increments rev only when something changed and keeps the imported mark unless confirmed", async () => {
    const imported = fixture("ipc_deck_get_imported").result;
    const c = new MockServiceClient({ deckState: imported });
    const strip = (b: Record<string, unknown>) => Object.fromEntries(Object.entries(b).filter(([k]) => !["icon", "imported", "state"].includes(k)));
    const same = imported.pages.map((p: { buttons: Record<string, unknown>[] }) => ({ ...p, buttons: p.buttons.map(strip) }));
    const r1 = await c.deckSet(same);
    expect(r1.rev).toBe(imported.rev); // unchanged
    expect(r1.pages[0]!.buttons.every((b: { id: string; imported: boolean }) => b.imported === (b.id !== "more"))).toBe(true);
    same[0].buttons[0].imported = false;
    const r2 = await c.deckSet(same);
    expect(r2.pages[0]!.buttons[0]!.imported).toBe(false);
  });
});
