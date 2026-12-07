// Protocol units -> display. Every formatter takes null/undefined and returns "—".

export const DASH = "—";

type Maybe = number | null | undefined;
const has = (v: Maybe): v is number => typeof v === "number" && Number.isFinite(v);

/** Protocol percent x10 (584 -> 58.4). */
export const percentFromTenths = (v: Maybe): number | null => (has(v) ? v / 10 : null);
/** Protocol temperature x10 in degrees C (563 -> 56.3). */
export const celsiusFromTenths = (v: Maybe): number | null => (has(v) ? v / 10 : null);

export const formatPercent = (v: Maybe): string => {
  const p = percentFromTenths(v);
  return p === null ? DASH : `${p.toFixed(1)}%`;
};

export const formatTemp = (v: Maybe): string => {
  const c = celsiusFromTenths(v);
  return c === null ? DASH : `${c.toFixed(1)} °C`;
};

export const formatMhz = (v: Maybe): string =>
  !has(v) ? DASH : v >= 1000 ? `${(v / 1000).toFixed(2)} GHz` : `${Math.round(v)} MHz`;

const UNITS = ["B", "KB", "MB", "GB", "TB"];

/** `bytes` in B / KB / MB / GB / TB at `base` (1000 or 1024); whole B and KB, one decimal from MB (wording.md). */
function scaled(bytes: number, base: number): string {
  let n = Math.max(0, bytes);
  let i = 0;
  while (i < UNITS.length - 1 && Math.round(n) >= base) {
    n /= base;
    i++;
  }
  // Rounding to one decimal can reach the base ("999.96 MB"): step up once more.
  if (i >= 2 && i < UNITS.length - 1 && Number(n.toFixed(1)) >= base) {
    n /= base;
    i++;
  }
  return i < 2 ? `${Math.round(n)} ${UNITS[i]}` : `${n.toFixed(1)} ${UNITS[i]}`;
}

/**
 * Storage and file sizes (the SD card, a file, a transfer, the firmware image): decimal, 1 KB = 1000 B and 1 GB =
 * 10^9 B, written KB / MB / GB (wording.md "Numbers and time"). 31_914_983_424 -> "31.9 GB".
 */
export const formatStorage = (bytes: Maybe): string => (!has(bytes) ? DASH : scaled(bytes, 1000));

/**
 * Memory (the computer's RAM and GPU memory, the keyboard's free heap and PSRAM): binary, 1 GB = 2^30 B, but written
 * KB / MB / GB all the same. 8_589_934_592 -> "8.0 GB".
 */
export const formatMemory = (bytes: Maybe): string => (!has(bytes) ? DASH : scaled(bytes, 1024));

export const formatRate = (v: Maybe): string => (!has(v) ? DASH : `${formatStorage(v)}/s`);

/**
 * An elapsed time in seconds, per design/foundations/wording.md: the two largest units with a space between number
 * and unit and between the parts ("45 s", "12 min", "3 h 12 min", "2 d 3 h"); a zero second part is left out ("3 h").
 * The one formatter for running for, uptime, "<time> ago" and settings durations.
 */
export function formatElapsed(totalSeconds: number): string {
  const t = Math.max(0, Math.floor(totalSeconds));
  const d = Math.floor(t / 86400);
  const h = Math.floor((t % 86400) / 3600);
  const m = Math.floor((t % 3600) / 60);
  const s = t % 60;
  const two = (a: number, au: string, b: number, bu: string) => (b > 0 ? `${a} ${au} ${b} ${bu}` : `${a} ${au}`);
  if (d > 0) return two(d, "d", h, "h");
  if (h > 0) return two(h, "h", m, "min");
  if (m > 0) return two(m, "min", s, "s");
  return `${s} s`;
}

/**
 * A length of time in a setting (a value, a step, a range), per wording.md: the same units as `formatElapsed` but it
 * stops at hours, never days ("5 min", "1 h", "1 h 30 min", "24 h", "48 h"). Days are for elapsed time only.
 */
export function formatSettingDuration(totalSeconds: number): string {
  const t = Math.max(0, Math.floor(totalSeconds));
  if (t < 3600) return formatElapsed(t);
  const h = Math.floor(t / 3600);
  const m = Math.floor((t % 3600) / 60);
  return m > 0 ? `${h} h ${m} min` : `${h} h`;
}

/** `formatElapsed` of milliseconds, a dash when unknown. */
export function formatDuration(ms: Maybe): string {
  return has(ms) ? formatElapsed(ms / 1000) : DASH;
}

/** Fraction 0..1 of used/total, or null. */
export function ratio(used: Maybe, total: Maybe): number | null {
  return has(used) && has(total) && total > 0 ? Math.min(1, Math.max(0, used / total)) : null;
}

export function formatUtcOffset(tzMin: number): string {
  const sign = tzMin < 0 ? "-" : "+";
  const a = Math.abs(tzMin);
  return `UTC${sign}${String(Math.floor(a / 60)).padStart(2, "0")}:${String(a % 60).padStart(2, "0")}`;
}
