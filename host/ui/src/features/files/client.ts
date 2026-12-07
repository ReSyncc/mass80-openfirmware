import { open, save } from "@tauri-apps/plugin-dialog";
import type { Transport } from "../../service/transport";
import type { FilesListResult, FilesStatResult, Transfer, XferStarted } from "./types";

/** Methods this feature adds to `ServiceClient`. */
export interface FilesClient {
  filesList(path: string, limit?: number): Promise<FilesListResult>;
  filesStat(path: string): Promise<FilesStatResult>;
  filesMkdir(path: string): Promise<Record<string, never>>;
  filesDelete(path: string, recursive?: boolean): Promise<Record<string, never>>;
  /**
   * Moves the file or directory `from` to `to` on the card (any directory), keeping its timestamp; never replaces
   * anything (gaps1 row 24). -32602 `data.key` `from` / `to`; -32001 with `device_msg` `to: already exists` and others;
   * -32003 for a firmware before it. Not queued with the transfers.
   */
  filesRename(from: string, to: string): Promise<Record<string, never>>;
  /** Returns as soon as the transfer is queued; progress arrives on the `transfers` topic. */
  filesPush(local: string, remote: string): Promise<XferStarted>;
  filesPull(remote: string, local: string): Promise<XferStarted>;
  filesCancel(xferId: number): Promise<Record<string, never>>;
  filesTransfers(): Promise<{ transfers: Transfer[] }>;
  /** Makes the service forget every finished (done, failed, cancelled) transfer. */
  filesClearFinished(): Promise<Record<string, never>>;
  /** Native "choose files" dialog (multiple). Empty when cancelled. */
  filesPickUploads(): Promise<string[]>;
  /** Native "save as" dialog. Null when cancelled. */
  filesPickSavePath(defaultName: string): Promise<string | null>;
}

declare module "../../service/client" {
  interface ServiceClient extends FilesClient {}
}

export const filesClient = (t: Transport): FilesClient => ({
  filesList: (path, limit) => t.rpc("files.list", limit === undefined ? { path } : { path, limit }),
  filesStat: (path) => t.rpc("files.stat", { path }),
  filesMkdir: (path) => t.rpc("files.mkdir", { path }),
  filesDelete: (path, recursive) => t.rpc("files.delete", recursive === undefined ? { path } : { path, recursive }),
  filesRename: (from, to) => t.rpc("files.rename", { from, to }),
  filesPush: (local, remote) => t.rpc("files.push", { local, remote }),
  filesPull: (remote, local) => t.rpc("files.pull", { remote, local }),
  filesCancel: (xferId) => t.rpc("files.cancel", { xfer_id: xferId }),
  filesTransfers: () => t.rpc("files.transfers"),
  filesClearFinished: () => t.rpc("files.clear_finished"),
  async filesPickUploads() {
    const r = await open({ directory: false, multiple: true });
    return Array.isArray(r) ? r : typeof r === "string" ? [r] : [];
  },
  async filesPickSavePath(defaultName) {
    const r = await save({ defaultPath: defaultName });
    return typeof r === "string" ? r : null;
  },
});
