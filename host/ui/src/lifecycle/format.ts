import type { Reason } from "./types";

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

const two = (n: number) => String(n).padStart(2, "0");

/** The local time of a Unix ms: "10:12" today, "13 Nov, 10:12" before (details.md WHEN). */
export function whenText(ms: number, now: number = Date.now()): string {
  const d = new Date(ms);
  const t = `${two(d.getHours())}:${two(d.getMinutes())}`;
  const n = new Date(now);
  const sameDay = d.getFullYear() === n.getFullYear() && d.getMonth() === n.getMonth() && d.getDate() === n.getDate();
  return sameDay ? t : `${d.getDate()} ${MONTHS[d.getMonth()]}, ${t}`;
}

/** The local time of day, "09:47" (the incident notice's end slot). */
export function clockText(ms: number): string {
  const d = new Date(ms);
  return `${two(d.getHours())}:${two(d.getMinutes())}`;
}

/** EXIT in the details view: "code 4", "signal 11 (SIGSEGV)", Windows "code 0xC0000005 (access violation)". */
export function exitText(exit: NonNullable<Reason["exit"]>, platform: string): string {
  if ("signal" in exit) return `signal ${exit.signal} (${exit.name})`;
  if (platform === "windows" && exit.name) return `code 0x${exit.code.toString(16).toUpperCase()} (${exit.name})`;
  return exit.name ? `code ${exit.code} (${exit.name})` : `code ${exit.code}`;
}

/** A path with the home folder as "~" (the log's path in the details view). */
export function tildePath(path: string): string {
  return path.replace(/^(\/Users|\/home)\/[^/]+(?=\/|$)/, "~").replace(/^[A-Za-z]:\\Users\\[^\\]+/, "~");
}

/** The words of an error from a command (a `UiError`, an `Error` or a string), for the toasts "…: <message>". */
export function errorMessage(e: unknown): string {
  if (e && typeof e === "object" && "message" in e && typeof (e as { message: unknown }).message === "string") {
    return (e as { message: string }).message;
  }
  return typeof e === "string" ? e : "unexpected error";
}
