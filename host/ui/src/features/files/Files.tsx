import { useCallback, useEffect, useRef, useState } from "react";
import { ConfirmDialog } from "../../components/ConfirmDialog";
import { DeviceGate } from "../../components/DeviceGate";
import { PageHeader } from "../../components/PageHeader";
import { useService } from "../../state/ServiceProvider";
import { useToast } from "../../state/Toasts";
import { formatStorage, DASH } from "../../service/units";
import styles from "./Files.module.css";
import {
  LIST_LIMIT,
  baseName,
  crumbs,
  describeFilesError,
  describeRenameError,
  describeTransferError,
  formatModified,
  joinPath,
  parentPath,
  sortEntries,
  validateFolderName,
  validateName,
  type SortDir,
  type SortKey,
} from "./logic";
import { TransfersPanel } from "./TransfersPanel";
import type { FileEntry, FilesListResult, Transfer } from "./types";
import { useTransfers } from "./useTransfers";

interface PendingDelete {
  entry: FileEntry;
  path: string;
  /** Non-empty folder: deleted recursively. */
  recursive: boolean;
}

function FilesBody() {
  const { client, link } = useService();
  const toast = useToast();
  const supported = link?.device?.caps.includes("files") ?? false;

  const [path, setPath] = useState("/");
  const [listing, setListing] = useState<FilesListResult | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [sortKey, setSortKey] = useState<SortKey>("name");
  const [sortDir, setSortDir] = useState<SortDir>("asc");
  const [newFolder, setNewFolder] = useState<string | null>(null);
  const [folderError, setFolderError] = useState<string | null>(null);
  const [pendingDelete, setPendingDelete] = useState<PendingDelete | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [busy, setBusy] = useState(false);
  /** The row being renamed (inline, in place of its name): its original name, the typed one and what is wrong with it. */
  const [renaming, setRenaming] = useState<{ name: string; value: string; error: string | null } | null>(null);
  const [renameBusy, setRenameBusy] = useState(false);
  /** The item being dragged, and the folder or crumb it is over (the drop target's key: a path). */
  const drag = useRef<FileEntry | null>(null);
  const [dropOver, setDropOver] = useState<string | null>(null);
  const request = useRef(0);
  const pathRef = useRef(path);
  useEffect(() => {
    pathRef.current = path;
  });

  const load = useCallback(
    async (p: string) => {
      const id = ++request.current;
      setLoading(true);
      try {
        const r = await client.filesList(p, LIST_LIMIT);
        if (id !== request.current) return;
        setListing(r);
        setError(null);
      } catch (e) {
        if (id !== request.current) return;
        setListing(null);
        setError(describeFilesError(e, baseName(p) || undefined, p === "/"));
      } finally {
        if (id === request.current) setLoading(false);
      }
    },
    [client],
  );

  useEffect(() => {
    if (supported) void load(path);
  }, [supported, path, load]);

  const { transfers, dismiss } = useTransfers((t: Transfer, prev) => {
    if (prev && prev.state === t.state) return;
    if (t.state === "done") {
      if (t.dir === "push") {
        toast.success(`Uploaded ${baseName(t.remote)}.`);
        if (parentPath(t.remote) === pathRef.current) void load(pathRef.current);
      } else {
        toast.success(`Downloaded ${baseName(t.remote)}.`);
      }
    } else if (t.state === "failed") {
      toast.error(`${t.dir === "push" ? "Upload" : "Download"} of ${baseName(t.remote)} failed: ${describeTransferError(t)}`);
      if (t.dir === "push" && parentPath(t.remote) === pathRef.current) void load(pathRef.current);
    }
  });

  const go = (p: string) => {
    setRenaming(null);
    setNewFolder(null);
    setFolderError(null);
    setPath(p);
  };

  const sortBy = (k: SortKey) => {
    if (k === sortKey) setSortDir((d) => (d === "asc" ? "desc" : "asc"));
    else {
      setSortKey(k);
      setSortDir("asc");
    }
  };

  const upload = async () => {
    let files: string[];
    try {
      files = await client.filesPickUploads();
    } catch (e) {
      toast.error(describeFilesError(e));
      return;
    }
    if (files.length === 0) return;
    const dest = path;
    setBusy(true);
    for (const local of files) {
      try {
        await client.filesPush(local, joinPath(dest, baseName(local)));
      } catch (e) {
        toast.error(`Could not queue ${baseName(local)}: ${describeFilesError(e, baseName(local))}`);
      }
    }
    setBusy(false);
  };

  const download = async (entry: FileEntry) => {
    try {
      const local = await client.filesPickSavePath(entry.name);
      if (!local) return;
      await client.filesPull(joinPath(path, entry.name), local);
    } catch (e) {
      toast.error(`Could not download ${entry.name}: ${describeFilesError(e, entry.name)}`);
    }
  };

  const askDelete = async (entry: FileEntry) => {
    const p = joinPath(path, entry.name);
    let recursive = false;
    if (entry.dir) {
      try {
        recursive = (await client.filesList(p, 1)).entries.length > 0;
      } catch (e) {
        toast.error(`Could not check ${entry.name}: ${describeFilesError(e, entry.name)}`);
        return;
      }
    }
    setPendingDelete({ entry, path: p, recursive });
  };

  const startRename = (entry: FileEntry) => {
    setNewFolder(null);
    setRenaming({ name: entry.name, value: entry.name, error: null });
  };

  const commitRename = async () => {
    if (!renaming || renameBusy) return;
    const { name, value } = renaming;
    const next = value.trim();
    if (next === name) {
      setRenaming(null);
      return;
    }
    const problem = validateName(next, listing?.entries ?? [], name, "Enter a name.");
    if (problem) {
      setRenaming({ ...renaming, error: problem });
      return;
    }
    setRenameBusy(true);
    try {
      await client.filesRename(joinPath(path, name), joinPath(path, next));
      setRenaming(null);
      toast.success(`Renamed ${name} to ${next}.`);
      void load(pathRef.current);
    } catch (e) {
      // The name stays in the field so it can be changed.
      setRenaming((cur) => (cur ? { ...cur, error: describeRenameError(e, name) } : cur));
    } finally {
      setRenameBusy(false);
    }
  };

  /** Moves `entry` (of the shown folder) into the folder `dir`, keeping its name. */
  const move = async (entry: FileEntry, dir: string) => {
    const from = joinPath(path, entry.name);
    const to = joinPath(dir, entry.name);
    if (dir === path || from === dir) return;
    try {
      await client.filesRename(from, to);
      toast.success(`Moved ${entry.name} to ${dir === "/" ? "the SD card" : dir}.`);
    } catch (e) {
      toast.error(`Could not move ${entry.name}: ${describeRenameError(e, entry.name).replace(/^That name is taken\.$/, "something with that name is already in that folder.")}`);
    }
    void load(pathRef.current);
  };

  /** Drag-and-drop wiring of a drop target: a folder row (key = its path) or a breadcrumb crumb. */
  const dropProps = (target: string) => ({
    onDragOver: (e: React.DragEvent) => {
      const d = drag.current;
      if (!d || target === path || target === joinPath(path, d.name)) return;
      e.preventDefault();
      e.dataTransfer.dropEffect = "move";
      if (dropOver !== target) setDropOver(target);
    },
    onDragLeave: () => setDropOver((cur) => (cur === target ? null : cur)),
    onDrop: (e: React.DragEvent) => {
      const d = drag.current;
      drag.current = null;
      setDropOver(null);
      if (!d) return;
      e.preventDefault();
      void move(d, target);
    },
  });

  const clearFinished = async (ids: number[]) => {
    try {
      await client.filesClearFinished();
      dismiss(ids);
    } catch (e) {
      toast.error(describeFilesError(e));
    }
  };

  const confirmDelete = async () => {
    if (!pendingDelete) return;
    setDeleting(true);
    try {
      await client.filesDelete(pendingDelete.path, pendingDelete.recursive ? true : undefined);
      toast.success(`Deleted ${pendingDelete.entry.name}.`);
    } catch (e) {
      toast.error(`Could not delete ${pendingDelete.entry.name}: ${describeFilesError(e, pendingDelete.entry.name)}`);
    } finally {
      setDeleting(false);
      setPendingDelete(null);
      void load(pathRef.current);
    }
  };

  const createFolder = async () => {
    if (newFolder === null) return;
    const name = newFolder.trim();
    const problem = validateFolderName(name, listing?.entries ?? []);
    if (problem) {
      setFolderError(problem);
      return;
    }
    setBusy(true);
    try {
      await client.filesMkdir(joinPath(path, name));
      setNewFolder(null);
      setFolderError(null);
      void load(path);
    } catch (e) {
      setFolderError(describeFilesError(e, name));
    } finally {
      setBusy(false);
    }
  };

  if (!supported) return <p className="card muted">This keyboard firmware does not support file transfer.</p>;

  const entries = listing ? sortEntries(listing.entries, sortKey, sortDir) : [];
  const parts = crumbs(path);
  const ariaSort = (k: SortKey) => (k === sortKey ? (sortDir === "asc" ? "ascending" : "descending") : "none");
  const sortHeader = (k: SortKey, label: string) => (
    <th scope="col" aria-sort={ariaSort(k)}>
      <button type="button" className={styles.sortBtn} onClick={() => sortBy(k)}>
        {label}
        <span aria-hidden="true">{k === sortKey ? (sortDir === "asc" ? " ▲" : " ▼") : ""}</span>
      </button>
    </th>
  );

  return (
    <div className={styles.layout}>
      <section className="card" aria-labelledby="files-title">
        <div className={styles.head}>
          <h2 id="files-title">SD card</h2>
          <nav aria-label="Breadcrumb">
            <ol className={styles.crumbs}>
              <li>
                {parts.length === 0 ? (
                  <span aria-current="page">SD card</span>
                ) : (
                  <button
                    type="button"
                    className={`${styles.crumb} ${dropOver === "/" ? styles.dropOver : ""}`}
                    onClick={() => go("/")}
                    {...dropProps("/")}
                  >
                    SD card
                  </button>
                )}
              </li>
              {parts.map((c, i) => (
                <li key={c.path}>
                  <span aria-hidden="true" className="muted"> / </span>
                  {i === parts.length - 1 ? (
                    <span aria-current="page">{c.name}</span>
                  ) : (
                    <button
                      type="button"
                      className={`${styles.crumb} ${dropOver === c.path ? styles.dropOver : ""}`}
                      onClick={() => go(c.path)}
                      {...dropProps(c.path)}
                    >
                      {c.name}
                    </button>
                  )}
                </li>
              ))}
            </ol>
          </nav>
          <div className="row">
            <button type="button" className="btn" onClick={() => void load(path)} disabled={loading}>
              Refresh
            </button>
            <button type="button" className="btn" onClick={() => { setNewFolder(""); setFolderError(null); }} disabled={newFolder !== null}>
              New folder
            </button>
            <button type="button" className="btn primary" onClick={() => void upload()} disabled={busy}>
              Upload…
            </button>
          </div>
        </div>

        {newFolder !== null ? (
          <form
            className={styles.newFolder}
            onSubmit={(e) => {
              e.preventDefault();
              void createFolder();
            }}
          >
            <div className="field">
              <label htmlFor="new-folder">Folder name</label>
              <input
                id="new-folder"
                className="input"
                value={newFolder}
                autoFocus
                spellCheck={false}
                onChange={(e) => { setNewFolder(e.target.value); setFolderError(null); }}
                onKeyDown={(e) => { if (e.key === "Escape") setNewFolder(null); }}
                aria-invalid={folderError ? true : undefined}
                aria-describedby={folderError ? "new-folder-err" : undefined}
              />
              {folderError ? <span id="new-folder-err" className="error-text" role="alert">{folderError}</span> : null}
            </div>
            <div className="row">
              <button type="submit" className="btn primary" disabled={busy}>Create</button>
              <button type="button" className="btn" onClick={() => setNewFolder(null)}>Cancel</button>
            </div>
          </form>
        ) : null}

        {error ? (
          <div role="alert" className={styles.problem}>
            <p>{error}</p>
            <div className="row">
              <button type="button" className="btn" onClick={() => void load(path)}>Try again</button>
              {path !== "/" ? <button type="button" className="btn" onClick={() => go("/")}>Go to the top folder</button> : null}
            </div>
          </div>
        ) : null}

        {listing?.truncated ? (
          <p className={styles.notice} role="status">
            Showing the first {listing.entries.length} items. This folder has more than can be listed at once; move some into
            subfolders to see them all.
          </p>
        ) : null}

        {!error && !listing && loading ? <p className="muted" role="status">Loading…</p> : null}

        {listing ? (
          entries.length === 0 ? (
            <p className="muted">This folder is empty.</p>
          ) : (
            <table className={styles.table} aria-label={`Contents of ${path}`} aria-busy={loading}>
              <thead>
                <tr>
                  {sortHeader("name", "Name")}
                  {sortHeader("size", "Size")}
                  {sortHeader("mtime", "Modified")}
                  <th scope="col"><span className={styles.srOnly}>Actions</span></th>
                </tr>
              </thead>
              <tbody>
                {entries.map((e) => {
                  const own = joinPath(path, e.name);
                  const editing = renaming?.name === e.name;
                  return (
                    <tr
                      key={e.name}
                      draggable={!editing}
                      className={e.dir && dropOver === own ? styles.dropOver : undefined}
                      onDragStart={(ev) => {
                        drag.current = e;
                        ev.dataTransfer.effectAllowed = "move";
                        ev.dataTransfer.setData("text/plain", own);
                      }}
                      onDragEnd={() => {
                        drag.current = null;
                        setDropOver(null);
                      }}
                      {...(e.dir ? dropProps(own) : {})}
                    >
                      <th scope="row" className={styles.nameCell}>
                        {editing ? (
                          <form
                            className={styles.rename}
                            onSubmit={(ev) => {
                              ev.preventDefault();
                              void commitRename();
                            }}
                          >
                            <input
                              className="input"
                              aria-label={`New name for ${e.name}`}
                              value={renaming.value}
                              autoFocus
                              spellCheck={false}
                              disabled={renameBusy}
                              onFocus={(ev) => ev.currentTarget.select()}
                              onChange={(ev) => setRenaming({ ...renaming, value: ev.target.value, error: null })}
                              onKeyDown={(ev) => {
                                if (ev.key === "Escape") setRenaming(null);
                              }}
                              onBlur={() => {
                                if (renaming.value === renaming.name) setRenaming(null);
                              }}
                              aria-invalid={renaming.error ? true : undefined}
                              aria-describedby={renaming.error ? "rename-err" : undefined}
                            />
                            {renaming.error ? (
                              <span id="rename-err" className="error-text" role="alert">
                                {renaming.error}
                              </span>
                            ) : null}
                          </form>
                        ) : e.dir ? (
                          <button type="button" className={styles.folder} onClick={() => go(own)} aria-label={`Open folder ${e.name}`}>
                            <span aria-hidden="true">📁 </span>
                            {e.name}
                          </button>
                        ) : (
                          <span><span aria-hidden="true">📄 </span>{e.name}</span>
                        )}
                      </th>
                      <td className={styles.num}>{e.dir ? DASH : formatStorage(e.size)}</td>
                      <td>{formatModified(e.mtime)}</td>
                      <td className={styles.actions}>
                        {!e.dir ? (
                          <button type="button" className="btn quiet" onClick={() => void download(e)} aria-label={`Download ${e.name}`}>
                            Download
                          </button>
                        ) : null}
                        <button type="button" className="btn quiet" onClick={() => startRename(e)} aria-label={`Rename ${e.name}`}>
                          Rename
                        </button>
                        <button type="button" className="btn quiet" onClick={() => void askDelete(e)} aria-label={`Delete ${e.name}`}>
                          Delete
                        </button>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          )
        ) : null}
      </section>

      <TransfersPanel transfers={transfers} onCancel={(id) => void client.filesCancel(id).catch((e: unknown) => toast.error(describeFilesError(e)))} onClear={(ids) => void clearFinished(ids)} />

      {pendingDelete ? (
        <ConfirmDialog
          title={`Delete “${pendingDelete.entry.name}”?`}
          confirmLabel="Delete"
          busy={deleting}
          onConfirm={() => void confirmDelete()}
          onCancel={() => setPendingDelete(null)}
        >
          {pendingDelete.recursive ? (
            <p>
              The folder “{pendingDelete.entry.name}” is not empty. Deleting it also deletes everything inside it. This cannot be
              undone.
            </p>
          ) : pendingDelete.entry.dir ? (
            <p>The empty folder “{pendingDelete.entry.name}” will be deleted from the SD card.</p>
          ) : (
            <p>The file “{pendingDelete.entry.name}” will be deleted from the SD card. This cannot be undone.</p>
          )}
        </ConfirmDialog>
      ) : null}
    </div>
  );
}

export function Files() {
  return (
    <>
      <PageHeader title="Files" />
      <DeviceGate>
        <FilesBody />
      </DeviceGate>
    </>
  );
}
