import { describe, expect, it } from "vitest";
import get from "../../../../../docs/contracts/home/fixtures/ipc_home_get.json";
import { ServiceError } from "../../service/errors";
import { addStrip, isClockChange, isHome, isUnknownKey, mediaCaption, moveStrip, offendingSelect, removeStrip, saveFailure, setStripKey, statName } from "./logic";
import type { StatKey, Widget } from "./types";

const keys = get.result.stat_keys as StatKey[];
const a: Widget = { kind: "stats", keys: ["cpu", "mem", "cpu_temp"] };
const b: Widget = { kind: "stats", keys: ["gpu", "mem", "gpu_mem"] };

describe("strip edits send the whole list and never change the input", () => {
  it("add appends cpu, mem, cpu_temp", () => {
    expect(addStrip([a])).toEqual([a, a]);
    expect(addStrip([])).toEqual([a]);
  });
  it("move swaps with the neighbour and stays put at the ends", () => {
    const l = [a, b];
    expect(moveStrip(l, 1, -1)).toEqual([b, a]);
    expect(moveStrip(l, 0, 1)).toEqual([b, a]);
    expect(moveStrip(l, 0, -1)).toEqual([a, b]);
    expect(moveStrip(l, 1, 1)).toEqual([a, b]);
    expect(l).toEqual([a, b]);
  });
  it("remove drops one strip; setStripKey changes one value", () => {
    expect(removeStrip([a, b], 0)).toEqual([b]);
    expect(setStripKey([a, b], 1, 2, "gpu_temp")).toEqual([a, { kind: "stats", keys: ["gpu", "mem", "gpu_temp"] }]);
    expect(a.keys).toEqual(["cpu", "mem", "cpu_temp"]);
  });
});

describe("names", () => {
  it("are the Stats page's, with the keyboard's label or the key for one this app does not know", () => {
    expect(keys.map((k) => statName(k.key, keys))).toEqual(["CPU", "GPU active", "Memory", "GPU memory", "CPU temperature", "GPU temperature"]);
    expect(statName("fan", [{ key: "fan", label: "FAN", hue: 2 }])).toBe("FAN");
    expect(statName("fan", keys)).toBe("fan");
  });
});

describe("errors", () => {
  it("a -32602 naming widgets[i].keys[j] marks that select; any other error marks none", () => {
    const e = (code: number, key: unknown) => ServiceError.rpc(code, "x", { key });
    expect(offendingSelect(e(-32602, "widgets[1].keys[2]"))).toEqual({ strip: 1, col: 2 });
    expect(offendingSelect(e(-32602, "widgets[1].kind"))).toBeNull();
    expect(offendingSelect(e(-32602, "widgets"))).toBeNull();
    expect(offendingSelect(e(-32004, "widgets[0].keys[0]"))).toBeNull();
    expect(offendingSelect(new Error("x"))).toBeNull();
  });
  it("the toast reads 'Could not save Home screen: <reason>'", () => {
    expect(saveFailure(ServiceError.rpc(-32000, "x"))).toBe("Could not save Home screen: The keyboard is not connected.");
  });
  it("a -32001 with device_code 4 is a firmware without the key", () => {
    expect(isUnknownKey(ServiceError.rpc(-32001, "x", { device_code: 4 }))).toBe(true);
    expect(isUnknownKey(ServiceError.rpc(-32001, "x", { device_code: 2 }))).toBe(false);
    expect(isUnknownKey(ServiceError.rpc(-32000, "x"))).toBe(false);
  });
});

describe("shapes", () => {
  it("isHome takes the contract's Home and nothing else", () => {
    expect(isHome(get.result)).toBe(true);
    expect(isHome({ media: true })).toBe(false);
    expect(isHome(null)).toBe(false);
  });
  it("isClockChange takes a clock.h12 report that was not refused", () => {
    expect(isClockChange({ key: "clock.h12", value: true, outcome: "ok" })).toBe(true);
    expect(isClockChange({ key: "clock.h12", value: true, outcome: "refused" })).toBe(false);
    expect(isClockChange({ key: "brightness", value: true })).toBe(false);
    expect(isClockChange({ key: "clock.h12", value: 1 })).toBe(false);
  });
  it("the media caption follows the switch", () => {
    expect(mediaCaption(true)).toBe("What plays on this computer shows on Home. Track titles go only to the keyboard.");
    expect(mediaCaption(false)).toBe("Nothing about media is read or sent.");
  });
});
