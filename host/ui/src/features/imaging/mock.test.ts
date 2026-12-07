import { describe, expect, it } from "vitest";
import add from "../../../../../docs/contracts/imaging/fixtures/ipc_imaging_add.json";
import addCrop from "../../../../../docs/contracts/imaging/fixtures/ipc_imaging_add_error_crop.json";
import addStarter from "../../../../../docs/contracts/imaging/fixtures/ipc_imaging_add_starter.json";
import addUnsupported from "../../../../../docs/contracts/imaging/fixtures/ipc_imaging_add_error_unsupported.json";
import get from "../../../../../docs/contracts/imaging/fixtures/ipc_imaging_get.json";
import getDefault from "../../../../../docs/contracts/imaging/fixtures/ipc_imaging_get_default.json";
import getSlot from "../../../../../docs/contracts/imaging/fixtures/ipc_imaging_get_slot.json";
import image from "../../../../../docs/contracts/imaging/fixtures/ipc_imaging_image.json";
import notification from "../../../../../docs/contracts/imaging/fixtures/ipc_imaging_notification.json";
import remove from "../../../../../docs/contracts/imaging/fixtures/ipc_imaging_remove.json";
import set from "../../../../../docs/contracts/imaging/fixtures/ipc_imaging_set.json";
import setScope from "../../../../../docs/contracts/imaging/fixtures/ipc_imaging_set_scope.json";
import setSlot from "../../../../../docs/contracts/imaging/fixtures/ipc_imaging_set_slot.json";
import setSlotError from "../../../../../docs/contracts/imaging/fixtures/ipc_imaging_set_slot_error.json";
import setUnknown from "../../../../../docs/contracts/imaging/fixtures/ipc_imaging_set_error_unknown.json";
import { ServiceError } from "../../service/errors";
import { MockServiceClient } from "../../service/mockClient";
import type { AddParams, Wallpapers } from "./types";

const as = <T,>(v: unknown) => v as T;
const rejection = async (p: Promise<unknown>) => (await p.then(() => null, (e: unknown) => e)) as ServiceError;
const errorOf = (fx: { error: { code: number; data: unknown } }) => ({ code: fx.error.code, data: fx.error.data });

// The mock service answers the contract's examples (docs/contracts/imaging/fixtures/), so the panel's tests and the
// browser demo run against the shapes the real service sends.
describe("the mock answers the contract's fixtures", () => {
  it("imaging.get, the default list, and a slot read while this computer uses its own", async () => {
    expect(await new MockServiceClient().imagingGet()).toEqual(get.result);
    expect(await new MockServiceClient({ imagingState: as<Wallpapers>(getDefault.result) }).imagingGet()).toEqual(getDefault.result);
    const own = new MockServiceClient({ imagingState: as<Wallpapers>(setScope.result), imagingOther: as<Wallpapers>(getSlot.result) });
    expect(await own.imagingGet()).toEqual(setScope.result);
    expect(await own.imagingGet("global")).toEqual(getSlot.result);
  });

  it("imaging.set (reorder and rotate, one notification), a scope switch and a slot edit", async () => {
    const m = new MockServiceClient();
    const seen: unknown[] = [];
    m.subscribe((e) => e.type === "notification" && e.method === "imaging" && seen.push(e.params));
    expect(await m.imagingSet(as(set.params))).toEqual(set.result);
    expect(seen).toEqual([notification]);

    const s = new MockServiceClient();
    expect(await s.imagingSet(as(setScope.params))).toEqual(setScope.result);

    const own = new MockServiceClient({ imagingState: as<Wallpapers>(setScope.result), imagingOther: as<Wallpapers>(getSlot.result) });
    const own$: unknown[] = [];
    own.subscribe((e) => e.type === "notification" && own$.push(e));
    expect(await own.imagingSet(as(setSlot.params))).toEqual(setSlot.result);
    expect(own$).toEqual([]); // the inactive slot: no notification
    expect(await own.imagingGet()).toEqual(setScope.result); // this computer's own list is unchanged
  });

  it("imaging.add of a starter and of a picture, imaging.remove", async () => {
    expect(await new MockServiceClient().imagingAdd(as(addStarter.params))).toEqual(addStarter.result);
    const a = await new MockServiceClient().imagingAdd(as<AddParams>(add.params));
    expect(a.id).toMatch(/^[0-9a-f]{16}$/);
    expect(a.state.wallpapers.map((w) => [w.name, w.starter])).toEqual([["Contour", true], ["Lake at dusk", false], ["Field", false]]);
    expect(a.state.wallpapers[2]!.id).toBe(a.id);
    expect(await new MockServiceClient().imagingRemove(as(remove.params))).toEqual(remove.result);
  });

  it("imaging.image and imaging.inspect", async () => {
    const m = new MockServiceClient();
    expect(await m.imagingImage("contour", 128)).toEqual(image.result);
    expect((await m.imagingImage("contour", 64)).w).toBe(64);
    expect((await m.imagingInspect("/Users/me/Pictures/field.jpg")).preview.w).toBe(448);
  });

  it("refuses as the service does (code and data)", async () => {
    const m = new MockServiceClient();
    for (const [call, fx] of [
      [() => m.imagingAdd(as(addUnsupported.params)), addUnsupported],
      [() => m.imagingAdd(as(addCrop.params)), addCrop],
      [() => m.imagingSet(as(setUnknown.params)), setUnknown],
      [() => m.imagingSet(as(setSlotError.params)), setSlotError],
    ] as const) {
      const e = await rejection(call());
      expect({ code: e.code, data: e.data }).toEqual(errorOf(fx));
    }
    expect((await rejection(m.imagingInspect("/p/scan.tiff"))).data).toEqual({ key: "path", reason: "unsupported" });
    expect((await rejection(m.imagingRemove({ id: "nope" }))).data).toEqual({ key: "id", reason: "unknown" });
    expect((await rejection(m.imagingSet({ rotate_s: 30 }))).data).toEqual({ key: "rotate_s" });
    expect((await rejection(m.imagingSet({ wallpapers: ["contour", "contour"] }))).data).toEqual({ key: "wallpapers[1]", reason: "duplicate" });
    expect((await rejection(m.imagingGet("nowhere" as never))).data).toEqual({ key: "slot" });
  });

  it("copies this computer's slot at the first global edit, not at the scope switch", async () => {
    const m = new MockServiceClient();
    await m.imagingSet({ scope: "this_computer" });
    expect(m.imagingSim.this_computer).toBeNull(); // switched, never written: still reads as the shared list
    await m.imagingSet({ slot: "global", wallpapers: ["fold"] });
    expect(m.imagingSim.this_computer!.ids).toEqual(["contour", "c3530fdc473fe032"]);
    expect((await m.imagingGet()).wallpapers.map((w) => w.id)).toEqual(["contour", "c3530fdc473fe032"]);
  });
});
