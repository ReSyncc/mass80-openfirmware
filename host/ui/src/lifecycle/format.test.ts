import { describe, expect, it } from "vitest";
import { clockText, errorMessage, exitText, tildePath, whenText } from "./format";

describe("lifecycle formatting", () => {
  it("whenText: '10:12' today, '13 Nov, 10:12' before", () => {
    const now = new Date(2026, 10, 14, 12, 0).getTime();
    expect(whenText(new Date(2026, 10, 14, 10, 12).getTime(), now)).toBe("10:12");
    expect(whenText(new Date(2026, 10, 13, 10, 12).getTime(), now)).toBe("13 Nov, 10:12");
    expect(whenText(new Date(2026, 10, 14, 9, 5).getTime(), now)).toBe("09:05");
    expect(clockText(new Date(2026, 10, 14, 9, 47).getTime())).toBe("09:47");
  });

  it("exitText: code, signal, and the Windows hex form", () => {
    expect(exitText({ code: 4 }, "macos")).toBe("code 4");
    expect(exitText({ signal: 11, name: "SIGSEGV" }, "linux")).toBe("signal 11 (SIGSEGV)");
    expect(exitText({ code: 3221225477, name: "access violation" }, "windows")).toBe("code 0xC0000005 (access violation)");
    expect(exitText({ code: 3221225477 }, "windows")).toBe("code 3221225477");
  });

  it("tildePath puts '~' for the home folder", () => {
    expect(tildePath("/Users/me/Library/Logs/m80d.log")).toBe("~/Library/Logs/m80d.log");
    expect(tildePath("/home/me/.local/state/m80d.log")).toBe("~/.local/state/m80d.log");
    expect(tildePath("/var/log/m80d.log")).toBe("/var/log/m80d.log");
  });

  it("errorMessage reads a UiError, an Error or a string", () => {
    expect(errorMessage({ kind: "internal", message: "boom" })).toBe("boom");
    expect(errorMessage(new Error("bang"))).toBe("bang");
    expect(errorMessage("plain")).toBe("plain");
    expect(errorMessage(undefined)).toBe("unexpected error");
  });
});
