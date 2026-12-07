import type { DisplayStateName, OnLock, PartialPolicy, Policy, UserInfo } from "./types";
import { formatElapsed, formatSettingDuration } from "../../service/units";

export type DurationKey = "dim_after_s" | "off_after_s" | "touch_awake_s" | "static_limit_s";

/** Ranges of the channel's policy map (docs/contracts/power/channel.md). */
export const DURATION_RANGES: Record<DurationKey, { min: number; max: number }> = {
  dim_after_s: { min: 5, max: 86400 },
  off_after_s: { min: 5, max: 86400 }, // and >= dim_after_s
  touch_awake_s: { min: 5, max: 3600 },
  static_limit_s: { min: 60, max: 86400 },
};
/** The keyboard-wide key behind "Without a computer" (docs/contracts/clock/ipc.md). */
export const UNLINKED_KEY = "power.unlinked_off_s";
export const DIM_LEVEL_RANGE = { min: 1, max: 100 };
export const ON_LOCK_VALUES: readonly OnLock[] = ["off", "dim", "stay"];

export const DEFAULT_POLICY: Policy = {
  dim_after_s: 120,
  off_after_s: 300,
  dim_level: 15,
  on_lock: "off",
  wake_on_touch: true,
  touch_awake_s: 30,
  always_on_clock: false,
  pixel_shift: true,
  static_limit_s: 600,
};

export type Unit = "s" | "min" | "h";
export const UNIT_SECONDS: Record<Unit, number> = { s: 1, min: 60, h: 3600 };
export const UNIT_LABEL: Record<Unit, string> = { s: "seconds", min: "minutes", h: "hours" };

/** The most natural unit for a number of seconds (the largest that divides it evenly). */
export function bestUnit(seconds: number): Unit {
  if (seconds >= 3600 && seconds % 3600 === 0) return "h";
  if (seconds >= 60 && seconds % 60 === 0) return "min";
  return "s";
}

export function toDraft(seconds: number): { text: string; unit: Unit } {
  const unit = bestUnit(seconds);
  return { text: String(seconds / UNIT_SECONDS[unit]), unit };
}

/** Seconds for a typed amount and unit, or null when it is not a whole number of seconds. */
export function parseSeconds(text: string, unit: Unit): number | null {
  if (text.trim() === "") return null;
  const n = Number(text);
  if (!Number.isFinite(n)) return null;
  const s = n * UNIT_SECONDS[unit];
  const r = Math.round(s);
  return Math.abs(s - r) < 1e-6 ? r : null;
}

export function rangeText(key: DurationKey): string {
  const r = DURATION_RANGES[key];
  return `${formatSettingDuration(r.min)} to ${formatSettingDuration(r.max)}`;
}

export const DISPLAY_LABEL: Record<DisplayStateName, string> = {
  on: "On",
  dim: "Dimmed",
  off: "Off",
  ambient: "Ambient clock",
};

const WHY: Record<string, string> = {
  boot: "The keyboard just started.",
  host_active: "You are using the computer.",
  host_idle: "The computer reports no activity.",
  host_display_off: "The computer turned its own display off.",
  host_locked: "The computer is locked.",
  host_suspending: "The computer is going to sleep.",
  touch: "The screen was touched.",
  timer: "The idle timer ran out.",
  usb_suspend: "The computer suspended the USB connection.",
  usb_resume: "The computer resumed the USB connection.",
  host_lost: "The computer stopped responding, so the keyboard follows its own timers.",
  override: "A manual override is in effect.",
  static_watchdog: "The picture had not changed for too long, so the screen protector took over.",
};
export function whyText(why: string): string {
  return WHY[why] ?? `Reason: ${why}.`;
}

/** One final full stop dropped: a detail line in Recent, a state line (wording.md: a fragment has no full stop). */
export const noFullStop = (s: string): string => s.replace(/(?<!\.)\.$/, "");

/** `whyText` as a line without its full stop ("The screen was touched"). */
export const whyPhrase = (why: string): string => noFullStop(whyText(why));

export function userText(u: UserInfo): string {
  switch (u.state) {
    case "active":
      return "Active";
    case "idle":
      return `Idle for ${formatElapsed(u.idle_s)}`;
    case "display_off":
      return "Computer display is off";
    case "locked":
      return "Locked";
    case "suspending":
      return "Going to sleep";
  }
}

/** The first violated rule of a partial policy, as `{key, msg}`; null when valid. Mirrors the service. */
export function validatePolicy(p: PartialPolicy, base: Policy): { key: keyof Policy; msg: string } | null {
  for (const k of Object.keys(DURATION_RANGES) as DurationKey[]) {
    const v = p[k];
    if (v === undefined) continue;
    const { min, max } = DURATION_RANGES[k];
    if (!Number.isInteger(v) || v < min || v > max) return { key: k, msg: `must be ${rangeText(k)}` };
  }
  if (p.dim_level !== undefined && (!Number.isInteger(p.dim_level) || p.dim_level < DIM_LEVEL_RANGE.min || p.dim_level > DIM_LEVEL_RANGE.max)) {
    return { key: "dim_level", msg: "must be 1 to 100" };
  }
  if (p.on_lock !== undefined && !ON_LOCK_VALUES.includes(p.on_lock)) return { key: "on_lock", msg: "unknown value" };
  if ("brightness" in p) {
    const b = p.brightness;
    if (b !== null && b !== undefined && (!Number.isInteger(b) || b < 0 || b > 100)) {
      return { key: "brightness", msg: "must be 0 to 100" };
    }
  }
  const dim = p.dim_after_s ?? base.dim_after_s;
  const off = p.off_after_s ?? base.off_after_s;
  if (off < dim) return { key: "off_after_s", msg: "must not be shorter than dim_after_s" };
  return null;
}
