import { describe, expect, it } from "vitest";
import artwork from "../../../../../docs/contracts/media/fixtures/ipc_media_artwork.json";
import artworkError from "../../../../../docs/contracts/media/fixtures/ipc_media_artwork_error.json";
import commandError from "../../../../../docs/contracts/media/fixtures/ipc_media_command_error.json";
import notSupported from "../../../../../docs/contracts/media/fixtures/ipc_media_command_not_supported_error.json";
import get from "../../../../../docs/contracts/media/fixtures/ipc_media_get.json";
import getCan from "../../../../../docs/contracts/media/fixtures/ipc_media_get_can.json";
import getOff from "../../../../../docs/contracts/media/fixtures/ipc_media_get_off.json";
import getTransport from "../../../../../docs/contracts/media/fixtures/ipc_media_get_transport.json";
import getUnavailable from "../../../../../docs/contracts/media/fixtures/ipc_media_get_unavailable.json";
import { ServiceError } from "../../service/errors";
import { MockServiceClient } from "../../service/mockClient";
import type { Media } from "./types";

const as = <T,>(v: unknown) => v as T;
const rejection = async (p: Promise<unknown>) => (await p.then(() => null, (e: unknown) => e)) as ServiceError;
const errorOf = (fx: { error: { code: number; data: unknown } }) => ({ code: fx.error.code, data: fx.error.data });

// The mock answers the contract's examples (docs/contracts/media/fixtures/), so the panel's tests and the browser demo
// run against the shapes the real service sends.
describe("the mock answers the contract's fixtures", () => {
  it("media.get in each state", async () => {
    expect(await new MockServiceClient().mediaGet()).toEqual(get.result);
    for (const fx of [getCan, getOff, getTransport, getUnavailable]) {
      expect(await new MockServiceClient({ mediaState: as<Media>(fx.result) }).mediaGet()).toEqual(fx.result);
    }
  });

  it("media.artwork answers the contract's PNG and refuses a track without artwork", async () => {
    expect(await new MockServiceClient().mediaArtwork("cover", 84)).toEqual(artwork.result);
    const none = new MockServiceClient({ mediaState: as<Media>(getCan.result) });
    const e = await rejection(none.mediaArtwork("cover", 84));
    expect({ code: e.code, data: e.data }).toEqual(errorOf(artworkError));
  });

  it("media.command ok flips play/pause and answers {}", async () => {
    const m = new MockServiceClient();
    expect(await m.mediaCommand("next")).toEqual({});
    expect(await m.mediaCommand("play_pause")).toEqual({});
    expect((await m.mediaGet()).now?.playing).toBe(false);
  });

  it("media.command refusals use the contract's codes and reasons", async () => {
    const idle = new MockServiceClient({ mediaState: { ...as<Media>(get.result), form: "absent", now: null } });
    const e1 = await rejection(idle.mediaCommand("play_pause"));
    expect({ code: e1.code, data: e1.data }).toEqual(errorOf(commandError));
    const can = new MockServiceClient({ mediaState: as<Media>(getCan.result) });
    const e2 = await rejection(can.mediaCommand("next"));
    expect({ code: e2.code, data: e2.data }).toEqual(errorOf(notSupported));
    const off = new MockServiceClient({ mediaState: as<Media>(getOff.result) });
    expect((await rejection(off.mediaCommand("next"))).data).toEqual({ key: "cmd", reason: "off" });
    const un = new MockServiceClient({ mediaState: as<Media>(getUnavailable.result) });
    const e3 = await rejection(un.mediaCommand("next"));
    expect(e3.code).toBe(-32003);
    expect(e3.data).toEqual({ reason: getUnavailable.result.capability.reason });
  });

  it("records calls and honours fail()", async () => {
    const m = new MockServiceClient();
    m.fail("mediaGet", ServiceError.serviceDown());
    expect((await rejection(m.mediaGet())).kind).toBe("service_down");
    await m.mediaCommand("previous");
    expect(m.callsOf("mediaCommand")).toEqual([["previous"]]);
  });
});
