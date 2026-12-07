import { describe, expect, it } from "vitest";
import { DURATION_LADDER, durationWords, formatSeconds, nextRung, parseDuration, prevRung, stepRungs, unitOf } from "./duration";

describe("duration display", () => {
  it("writes durations as the design does and stops at hours", () => {
    expect(DURATION_LADDER.map(formatSeconds)).toEqual([
      "5 s", "10 s", "15 s", "30 s", "45 s", "1 min", "2 min", "3 min", "5 min", "10 min", "15 min", "20 min", "30 min", "45 min", "1 h", "2 h", "3 h", "6 h", "12 h", "24 h",
    ]);
    expect(formatSeconds(11520)).toBe("3 h 12 min");
    expect(formatSeconds(90000)).toBe("25 h");
    expect(formatSeconds(5400)).toBe("1 h 30 min");
  });

  it("says them in words", () => {
    expect(durationWords(120)).toBe("2 minutes");
    expect(durationWords(5400)).toBe("1 hour 30 minutes");
    expect(durationWords(30)).toBe("30 seconds");
    expect(durationWords(1)).toBe("1 second");
  });
});

describe("duration stepping", () => {
  it("moves to the next and previous rung, from a rung or from between two", () => {
    expect(nextRung(120, 5, 86400)).toBe(180);
    expect(prevRung(120, 5, 86400)).toBe(60);
    expect(nextRung(420, 5, 86400)).toBe(600); // 7 min is kept, plus goes to 10 min
    expect(prevRung(420, 5, 86400)).toBe(300);
  });

  it("clamps to the limits and ends on the limit itself", () => {
    expect(nextRung(3000, 5, 3600)).toBe(3600);
    expect(nextRung(3600, 5, 3600)).toBe(3600);
    expect(prevRung(70, 60, 86400)).toBe(60);
    expect(prevRung(60, 60, 86400)).toBe(60);
    expect(prevRung(100, 90, 86400)).toBe(90); // the linked lower limit is not a rung
    expect(stepRungs(60, 3, 5, 86400)).toBe(300);
    expect(stepRungs(60, -3, 5, 86400)).toBe(15);
    expect(stepRungs(86000, 3, 5, 86400)).toBe(86400);
  });
});

describe("duration typing", () => {
  it.each([
    ["7 min", 60, 420],
    ["90 s", 60, 90],
    ["1 h 30 min", 60, 5400],
    ["1h30m", 60, 5400],
    ["2 hours", 1, 7200],
    ["5", 60, 300],
    ["45", 1, 45],
    ["1.5", 60, 90],
    ["2", 3600, 7200],
  ])("reads %s with a bare unit of %i s as %i s", (text, bare, want) => {
    expect(parseDuration(text, bare)).toBe(want);
  });

  it.each(["", "abc", "1 day", "5 min 3", "0.5 s", "1..2", "-5"])("does not read %j", (text) => {
    expect(parseDuration(text, 60)).toBeNull();
  });

  it("reads a bare number in the unit that is showing", () => {
    expect(unitOf(120)).toBe(60);
    expect(unitOf(7200)).toBe(3600);
    expect(unitOf(30)).toBe(1);
    expect(unitOf(90)).toBe(1);
  });
});
