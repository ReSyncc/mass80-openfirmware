import { describe, expect, it } from "vitest";
import { ServiceError, describeError, toServiceError } from "./errors";
import {
  DASH,
  celsiusFromTenths,
  formatMemory,
  formatStorage,
  formatDuration,
  formatElapsed,
  formatSettingDuration,
  formatMhz,
  formatPercent,
  formatRate,
  formatTemp,
  formatUtcOffset,
  percentFromTenths,
  ratio,
} from "./units";

describe("units", () => {
  it("converts percent x10", () => {
    expect(percentFromTenths(584)).toBe(58.4);
    expect(formatPercent(584)).toBe("58.4%");
    expect(formatPercent(1000)).toBe("100.0%");
    expect(formatPercent(0)).toBe("0.0%");
  });
  it("converts temperature x10 incl. negatives", () => {
    expect(celsiusFromTenths(563)).toBe(56.3);
    expect(formatTemp(563)).toBe("56.3 °C");
    expect(formatTemp(-52)).toBe("-5.2 °C");
  });
  it("formats memory, bytes, rates, clock", () => {
    expect(formatRate(1059)).toBe("1 KB/s");
    expect(formatMhz(3228)).toBe("3.23 GHz");
    expect(formatMhz(800)).toBe("800 MHz");
  });
  it("storage sizes are decimal and written KB / MB / GB (wording.md)", () => {
    expect(formatStorage(12)).toBe("12 B");
    expect(formatStorage(999)).toBe("999 B");
    expect(formatStorage(2_000)).toBe("2 KB");
    expect(formatStorage(182_000)).toBe("182 KB");
    expect(formatStorage(1_572_864)).toBe("1.6 MB");
    expect(formatStorage(2_600_000)).toBe("2.6 MB");
    expect(formatStorage(31_914_983_424)).toBe("31.9 GB");
    expect(formatStorage(1_000_000_000)).toBe("1.0 GB");
    expect(formatStorage(999_960_000)).toBe("1.0 GB"); // rounds up into the next unit, never "1000.0 MB"
    expect(formatStorage(999_999)).toBe("1.0 MB");
    expect(formatStorage(8_589_934_592)).not.toMatch(/i/);
  });
  it("memory sizes are binary but written the same way", () => {
    expect(formatMemory(512 * 1024)).toBe("512 KB");
    expect(formatMemory(6.1 * 1024 * 1024)).toBe("6.1 MB");
    expect(formatMemory(8_589_934_592)).toBe("8.0 GB");
    expect(formatMemory(27958 * 1024 * 1024)).toBe("27.3 GB");
    expect(formatMemory(1024 ** 3)).toBe("1.0 GB");
    expect(formatMemory(1000 ** 3)).toBe("953.7 MB");
  });
  it("renders missing values as a dash", () => {
    for (const f of [formatPercent, formatTemp, formatMemory, formatStorage, formatRate, formatMhz, formatDuration]) {
      expect(f(undefined)).toBe(DASH);
      expect(f(null)).toBe(DASH);
    }
    expect(percentFromTenths(undefined)).toBeNull();
    expect(formatPercent(Number.NaN)).toBe(DASH);
  });
  it("formats durations as the two largest units (wording.md)", () => {
    expect(formatDuration(5_000)).toBe("5 s");
    expect(formatDuration(45_000)).toBe("45 s");
    expect(formatDuration(125_000)).toBe("2 min 5 s");
    expect(formatDuration(720_000)).toBe("12 min");
    expect(formatDuration(3_700_000)).toBe("1 h 1 min");
    expect(formatDuration((3 * 3600 + 12 * 60) * 1000)).toBe("3 h 12 min");
    expect(formatDuration(3 * 3600 * 1000)).toBe("3 h");
    expect(formatDuration(90_000_000)).toBe("1 d 1 h");
    expect(formatDuration((2 * 86400 + 3 * 3600) * 1000)).toBe("2 d 3 h");
    expect(formatDuration(2 * 86400 * 1000)).toBe("2 d");
    expect(formatElapsed(0)).toBe("0 s");
  });
  it("formats a length of time in a setting up to hours, never days (wording.md)", () => {
    expect(formatSettingDuration(300)).toBe("5 min");
    expect(formatSettingDuration(3600)).toBe("1 h");
    expect(formatSettingDuration(5400)).toBe("1 h 30 min");
    expect(formatSettingDuration(86400)).toBe("24 h");
    expect(formatSettingDuration(172800)).toBe("48 h");
    expect(formatSettingDuration(5)).toBe("5 s");
    expect(formatElapsed(86400)).toBe("1 d");
  });
  it("computes ratios safely", () => {
    expect(ratio(1, 4)).toBe(0.25);
    expect(ratio(5, 4)).toBe(1);
    expect(ratio(1, 0)).toBeNull();
    expect(ratio(null, 4)).toBeNull();
  });
  it("formats UTC offsets", () => {
    expect(formatUtcOffset(-420)).toBe("UTC-07:00");
    expect(formatUtcOffset(330)).toBe("UTC+05:30");
  });
});

describe("errors", () => {
  it("maps Rust UiError objects", () => {
    const e = toServiceError({ kind: "rpc", code: -32001, message: "m", data: { device_code: 4 } });
    expect(e).toBeInstanceOf(ServiceError);
    expect(e.code).toBe(-32001);
    expect(toServiceError({ kind: "service_down", message: "x" }).kind).toBe("service_down");
    expect(toServiceError(new Error("boom")).message).toBe("boom");
    expect(toServiceError("str").kind).toBe("internal");
  });
  it("describes errors for humans", () => {
    expect(describeError(ServiceError.serviceDown())).toMatch(/not running/);
    expect(describeError(ServiceError.rpc(-32000, "x"))).toMatch(/not connected/);
    expect(describeError(ServiceError.rpc(-32001, "x", { device_msg: "no space" }))).toContain("no space");
    expect(describeError(ServiceError.rpc(-32005, "bad manifest"))).toContain("bad manifest");
    expect(describeError(ServiceError.rpc(-32006, "x"))).toMatch(/lost/);
    expect(describeError(ServiceError.rpc(-1, "odd"))).toBe("odd");
  });
});
