# Files

## Purpose

Browses the keyboard's SD card: folders, upload (several files, queued), download, delete with confirmation and new
folder, with transfer progress and Cancel. The card is the keyboard's, so the page has no scope.

## Layout

Reference window 1200 x 760; window coordinates.

| Region | x | y | w | h | When the window is resized |
|---|---|---|---|---|---|
| Page header | 268 | 24 | 900 | 56 | full content width |
| Storage readout ("12.4 of 29.7 GB used", bar) | 968 | 24 | 200 | 36 | right group of the header; bar 200 wide |
| Toolbar: breadcrumb, Refresh, New folder, Upload files | 268 | 104 | 900 | 32 | breadcrumb left (cut from the left with "…" when long), buttons right |
| Table panel | 268 | 152 | 900 | 318 | full width; 36 header + 40 per row; grows with the folder |
| Transfers panel | 268 | 486 | 900 | 250 | full width; fills the rest of the body; its rows scroll inside it |

* One column at every width. Table columns: Name `1fr`, Size 80 (right-aligned), Modified 160, actions 196; at the
  960 minimum window (660 content) the name column is 136 wide and names are cut with an ellipsis.
* With more rows than fit, the content area scrolls; the table header does not stick. The Transfers panel keeps at
  least 3 rows (250) when the table pushes it down.

## Components used

[Page header](../../components/desktop/page-header.md) (toolbar, breadcrumb), [Bar and storage bar](../../components/desktop/storage-bar.md),
[Button](../../components/desktop/button.md), [Panel](../../components/desktop/panel.md),
[List and table](../../components/desktop/list-and-table.md) (table), [Transfer row](../../components/desktop/transfer-row.md),
[Status pill](../../components/desktop/status-pill.md), [Field](../../components/desktop/field.md) (new folder name),
[Dialog](../../components/desktop/dialog.md), [Empty state](../../components/desktop/empty-state.md),
[Drop zone](../../components/desktop/drop-zone.md) (drag-over look of the table), [Toast](../../components/desktop/toast.md).

## Data and actions

| Shown or done | Service method or notification | Notes |
|---|---|---|
| Storage readout | `status` `link.device.status.sd_total`, `sd_free` | "12.4 of 29.7 GB used"; teal bar; refreshed with `status` (5 s) |
| Folder listing | `files.list` `{"path"}` → `entries` (`name`, `size`, `dir`, `mtime`), `truncated` | folders first, then files; sorted by the chosen column |
| Breadcrumb | the current `path` | "SD card" is `/`; each crumb opens that folder |
| Open a folder | `files.list` with the folder's path | double click, or Enter on the selected row |
| Refresh | `files.list` again | the rows stay while it runs |
| Sort | none (in the app) | Name, Size, Modified; one column at a time |
| Upload files | native chooser (several files), then `files.push` `{"local", "remote"}` per file | `remote` = current folder + file name; an existing file is replaced |
| Drop files on the table | `files.push` per file | folders dropped are refused ("Drop files, not folders.") |
| Download | native save dialog, then `files.pull` `{"remote", "local"}` | on a selected file only |
| Delete | `files.list` of a folder first (to know if it is empty), then `files.delete` `{"path", "recursive"}` after the confirmation | file: "Delete “<name>”?"; folder with content: the recursive body |
| New folder | `files.mkdir` `{"path"}` | inline row (below) |
| Transfers | `files.transfers`; topic `transfers` (one `Transfer` per notification) | match on `xfer_id`; `files.transfers` is the truth after a reconnect |
| Cancel a transfer | `files.cancel` `{"xfer_id"}` | the row shows "Cancelled" when the `cancelled` notification arrives |
| Clear finished | `files.clear_finished` | no confirmation; finished rows leave |
| Transfer speed ("1.1 MB/s") | none (in the app) | from `bytes` over the last 2 s of notifications |

## States

| State | What shows |
|---|---|
| Loading a folder | the table shows one row "Loading" after 300 ms; a refresh keeps the rows (`aria-busy`) |
| Empty folder | the table shows the compact empty line "This folder is empty." |
| Truncated listing | a note under the table: "Showing the first <n> items. This folder has more than can be listed at once; move some into another folder." |
| Selected row | `color.surface-2`; Download and Delete appear in its actions column (`files`) |
| Upload queued, running, done, failed, cancelled | transfer rows per [Transfer row](../../components/desktop/transfer-row.md); a finished upload into the shown folder refreshes the listing |
| Upload or download finished | toast "Uploaded <name>" or "Downloaded <name>" with "Show in Finder" for downloads |
| Transfer failed | toast (error) "Upload of <name> failed: <reason>" |
| Delete confirmation | `files-delete`: scrim and dialog; confirm "Delete" (danger) |
| Deleted | toast "Deleted <name>"; the row leaves |
| No SD card (`device_code` 4 on `/`) | the table panel shows the empty state "No SD card in the keyboard" with its body; New folder and Upload files are disabled; the storage readout reads "No card" |
| No keyboard | the table panel shows "Connect the keyboard to browse its SD card." in `color.muted`; Refresh, New folder and Upload files are disabled with that tooltip; Transfers stays (queued uploads wait up to 30 s, then fail) |
| Service not running | the body is the service body of its state ([App states](states.md)) |
| Safe mode | as no keyboard ("Files are paused in safe mode.") |
| Listing error | the table's error line "Could not open <folder>: <reason>." with "Try again" |

## Further states not rendered in the reference

* **New folder.** A row appears at the top of the table with a folder glyph and a 32 px text field (placeholder
  "Folder name"), focused; Enter creates it (`files.mkdir`), Escape or a click elsewhere with an empty name cancels.
  Validation under the field, `color.error`: "Use a name without these characters: / \ * : < > | " ?" (from the
  device's path rules); "A name cannot end with a dot or
  a space."; "That name is taken."; too long: "Use a shorter name." The new folder is then selected.
* **Drag over the table** with files: the table panel takes the drop zone's drag-over look and a centred line
  "Drop to upload to /<folder>".
* **Not enough space** (`error.code` 6): the transfer row reads "Upload to /pictures failed: not enough space on the
  SD card"; the storage bar is not changed by the app.
* **Deleting a folder with content.** Body: "The folder “<name>” is not empty. Deleting it also deletes everything
  inside it. This cannot be undone." An empty folder: "The empty folder “<name>” will be deleted from the SD card."
* **Folders of other features** (`/hosts`, `/cache`, `/plugins`) are listed like any folder; deleting inside them is
  allowed and confirmed like any delete. A caption under the breadcrumb in those folders reads "The keyboard manages
  this folder. Changes here can remove profiles, icons or plugins." in `color.muted`.
* **Upload of many files.** Each file is one queued row; the second and later read "starts after <previous name>".

## Copy

"Files"; "The keyboard’s SD card: pictures, icons and plugin files."; "12.4 of 29.7 GB used"; "SD card"; "New
folder"; "Upload files"; "NAME", "SIZE", "MODIFIED"; "Download"; "Delete"; "Transfers"; "Clear finished"; "Upload to
/pictures · 1.5 of 2.4 MB · 1.1 MB/s"; "Upload to /pictures · starts after studio-desk.jpg"; "Queued"; "Cancel";
"Downloaded to ~/Downloads · 2 KB · 10:38"; "Done"; "Failed"; "Cancelled"; "Delete “lanterns.jpg”?"; "The file
“lanterns.jpg” will be deleted from the keyboard’s SD card. This cannot be undone."; "This folder is empty."; "No SD
card in the keyboard"; "Connect the keyboard to browse its SD card."; "Folder name"; "Drop to upload to /pictures";
"Uploaded <name>"; "Downloaded <name>"; "Deleted <name>"; "Show in Finder" ("Show in Explorer" on Windows).

## Open points

* Rename and move are not in the files contract and are not offered.
* The Modified column needs `mtime`; entries without it show "—" in `color.muted`.
