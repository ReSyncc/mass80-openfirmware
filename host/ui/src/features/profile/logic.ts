import { formatStorage } from "../../service/units";
import type { DeviceProfile, Profile } from "./types";

export const NAME_MAX_BYTES = 48;
export const NAME_EMPTY = "Give this computer a name.";
export const NAME_LONG = "Use a shorter name.";
export const NAME_HINT = "The keyboard shows this name in its header.";

/** Client-side name check, before anything is sent: returns the message, or null when fine. */
export function nameProblem(raw: string): string | null {
  const n = raw.trim();
  if (n === "") return NAME_EMPTY;
  if (new TextEncoder().encode(n).length > NAME_MAX_BYTES) return NAME_LONG;
  return null;
}

/** First 12 hex digits in groups of four ("3c9a 51f0 7b2e"). */
export function groupedId(hostId: string): string {
  return (hostId.slice(0, 12).match(/.{1,4}/g) ?? []).join(" ");
}

export type SyncPill = { label: string; tone: "ok" | "warn" | "off" | "none"; title?: string };

/** Design "Sync states". */
export function syncPill(p: Profile, linked: boolean): SyncPill {
  if (!linked) return { label: "Updates when connected", tone: "off" };
  if (p.syncing) return { label: "Syncing…", tone: "none" };
  if (p.synced && p.active_on_device?.host_id === p.host_id) return { label: "In sync", tone: "ok" };
  return { label: "Not in sync", tone: "warn", title: "The keyboard has an older copy. It updates by itself." };
}

/** This computer first, then by `last_used`, newest first. */
export function sortProfiles(list: DeviceProfile[], ownId: string): DeviceProfile[] {
  return [...list].sort((a, b) => {
    if ((a.host_id === ownId) !== (b.host_id === ownId)) return a.host_id === ownId ? -1 : 1;
    return b.last_used - a.last_used;
  });
}

const clock = (d: Date) => d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
const sameDay = (a: Date, b: Date) => a.toDateString() === b.toDateString();

/** "Today, 10:12", "Yesterday, 18:40", else "12 Nov, 18:40". */
export function whenText(d: Date, now: Date = new Date()): string {
  if (sameDay(d, now)) return `Today, ${clock(d)}`;
  const y = new Date(now);
  y.setDate(y.getDate() - 1);
  if (sameDay(d, y)) return `Yesterday, ${clock(d)}`;
  return `${d.toLocaleDateString([], { day: "numeric", month: "short" })}, ${clock(d)}`;
}

export function lastSyncedText(ms: number, now?: Date): string {
  return whenText(new Date(ms), now);
}

/** "This computer · used now · 1.4 MB" / "Last used yesterday, 18:40 · 2.1 MB". */
export function profileDetail(d: DeviceProfile, own: boolean, inUse: boolean, now?: Date): string {
  const size = formatStorage(d.bytes);
  const used = d.last_used > 0 ? whenText(new Date(d.last_used * 1000), now) : null;
  const lead = inUse
    ? "used now"
    : used
      ? `last used ${used.charAt(0).toLowerCase()}${used.slice(1)}`
      : "last used unknown";
  if (own) return `This computer · ${lead} · ${size}`;
  return `${lead.charAt(0).toUpperCase()}${lead.slice(1)} · ${size}`;
}

export const baseName = (path: string): string => path.split(/[\\/]/).filter(Boolean).pop() ?? path;

/** Last folder name of a file's directory ("Downloads"). */
export function folderName(path: string): string {
  const parts = path.split(/[\\/]/).filter(Boolean);
  return parts.length >= 2 ? parts[parts.length - 2]! : "";
}
