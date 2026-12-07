import { ServiceError } from "../../service/errors";
import type { MockOptions, MockServiceClient } from "../../service/mockClient";
import type { FilesClient } from "./client";
import type { FileEntry, Transfer } from "./types";

export interface MockFileNode {
  dir: boolean;
  size: number;
  mtime?: number;
}

declare module "../../service/mockClient" {
  interface MockOptions {
    /** In-memory SD card: absolute path -> node. `/` is implicit. Parents are created as needed. */
    fileTree?: Record<string, MockFileNode>;
    /** Entries per listing before `truncated` is reported (default: unlimited). */
    fileListLimit?: number;
  }
  interface MockServiceClient {
    fileTree: Map<string, MockFileNode>;
    fileListLimit: number;
    fileTransfers: Transfer[];
    /** Sizes of local files (default 1000 bytes) used as the `total` of a push. */
    fileLocalSizes: Record<string, number>;
    /** What the native pickers return. */
    filePicked: { uploads: string[]; save: string | null };
    /** Applies `patch` to a transfer and sends the `transfers` notification (a script step). */
    fileTransferUpdate(id: number, patch: Partial<Transfer>): Transfer;
    /** Finishes a transfer: bytes = total, state done; a push creates the file on the card. */
    fileTransferComplete(id: number): void;
  }
}

export const DEMO_FILE_TREE: Record<string, MockFileNode> = {
  "/themes": { dir: true, size: 0, mtime: 1_700_000_000 },
  "/themes/dark.m80t": { dir: false, size: 20480, mtime: 1_700_100_000 },
  "/wallpaper": { dir: true, size: 0, mtime: 1_700_000_500 },
  "/wallpaper/city.png": { dir: false, size: 1_572_864, mtime: 1_700_200_000 },
  "/notes.txt": { dir: false, size: 312, mtime: 1_699_000_000 },
};

const notFound = (path: string) =>
  ServiceError.rpc(-32001, "device error: not found", { device_code: 4, device_error: "not found", device_msg: `${path} not found` });

const parentOf = (p: string) => {
  const i = p.lastIndexOf("/");
  return i <= 0 ? "/" : p.slice(0, i);
};
const baseOf = (p: string) => p.slice(p.lastIndexOf("/") + 1);

export function filesMock(m: MockServiceClient, opts: MockOptions): FilesClient {
  m.fileTree = new Map();
  m.fileListLimit = opts.fileListLimit ?? Infinity;
  m.fileTransfers = [];
  m.fileLocalSizes = {};
  m.filePicked = { uploads: [], save: null };
  let nextId = 1;

  const mkParents = (path: string) => {
    for (let p = parentOf(path); p !== "/"; p = parentOf(p)) {
      if (!m.fileTree.has(p)) m.fileTree.set(p, { dir: true, size: 0, mtime: 1_700_000_000 });
    }
  };
  const put = (path: string, node: MockFileNode) => {
    mkParents(path);
    m.fileTree.set(path, node);
  };
  for (const [p, n] of Object.entries(opts.fileTree ?? {})) put(p, n);

  const children = (path: string) => [...m.fileTree.keys()].filter((k) => parentOf(k) === path && k !== path);
  const exists = (path: string) => path === "/" || m.fileTree.has(path);

  const notify = (t: Transfer) => m.notify("transfers", { ...t });
  m.fileTransferUpdate = (id, patch) => {
    const t = m.fileTransfers.find((x) => x.xfer_id === id);
    if (!t) throw new Error(`no transfer ${id}`);
    Object.assign(t, patch);
    notify(t);
    return t;
  };
  m.fileTransferComplete = (id) => {
    const t = m.fileTransfers.find((x) => x.xfer_id === id)!;
    if (t.dir === "push") put(t.remote, { dir: false, size: t.total, mtime: 1_700_300_000 });
    m.fileTransferUpdate(id, { bytes: t.total, state: "done" });
  };

  const start = (dir: "push" | "pull", local: string, remote: string, total: number): { xfer_id: number } => {
    const t: Transfer = { xfer_id: nextId++, dir, local, remote, bytes: 0, total, state: "queued" };
    m.fileTransfers.push(t);
    notify(t);
    return { xfer_id: t.xfer_id };
  };

  /** `files.rename` against the in-memory card, with the checks of the contract in its order (README row 24). */
  const rename = (from: string, to: string): Record<string, never> => {
    const dev = (code: number, msg: string) => ServiceError.rpc(-32001, `device error: ${msg} (${code})`, { device_code: code, device_error: msg, device_msg: msg });
    const bad = (key: "from" | "to", msg: string) => ServiceError.rpc(-32602, `${key}: ${msg}`, { key });
    const rules = (key: "from" | "to", p: string) => {
      if (!p.startsWith("/")) throw bad(key, "path must start with /");
      if (/[\\*:<>|"?\0]/.test(p)) throw bad(key, "path contains a character FAT does not allow");
    };
    rules("from", from);
    rules("to", to);
    // The service refuses both itself, before anything is sent (host/docs/ipc/files.md, gaps1 "Row 24").
    const reserved = (p: string) => p.toLowerCase() === "/m80tmp" || p.toLowerCase().startsWith("/m80tmp/");
    if (reserved(from)) throw bad("from", "reserved path");
    if (reserved(to)) throw bad("to", "reserved path");
    if (from === "/" || to === "/") throw bad(from === "/" ? "from" : "to", "cannot rename the root");
    const low = (p: string) => p.toLowerCase();
    if (low(to).startsWith(low(from) + "/")) throw dev(2, "to: inside from");
    const key = [...m.fileTree.keys()].find((k) => k === from);
    if (key === undefined) throw dev(4, "not found");
    if (low(to) === low(from)) {
      // The same name, or the same but for case: the first is nothing to do, the second renames.
      if (to !== from) moveTree(from, to);
      return {};
    }
    const parent = parentOf(to);
    if (parent !== "/" && !m.fileTree.has(parent)) throw dev(4, "parent directory does not exist");
    if (parent !== "/" && !m.fileTree.get(parent)!.dir) throw dev(2, "to: parent is not a directory");
    if ([...m.fileTree.keys()].some((k) => low(k) === low(to))) throw dev(2, "to: already exists");
    moveTree(from, to);
    return {};
  };
  const moveTree = (from: string, to: string) => {
    for (const k of [...m.fileTree.keys()]) {
      if (k === from || k.startsWith(from + "/")) {
        const node = m.fileTree.get(k)!;
        m.fileTree.delete(k);
        m.fileTree.set(to + k.slice(from.length), node);
      }
    }
  };

  return {
    async filesList(path, limit) {
      await m.enter("filesList", limit === undefined ? [path] : [path, limit]);
      if (!exists(path) || (path !== "/" && !m.fileTree.get(path)!.dir)) throw notFound(path);
      const all: FileEntry[] = children(path).map((k) => {
        const n = m.fileTree.get(k)!;
        return { name: baseOf(k), size: n.size, dir: n.dir, ...(n.mtime === undefined ? {} : { mtime: n.mtime }) };
      });
      const cap = Math.min(limit ?? Infinity, m.fileListLimit);
      return { entries: all.slice(0, cap), truncated: all.length > cap };
    },
    async filesStat(path) {
      await m.enter("filesStat", [path]);
      if (path === "/") return { size: 0, dir: true, mtime: 0 };
      const n = m.fileTree.get(path);
      if (!n) throw notFound(path);
      return { size: n.size, dir: n.dir, ...(n.mtime === undefined ? {} : { mtime: n.mtime }) };
    },
    async filesMkdir(path) {
      await m.enter("filesMkdir", [path]);
      if (!m.fileTree.has(path)) put(path, { dir: true, size: 0, mtime: 1_700_300_000 });
      return {};
    },
    async filesDelete(path, recursive) {
      await m.enter("filesDelete", recursive === undefined ? [path] : [path, recursive]);
      const n = m.fileTree.get(path);
      if (!n) throw notFound(path);
      const kids = children(path);
      if (n.dir && kids.length > 0 && !recursive) {
        throw ServiceError.rpc(-32001, "device error: denied", { device_code: 5, device_error: "denied", device_msg: "directory not empty" });
      }
      for (const k of [...m.fileTree.keys()]) if (k === path || k.startsWith(path + "/")) m.fileTree.delete(k);
      return {};
    },
    async filesRename(from, to) {
      await m.enter("filesRename", [from, to]);
      return rename(from, to);
    },
    async filesPush(local, remote) {
      await m.enter("filesPush", [local, remote]);
      return start("push", local, remote, m.fileLocalSizes[local] ?? 1000);
    },
    async filesPull(remote, local) {
      await m.enter("filesPull", [remote, local]);
      const n = m.fileTree.get(remote);
      if (!n) throw notFound(remote);
      return start("pull", local, remote, n.size);
    },
    async filesCancel(xferId) {
      await m.enter("filesCancel", [xferId]);
      const t = m.fileTransfers.find((x) => x.xfer_id === xferId);
      if (t && (t.state === "queued" || t.state === "running")) m.fileTransferUpdate(xferId, { state: "cancelled" });
      return {};
    },
    async filesTransfers() {
      await m.enter("filesTransfers", []);
      return { transfers: m.fileTransfers.map((t) => ({ ...t })) };
    },
    async filesClearFinished() {
      await m.enter("filesClearFinished", []);
      m.fileTransfers = m.fileTransfers.filter((t) => t.state === "queued" || t.state === "running");
      return {};
    },
    async filesPickUploads() {
      await m.enter("filesPickUploads", []);
      return m.filePicked.uploads;
    },
    async filesPickSavePath(defaultName) {
      await m.enter("filesPickSavePath", [defaultName]);
      return m.filePicked.save;
    },
  };
}
