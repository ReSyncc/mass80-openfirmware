import { ServiceError, describeError, toServiceError } from "../../service/errors";
import { DASH } from "../../service/units";
import type { FileEntry, Transfer } from "./types";

/** Entries requested per listing; a longer folder is reported as truncated. */
export const LIST_LIMIT = 500;

export type SortKey = "name" | "size" | "mtime";
export type SortDir = "asc" | "desc";

export const joinPath = (dir: string, name: string) => (dir === "/" ? `/${name}` : `${dir}/${name}`);

export const baseName = (p: string) => p.split(/[\\/]/).filter(Boolean).pop() ?? "";

export function parentPath(p: string): string {
  const i = p.lastIndexOf("/");
  return i <= 0 ? "/" : p.slice(0, i);
}

/** `/a/b` -> [{name "a", path "/a"}, {name "b", path "/a/b"}] (the root is added by the UI). */
export function crumbs(path: string): { name: string; path: string }[] {
  const parts = path.split("/").filter(Boolean);
  return parts.map((name, i) => ({ name, path: "/" + parts.slice(0, i + 1).join("/") }));
}

const collator = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });

/** Folders first, then by `key`; ties fall back to the name. */
export function sortEntries(entries: FileEntry[], key: SortKey, dir: SortDir): FileEntry[] {
  const sign = dir === "asc" ? 1 : -1;
  return [...entries].sort((a, b) => {
    if (a.dir !== b.dir) return a.dir ? -1 : 1;
    let c: number;
    if (key === "size") c = a.size - b.size;
    else if (key === "mtime") c = (a.mtime ?? 0) - (b.mtime ?? 0);
    else c = collator.compare(a.name, b.name);
    return c !== 0 ? sign * c : collator.compare(a.name, b.name);
  });
}

export function formatModified(mtime: number | undefined): string {
  if (mtime === undefined || !Number.isFinite(mtime) || mtime <= 0) return DASH;
  return new Date(mtime * 1000).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
}

export const NAME_CHARACTERS = 'Use a name without these characters: / \\ * : < > | " ?';
export const NAME_END = "A name cannot end with a dot or a space.";
export const NAME_TAKEN = "That name is taken.";
export const NAME_LONG = "Use a shorter name.";

/**
 * Validates the name of a new folder, or a new name for `self` (the item being renamed, which may change case): the
 * messages of design/screens/desktop/files.md "New folder", from the device's path rules. Null when fine.
 */
export function validateName(name: string, existing: FileEntry[], self?: string, empty = "Enter a folder name."): string | null {
  if (name.trim() === "") return empty;
  if (name === "." || name === "..") return "That name is not allowed.";
  if (/[\\/*:<>|"?\0]/.test(name)) return NAME_CHARACTERS;
  if (/[. ]$/.test(name)) return NAME_END;
  if (new TextEncoder().encode(name).length > 200) return NAME_LONG;
  if (existing.some((e) => e.name !== self && e.name.toLowerCase() === name.toLowerCase())) return NAME_TAKEN;
  return null;
}

/** A new folder's name; see `validateName`. */
export const validateFolderName = (name: string, existing: FileEntry[]): string | null => validateName(name, existing);

/** The reason a device ERR 2 / 4 / 5 or a refused path of `files.rename` is shown with (design: "That name is taken." for `to: already exists`). */
export function describeRenameError(e: unknown, what: string): string {
  const err = toServiceError(e);
  if (err.kind === "rpc") {
    const msg = (err.data as { device_msg?: unknown } | undefined)?.device_msg;
    if (err.code === -32001 && typeof msg === "string") {
      if (msg === "to: already exists") return NAME_TAKEN;
      if (msg === "to: inside from") return "A folder cannot move into itself.";
      if (msg === "parent directory does not exist" || msg === "to: parent is not a directory") {
        return "That folder is no longer on the SD card. Refresh the listing.";
      }
    }
    if (err.code === -32602) {
      // The service refuses the reserved directory and the root itself, before anything is sent (gaps1 "Row 24"):
      // `-32602`, `data.key` `from` / `to`, the message `<key>: reserved path` / `<key>: cannot rename the root`.
      // The device's own ERR 5 for them can no longer reach the app, so there is no `-32001` branch for them.
      const key = (err.data as { key?: unknown } | undefined)?.key;
      const rule = typeof key === "string" && err.message.startsWith(`${key}: `) ? err.message.slice(key.length + 2) : err.message;
      if (rule === "reserved path") return "The keyboard manages that name.";
      if (rule === "cannot rename the root") return "The SD card itself cannot be renamed or moved.";
      if (key === "to") return NAME_CHARACTERS;
      return err.message;
    }
    if (err.code === -32003) return "The keyboard's firmware cannot rename or move files yet.";
  }
  return describeFilesError(e, what);
}

export const SD_MISSING = "No SD card was found in the keyboard. Insert one and refresh.";

function deviceCode(e: ServiceError): number | undefined {
  const d = e.data as { device_code?: unknown } | undefined;
  return typeof d?.device_code === "number" ? d.device_code : undefined;
}

/** Message for a device error code (shared by RPC errors and failed transfers). */
export function describeDeviceCode(code: number, what?: string, atRoot = false): string | null {
  switch (code) {
    case 4:
      return atRoot ? SD_MISSING : `${what ? `"${what}"` : "That item"} was not found on the SD card. It may have been removed; refresh the listing.`;
    case 5:
      return "The keyboard denied access to that item.";
    case 6:
      return "The SD card is full. Delete something and try again.";
    case 3:
      return "The keyboard is busy with another transfer. Try again in a moment.";
    default:
      return null;
  }
}

/** A human-readable message for a files.* failure. `what` names the item, `atRoot` marks a root listing. */
export function describeFilesError(e: unknown, what?: string, atRoot = false): string {
  const err = toServiceError(e);
  if (err.kind === "rpc") {
    if (err.code === -32000) return "No keyboard is linked. Connect the keyboard and try again.";
    if (err.code === -32001) {
      const code = deviceCode(err);
      const msg = (err.data as { device_msg?: unknown } | undefined)?.device_msg;
      if (code === 7 && typeof msg === "string" && /sd|card|mount/i.test(msg)) return SD_MISSING;
      const m = code === undefined ? null : describeDeviceCode(code, what, atRoot);
      if (m) return m;
    }
    if (err.code === -32004) return `Problem with the file on this computer: ${err.message}`;
  }
  return describeError(err);
}

/**
 * Message for the `error` of a failed Transfer. `error.code` is either the device's ERR code
 * (positive) or the JSON-RPC code the failure maps to (negative), see `docs/contracts/files/ipc.md`.
 */
export function describeTransferError(t: Transfer): string {
  const e = t.error;
  if (!e) return "The transfer failed.";
  if (e.code > 0) {
    if (e.code === 7 && /hash/i.test(e.data?.device_msg ?? e.message)) {
      return "The keyboard could not verify the file after the transfer. Try again.";
    }
    return describeDeviceCode(e.code, baseName(t.remote)) ?? e.message;
  }
  switch (e.code) {
    case -32000:
      return "No keyboard is linked. Connect the keyboard and try again.";
    case -32004:
      return `Problem with the file on this computer: ${e.message}`;
    default:
      return e.message;
  }
}

export const isActive = (t: Transfer) => t.state === "queued" || t.state === "running";
