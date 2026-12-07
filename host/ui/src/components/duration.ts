import { formatSettingDuration } from "../service/units";

/** The ladder of the stepper (design/components/desktop/stepper.md), in seconds: 5 s up to 24 h. */
export const DURATION_LADDER: readonly number[] = [
  5, 10, 15, 30, 45, 60, 120, 180, 300, 600, 900, 1200, 1800, 2700, 3600, 7200, 10800, 21600, 43200, 86400,
];

/** The value as the stepper shows it: "30 s", "2 min", "1 h 30 min" (settings stop at hours). */
export const formatSeconds = formatSettingDuration;

/** The next rung above `value` within the limits; the upper limit itself when no rung is left; `value` at the limit. */
export function nextRung(value: number, lowest: number, max: number, rungs: readonly number[] = DURATION_LADDER): number {
  if (value >= max) return max;
  const up = rungs.find((r) => r > value && r <= max);
  return Math.max(up ?? max, lowest);
}

/** The next rung below `value` within the limits; the lower limit itself when no rung is left. */
export function prevRung(value: number, lowest: number, max: number, rungs: readonly number[] = DURATION_LADDER): number {
  if (value <= lowest) return lowest;
  const down = [...rungs].reverse().find((r) => r < value && r >= lowest);
  return Math.min(down ?? lowest, max);
}

/** `count` rungs up (positive) or down (negative) from `value`, stopping at the limits. */
export function stepRungs(value: number, count: number, lowest: number, max: number, rungs: readonly number[] = DURATION_LADDER): number {
  let v = value;
  for (let i = 0; i < Math.abs(count); i++) v = count > 0 ? nextRung(v, lowest, max, rungs) : prevRung(v, lowest, max, rungs);
  return v;
}

const UNIT: Record<string, number> = { h: 3600, hr: 3600, hrs: 3600, hour: 3600, hours: 3600, m: 60, min: 60, mins: 60, minute: 60, minutes: 60, s: 1, sec: 1, secs: 1, second: 1, seconds: 1 };

/** The unit a bare number is read in: that of the value shown (the largest that divides it evenly). */
export const unitOf = (seconds: number): number => (seconds >= 3600 && seconds % 3600 === 0 ? 3600 : seconds >= 60 && seconds % 60 === 0 ? 60 : 1);

/**
 * Seconds for what the user typed: "7 min", "90 s", "1 h 30 min", "1h30m", or a bare number of `bareUnit` seconds
 * (the current unit, "1.5" is 90 s while minutes show). Null when it is not a whole number of seconds or not a duration.
 */
export function parseDuration(text: string, bareUnit = 1): number | null {
  const t = text.trim().toLowerCase();
  if (t === "") return null;
  const re = /(\d+(?:\.\d+)?|\.\d+)\s*([a-z]*)\s*/y;
  let total = 0;
  let parts = 0;
  let i = 0;
  while (i < t.length) {
    re.lastIndex = i;
    const m = re.exec(t);
    if (!m) return null;
    const unit = m[2] === "" ? (parts === 0 ? bareUnit : undefined) : UNIT[m[2]!];
    if (unit === undefined) return null;
    total += Number(m[1]) * unit;
    parts++;
    i = re.lastIndex;
  }
  const r = Math.round(total);
  return parts > 0 && Math.abs(total - r) < 1e-6 ? r : null;
}

/** The value as words for assistive technology: "2 minutes", "1 hour 30 minutes", "30 seconds". */
export function durationWords(seconds: number): string {
  const t = Math.max(0, Math.floor(seconds));
  const h = Math.floor(t / 3600);
  const m = Math.floor((t % 3600) / 60);
  const s = t % 60;
  const part = (n: number, u: string) => (n === 1 ? `1 ${u}` : `${n} ${u}s`);
  const out = [h ? part(h, "hour") : "", m ? part(m, "minute") : "", s || t === 0 ? part(s, "second") : ""].filter(Boolean);
  return out.join(" ");
}
