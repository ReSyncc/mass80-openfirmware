import { ServiceError } from "../../service/errors";
import type { MockOptions, MockServiceClient } from "../../service/mockClient";
import type { HomeClient } from "./client";
import type { Home, HomeSet, Widget } from "./types";
import getDefault from "../../../../../docs/contracts/home/fixtures/ipc_home_get_default.json";

// This feature's mock state and constructor option, added to the shared mock.
declare module "../../service/mockClient" {
  interface MockOptions {
    /** What `home.get` answers (default: the contract's `ipc_home_get_default.json`: media on, no strips). */
    homeState?: Home;
  }
  interface MockServiceClient {
    /** What `homeGet` resolves to; `homeSet` changes it as the service would. */
    homeState: Home;
  }
}

const bad = (key: string, message: string) => ServiceError.rpc(-32602, message, { key });

/** The refusals of ipc.md "Errors" for `home.set`, on `home.set`'s params; returns the widgets when given. */
function check(p: HomeSet, home: Home): Widget[] | undefined {
  const o = p as Record<string, unknown>;
  const known = ["media", "widgets", "sound", "sound_level"];
  // An older client's `clock_12h` is ignored: alone it changes nothing (clock contract N1).
  if (!known.some((k) => k in o) && !("clock_12h" in o)) throw bad("params", "at least one member is needed");
  for (const k of ["media", "sound", "sound_level"]) if (k in o && typeof o[k] !== "boolean") throw bad(k, `${k} must be a bool`);
  if (!("widgets" in o)) return undefined;
  const w = o.widgets;
  if (!Array.isArray(w)) throw bad("widgets", "widgets must be a list");
  if (w.length > 3) throw bad("widgets", "at most 3 widgets");
  const keys = new Set(home.stat_keys.map((s) => s.key));
  w.forEach((e: unknown, i) => {
    const kind = (e as { kind?: unknown } | null)?.kind;
    const k = (e as { keys?: unknown } | null)?.keys;
    if (kind !== "stats") throw bad(`widgets[${i}].kind`, "kind must be stats");
    if (!Array.isArray(k) || k.length !== 3) throw bad(`widgets[${i}].keys`, "keys must be exactly 3");
    k.forEach((key: unknown, j) => {
      if (typeof key !== "string" || !keys.has(key)) throw bad(`widgets[${i}].keys[${j}]`, `unknown stat key ${JSON.stringify(key)}`);
    });
  });
  return w as Widget[];
}

/**
 * Mock implementation (tests, browser demo). Every method starts with `m.enter(...)`. `homeSet` applies the
 * validation of `ipc.md` and, when the result differs, sends the `home` notification, as the service does.
 */
export function homeMock(m: MockServiceClient, opts: MockOptions): HomeClient {
  m.homeState = structuredClone(opts.homeState ?? (getDefault.result as unknown as Home));
  return {
    async homeGet() {
      await m.enter("homeGet", []);
      return structuredClone(m.homeState);
    },
    async homeSet(params) {
      await m.enter("homeSet", [params]);
      const widgets = check(params, m.homeState);
      const next: Home = { ...m.homeState };
      if (params.media !== undefined) next.media = params.media;
      if (params.sound !== undefined) next.sound = params.sound;
      if (params.sound_level !== undefined) next.sound_level = params.sound_level;
      if (widgets) next.widgets = structuredClone(widgets);
      if (JSON.stringify(next) !== JSON.stringify(m.homeState)) {
        m.homeState = next;
        m.notify("home", structuredClone(next));
      }
      return structuredClone(m.homeState);
    },
    async homeComputerName() {
      await m.enter("homeComputerName", []);
      try {
        return (await m.profileGet()).name || null;
      } catch {
        return null;
      }
    },
  };
}
