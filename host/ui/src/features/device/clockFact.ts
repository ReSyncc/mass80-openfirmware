import type { DeviceClock } from "../../service/types";

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const DAY_S = 86400;

export interface ClockFact {
  /** The value ("Synced 10:12", "Synced 12 Nov", "Kept by the keyboard since its restart", "Not set"). */
  text: string;
  /** "Not set" is drawn muted. */
  muted: boolean;
  /** The drift line under the value, or null. */
  drift: string | null;
}

const pad = (n: number) => String(n).padStart(2, "0");

/** device.md "Clock": the CLOCK fact from the keyboard's INFO `clock`; `now` is the computer's current time (Unix ms). */
export function clockFact(c: DeviceClock, now: number): ClockFact {
  let text: string;
  if (c.state === "synced") {
    if (typeof c.set_ms === "number") {
      const set = new Date(c.set_ms);
      const today = new Date(now);
      const sameDay = set.getFullYear() === today.getFullYear() && set.getMonth() === today.getMonth() && set.getDate() === today.getDate();
      text = sameDay ? `Synced ${pad(set.getHours())}:${pad(set.getMinutes())}` : `Synced ${set.getDate()} ${MONTHS[set.getMonth()]}`;
    } else {
      text = "Synced";
    }
  } else if (c.state === "kept") {
    text = "Kept by the keyboard since its restart";
  } else {
    return { text: "Not set", muted: true, drift: null };
  }
  // The drift line needs both numbers and a span of a day or more (a shorter span says little); it also shows while `kept`.
  let drift: string | null = null;
  if (typeof c.skew_ms === "number" && typeof c.span_s === "number" && c.span_s >= DAY_S) {
    const days = Math.round(c.span_s / DAY_S);
    drift = `Drifted ${(Math.abs(c.skew_ms) / 1000).toFixed(1)} s in ${days === 1 ? "1 day" : `${days} days`}`;
  }
  return { text, muted: false, drift };
}
