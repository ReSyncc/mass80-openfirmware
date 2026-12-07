// The Showing now panel's words (overview.md "Display wording" and "Further states"): the state line, its dot and the
// sentence under it, from `power.get`.
import { formatElapsed, formatSettingDuration } from "../../service/units";
import { whyPhrase } from "../power/policy";
import type { DisplayInfo, OverrideInfo, Policy } from "../power/types";

export type Dot = "ok" | "off";

export interface ShowingWords {
  dot: Dot;
  line: string;
  /** Plain text of the sentence; `override` sentences carry the countdown in `time` (set in Geist Mono). */
  sentence: string | null;
  /** A part of `sentence` to set in Geist Mono (the override countdown). */
  mono?: string;
}

const lowerFirst = (s: string) => (s ? s[0]!.toLowerCase() + s.slice(1) : s);

/** "Off: <reason>" from the `why` wording of the Display & Sleep page, lower case, no full stop. */
export function offReason(why: string): string {
  return lowerFirst(whyPhrase(why));
}

export function showingWords(display: DisplayInfo | null, policy: Policy, override: OverrideInfo | null, now: number): ShowingWords {
  if (!display) return { dot: "off", line: "Not connected", sentence: null };
  const line = (() => {
    switch (display.state) {
      case "on":
        return { dot: "ok" as Dot, text: display.why === "host_active" ? "On: you are active" : display.why === "touch" ? "On: the screen was touched" : "On" };
      case "dim":
        return { dot: "off" as Dot, text: "Dimmed: no activity" };
      case "off":
        return { dot: "off" as Dot, text: `Off: ${offReason(display.why)}` };
      case "ambient":
        return { dot: "off" as Dot, text: "Ambient clock" };
    }
  })();
  // An override running: the sentence says so.
  if (override?.mode === "awake") {
    if (override.until_ms === null) return { dot: line.dot, line: line.text, sentence: "Kept awake until you cancel." };
    const left = Math.max(0, Math.ceil((override.until_ms - now) / 60_000)) * 60;
    const t = formatElapsed(left);
    return { dot: line.dot, line: line.text, sentence: `Kept awake for another ${t}.`, mono: t };
  }
  if (override?.mode === "sleep") return { dot: line.dot, line: line.text, sentence: "Asleep until the next touch or activity." };
  const dim = formatSettingDuration(policy.dim_after_s);
  const off = formatSettingDuration(policy.off_after_s);
  const sentence = (() => {
    switch (display.state) {
      case "on":
        return policy.always_on_clock
          ? `The screen dims after ${dim} without activity and shows the clock after ${off}.`
          : `The screen dims after ${dim} without activity and turns off after ${off}.`;
      case "dim":
        return `It turns off after ${off} without activity.`;
      case "off":
        return "A touch or activity on the computer wakes it.";
      case "ambient":
        return "The dim clock moves every 30 seconds to protect the screen.";
    }
  })();
  return { dot: line.dot, line: line.text, sentence };
}

/** "Home", "Stats": the page name with a capital first letter. */
export const pageName = (page: string): string => page.charAt(0).toUpperCase() + page.slice(1);
