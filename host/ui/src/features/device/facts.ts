import { formatElapsed, formatMemory } from "../../service/units";
import type { DeviceStatus } from "../../service/types";

/** The product name: no contract carries a keyboard name (overview.md "Open points"). */
export const KEYBOARD_NAME = "MASS 80";

/** device.md "Last start": the words of `reset_reason`; a word not listed is shown as it is. */
const RESET_WORDS: Record<string, string> = {
  poweron: "Power on",
  sw: "Restarted",
  panic: "Crashed",
  task_wdt: "Stopped responding",
  int_wdt: "Stopped responding",
  wdt: "Stopped responding",
  brownout: "Power dipped",
  usb: "USB reset",
};

export const resetWords = (reason: string): string => RESET_WORDS[reason] ?? reason;

/** "Power on, 2 d 3 h ago": why the keyboard last started and how long ago. Without a reason, only the time. */
export function lastStart(ds: DeviceStatus): string {
  const ago = `${formatElapsed(ds.uptime_ms / 1000)} ago`;
  return ds.reset_reason ? `${resetWords(ds.reset_reason)}, ${ago}` : `Started ${ago}`;
}

/** "heap 182 KB · PSRAM 6.1 MB" (binary units). */
export const freeMemory = (ds: DeviceStatus): string => `heap ${formatMemory(ds.heap_free)} · PSRAM ${formatMemory(ds.psram_free)}`;

/** The last four hex digits, upper case ("7F3A"). */
export const shortId = (id: string): string => id.slice(-4).toUpperCase();

/** The path part of `serial://<path>`, or null when the service is not on a serial port. */
export function portPath(endpoint: string | undefined | null): string | null {
  if (!endpoint) return null;
  const m = /^serial:\/\/(.+)$/.exec(endpoint);
  return m ? m[1]! : null;
}
