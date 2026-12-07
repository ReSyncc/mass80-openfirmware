// Wire types of `files.*` (feature `files`, notification topic `transfers`).
// Device paths are absolute and `/`-separated; sizes are bytes; `mtime` is Unix seconds: the device's FAT timestamp
// (local time) read in the time zone the service last sent it, absent when the file has none.

export interface FileEntry {
  name: string;
  size: number;
  dir: boolean;
  /** Unix seconds; absent when the device reports none. */
  mtime?: number;
}

export interface FilesListResult {
  entries: FileEntry[];
  /** The device had more entries than `limit` (or the service's own cap). */
  truncated: boolean;
}

export interface FilesStatResult {
  size: number;
  dir: boolean;
  /** Unix seconds; absent when the file has no timestamp. */
  mtime?: number;
}

export interface XferStarted {
  xfer_id: number;
}

export type TransferState = "queued" | "running" | "done" | "failed" | "cancelled";

export interface Transfer {
  xfer_id: number;
  dir: "push" | "pull";
  local: string;
  remote: string;
  bytes: number;
  total: number;
  state: TransferState;
  /**
   * Only when `failed`. `code` is the device's ERR code (positive; then `data.device_code` etc.)
   * or the JSON-RPC code the failure maps to (negative: -32000 not linked, -32004 local I/O, ...).
   */
  error?: { code: number; message: string; data?: { device_code?: number; device_error?: string; device_msg?: string } };
}
