import { describe, expect, it } from "vitest";
import get from "../../../../../docs/contracts/home/fixtures/ipc_home_get.json";
import getDefault from "../../../../../docs/contracts/home/fixtures/ipc_home_get_default.json";
import notification from "../../../../../docs/contracts/home/fixtures/ipc_home_notification.json";
import setFx from "../../../../../docs/contracts/home/fixtures/ipc_home_set.json";
import errorCount from "../../../../../docs/contracts/home/fixtures/ipc_home_set_error_count.json";
import errorKey from "../../../../../docs/contracts/home/fixtures/ipc_home_set_error_key.json";
import mediaOff from "../../../../../docs/contracts/home/fixtures/ipc_home_set_media_off.json";
import type { ServiceError } from "../../service/errors";
import { MockServiceClient, type MockOptions } from "../../service/mockClient";
import { DEMO_HOME } from "./demo";
import type { Home, HomeSet } from "./types";

const as = <T,>(v: unknown) => v as T;
const rejection = async (p: Promise<unknown>) => (await p.then(() => null, (e: unknown) => e)) as ServiceError;
const errorOf = (fx: { error: { code: number; data: unknown } }) => ({ code: fx.error.code, data: fx.error.data });
const home = (fx: { result: unknown }) => as<Home>(fx.result);
const withHome = (fx: { result: unknown }): MockOptions => ({ homeState: home(fx) });
const notifications = (m: MockServiceClient) => {
  const got: unknown[] = [];
  m.subscribe((e) => e.type === "notification" && e.method === "home" && got.push(e.params));
  return got;
};

// The mock answers the contract's examples (docs/contracts/home/fixtures/), so the panel's tests and the browser demo run
// against the shapes the real service sends.
describe("the mock answers the contract's fixtures", () => {
  it("home.get: the default (media on, no strips) and the one-strip state", async () => {
    expect(await new MockServiceClient().homeGet()).toEqual(getDefault.result);
    expect(await new MockServiceClient(withHome(get)).homeGet()).toEqual(get.result);
    expect(DEMO_HOME).toEqual(get.result);
  });

  it("home.set {widgets} answers ipc_home_set.json's result and notifies ipc_home_notification.json", async () => {
    const m = new MockServiceClient();
    const got = notifications(m);
    expect(await m.homeSet(as<HomeSet>(setFx.params))).toEqual(setFx.result);
    expect(got).toEqual([notification]);
  });

  it("home.set {media: false} answers ipc_home_set_media_off.json's result", async () => {
    const m = new MockServiceClient(withHome(get));
    expect(await m.homeSet(mediaOff.params)).toEqual(mediaOff.result);
  });

  it("home.set with the current values changes nothing and sends no notification", async () => {
    const m = new MockServiceClient(withHome(get));
    const got = notifications(m);
    expect(await m.homeSet({ media: true, widgets: get.result.widgets as never })).toEqual(get.result);
    expect(got).toEqual([]);
  });

  it("the two sound switches are set by home.set and kept by the other members", async () => {
    const m = new MockServiceClient(withHome(get));
    const r = await m.homeSet({ sound: false, sound_level: false });
    expect([r.sound, r.sound_level, r.media, r.widgets]).toEqual([false, false, true, get.result.widgets]);
  });

  it("refuses a fourth widget (ipc_home_set_error_count.json)", async () => {
    const e = await rejection(new MockServiceClient().homeSet(as<HomeSet>(errorCount.params)));
    expect({ code: e.code, data: e.data }).toEqual(errorOf(errorCount));
    expect(e.message).toBe(errorCount.error.message);
  });

  it("refuses an unknown stat key naming its place (ipc_home_set_error_key.json)", async () => {
    const e = await rejection(new MockServiceClient().homeSet(as<HomeSet>(errorKey.params)));
    expect({ code: e.code, data: e.data }).toEqual(errorOf(errorKey));
    expect(e.message).toBe(errorKey.error.message);
  });

  it("refuses the rest of ipc.md's -32602 cases and leaves the state alone", async () => {
    const m = new MockServiceClient(withHome(get));
    const key = async (p: unknown) => ((await rejection(m.homeSet(as<HomeSet>(p)))).data as { key: string }).key;
    expect(await key({})).toBe("params");
    expect(await key({ media: 1 })).toBe("media");
    expect(await key({ sound: "yes" })).toBe("sound");
    expect(await key({ sound_level: null })).toBe("sound_level");
    expect(await key({ widgets: "x" })).toBe("widgets");
    expect(await key({ widgets: [{ kind: "timer", keys: ["cpu", "mem", "gpu"] }] })).toBe("widgets[0].kind");
    expect(await key({ widgets: [{ kind: "stats", keys: ["cpu", "mem"] }] })).toBe("widgets[0].keys");
    expect(await key({ widgets: [get.result.widgets[0], { kind: "stats", keys: ["cpu", "mem", "net"] }] })).toBe("widgets[1].keys[2]");
    expect(await m.homeGet()).toEqual(get.result);
  });

  it("an older client's clock_12h alone changes nothing and returns Home (clock contract N1)", async () => {
    const m = new MockServiceClient(withHome(get));
    const got = notifications(m);
    expect(await m.homeSet({ clock_12h: true } as never)).toEqual(get.result);
    expect(got).toEqual([]);
  });

  it("homeComputerName answers the profile's name", async () => {
    expect(await new MockServiceClient().homeComputerName()).toBe("Studio Mac");
  });
});
