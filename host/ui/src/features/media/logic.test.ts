import { describe, expect, it } from "vitest";
import get from "../../../../../docs/contracts/media/fixtures/ipc_media_get.json";
import getCan from "../../../../../docs/contracts/media/fixtures/ipc_media_get_can.json";
import getOff from "../../../../../docs/contracts/media/fixtures/ipc_media_get_off.json";
import getTransport from "../../../../../docs/contracts/media/fixtures/ipc_media_get_transport.json";
import getUnavailable from "../../../../../docs/contracts/media/fixtures/ipc_media_get_unavailable.json";
import { ServiceError } from "../../service/errors";
import { capabilityLine, commandFailure, commandOn, coverHash, labelOf, messageTail, rowText, showsRow } from "./logic";
import type { Media } from "./types";

const m = (fx: { result: unknown }) => fx.result as Media;

describe("capabilityLine", () => {
  it("full, transport, unavailable, off and unknown", () => {
    expect(capabilityLine(m(get))).toEqual({ pill: { label: "Works here", tone: "ok" }, sentence: "Now playing works on this computer." });
    expect(capabilityLine(m(getTransport)).pill).toEqual({ label: "Buttons only", tone: "warn" });
    expect(capabilityLine(m(getUnavailable)).pill).toEqual({ label: "Not available", tone: "off" });
    expect(capabilityLine(m(getOff))).toEqual({ pill: { label: "Off", tone: "off" }, sentence: "Media is off for this computer. Turn it on in Home screen." });
    const unknown = { ...m(get), capability: { level: "unknown", reason: "off", message: null, source: "macos" } } as Media;
    expect(capabilityLine(unknown)).toEqual({ pill: null, sentence: "Loading…" });
  });

  it("lower-cases the message's first letter and drops its full stop; copes with no message", () => {
    expect(messageTail("No reader here.")).toBe("no reader here");
    expect(messageTail("macOS refused it")).toBe("macOS refused it");
    expect(messageTail(null)).toBeNull();
    const t = { ...m(getTransport), capability: { ...m(getTransport).capability, message: null } };
    expect(capabilityLine(t).sentence).toBe("Only the app's name and the buttons work here.");
  });
});

describe("row and buttons", () => {
  it("shows the row only with media on and a working source", () => {
    expect([get, getTransport, getCan].map((f) => showsRow(m(f)))).toEqual([true, true, true]);
    expect([getOff, getUnavailable].map((f) => showsRow(m(f)))).toEqual([false, false]);
  });

  it("title and artist, the app's name when the title is missing, nothing when idle", () => {
    expect(rowText(m(get))).toEqual({ title: "Weightless", artist: "Marconi Union" });
    expect(rowText(m(getTransport))).toEqual({ title: "Spotify", artist: null });
    expect(rowText({ ...m(get), now: null })).toEqual({ title: null, artist: null });
  });

  it("buttons: off when idle or absent, per `can` otherwise", () => {
    expect(commandOn(m(get), "next")).toBe(true);
    expect(commandOn({ ...m(get), now: null }, "next")).toBe(false);
    expect(commandOn({ ...m(get), form: "absent" }, "next")).toBe(false);
    expect([commandOn(m(getCan), "previous"), commandOn(m(getCan), "play_pause"), commandOn(m(getCan), "next")]).toEqual([false, true, false]);
  });

  it("the cover hash only with full capability, media on and artwork", () => {
    expect(coverHash(m(get))).toBe(get.result.now.artwork.cover);
    expect(coverHash(m(getCan))).toBeNull();
    expect(coverHash(m(getTransport))).toBeNull();
    expect(coverHash(m(getOff))).toBeNull();
  });

  it("names Play or Pause by the state", () => {
    expect([labelOf("play_pause", true), labelOf("play_pause", false), labelOf("play_pause", null), labelOf("previous", true)]).toEqual(["Pause", "Play", "Play", "Previous"]);
  });
});

describe("commandFailure", () => {
  it("maps the reasons and codes of the design", () => {
    const f = (code: number, data?: unknown) => commandFailure("Next", ServiceError.rpc(code, "msg", data));
    expect(f(-32602, { reason: "nothing_playing" })).toBe("Next failed: nothing is playing");
    expect(f(-32602, { reason: "not_supported" })).toBe("Next failed: the player does not allow it");
    expect(f(-32602, { reason: "refused" })).toBe("Next failed: the player refused");
    expect(f(-32602, { reason: "off" })).toBe("Next failed: media is off");
    expect(f(-32602, { reason: "other" })).toBe("Next failed: msg");
    expect(f(-32002)).toBe("Next failed: no reply");
    expect(f(-32003)).toBe("Next failed: not available on this computer");
    expect(commandFailure("Next", ServiceError.serviceDown())).toBe("Next failed: The m80d service is not running.");
  });
});
