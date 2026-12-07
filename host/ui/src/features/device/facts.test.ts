import { describe, expect, it } from "vitest";
import { freeMemory, lastStart, portPath, resetWords, shortId } from "./facts";

describe("the Device facts", () => {
  it("the path part of a serial endpoint; no path for any other", () => {
    expect(portPath("serial:///dev/cu.usbmodem1101")).toBe("/dev/cu.usbmodem1101");
    expect(portPath("serial://COM5")).toBe("COM5");
    expect(portPath("auto (usb 303a:4001)")).toBeNull();
    expect(portPath("tcp://127.0.0.1:7880")).toBeNull();
    expect(portPath(undefined)).toBeNull();
  });
  it("reset words and the raw word for an unknown reason", () => {
    expect(resetWords("poweron")).toBe("Power on");
    expect(resetWords("whatever")).toBe("whatever");
  });
  it("Last start and Free memory", () => {
    const ds = { uptime_ms: 183_600_000, heap_free: 182 * 1024, psram_free: 6.1 * 1024 * 1024, sd_total: 0, sd_free: 0, brightness: 1, reset_reason: "sw" };
    expect(lastStart(ds)).toBe("Restarted, 2 d 3 h ago");
    expect(freeMemory(ds)).toBe("heap 182 KB · PSRAM 6.1 MB");
  });
  it("the short id is the last four hex digits, upper case", () => {
    expect(shortId("5e1180007f3a")).toBe("7F3A");
  });
});
