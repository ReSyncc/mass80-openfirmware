# IPC: `imaging.*` (service ↔ UI/CLI)

Part of the imaging contract (`README.md`). JSON-RPC 2.0 over the m80d socket; framing, conventions and the error
table: `host/docs/IPC.md`. Rust types: `m80_ipc::api::imaging` (`Scope` is `m80_ipc::api::theme::Scope`). Examples:
`fixtures/ipc_imaging_*.json` (`fixtures/README.md`). No method talks to the device: the effective wallpapers reach
it inside the theme's profile section (README "The theme section keys").

| method | params | result |
|---|---|---|
| `imaging.get` | `{"slot"?: Scope}` | `Wallpapers` |
| `imaging.inspect` | `{"path": text}` | `{"w": uint, "h": uint, "format": "png" \| "jpeg", "preview": {"w": uint, "h": uint, "png_base64": text}}` |
| `imaging.add` | `{"path": text, "crop"?: Crop, "scope"?: Scope, "slot"?: Scope}` or `{"starter": text, "scope"?, "slot"?}` | `{"id": text, "state": Wallpapers}` |
| `imaging.remove` | `{"id": text, "scope"?: Scope, "slot"?: Scope}` | `Wallpapers` |
| `imaging.set` | `{"wallpapers"?: [text], "rotate_s"?: uint, "scope"?: Scope, "slot"?: Scope}` (at least one of the first three) | `Wallpapers` |
| `imaging.image` | `{"id": text, "size"?: uint}` | `{"w": uint, "h": uint, "png_base64": text}` |

Notification topic **`imaging`** (via `subscribe`); the notification method is also `imaging`, its params the whole
`Wallpapers`, sent on subscribe and whenever any member changes (an edit, a scope switch made anywhere, a theme
change that changes the default). Example: `fixtures/ipc_imaging_notification.json`.

## Types

| type | shape |
|---|---|
| `Scope` | `"global"` \| `"this_computer"` — the **theme's** active scope (README "Scope") |
| `Wallpaper` | `{"id": text, "name": text, "starter": bool, "sha256": hex, "missing"?: bool}` — `id`: a starter's id (`contour` …) or 16 hex digits; `name`: at most 48 bytes of UTF-8; `sha256`: 64 hex digits of the device file; `missing` true when the stored file has gone (left out of the section), absent = false |
| `Wallpapers` | `{"scope": Scope, "slot": Scope, "wallpapers": [Wallpaper], "rotate_s": uint, "default": bool, "starters": [Wallpaper]}` — `scope`: the active scope; `slot`: the slot `wallpapers`, `rotate_s` and `default` belong to (the active one unless `slot` was asked for); `wallpapers`: that slot's list in rotation order, the first shown when `rotate_s` is 0; `default`: the slot has never been written and the list is the theme's `default-wallpaper`; `starters`: the six built-in pictures, always, in `design/assets/wallpapers/wallpapers.json` order |
| `Crop` | `{"x": uint, "y": uint, "size": uint}` — a square in the picture's displayed pixels (EXIF orientation applied, as `imaging.inspect` reports `w` and `h`) |

## Methods

**`imaging.get`** — never fails (except a bad `slot`); works without a device. With `slot`, that slot (README "Scope":
the this-computer slot as the copy of the global one while never written); nothing changes.

**`imaging.inspect`** — reads a picture for the crop dialog without storing anything: its displayed size and a
preview PNG whose longer side is `min(448, the picture's)` (448 keeps the worst case under the 1 MiB line limit). Runs
off the controller task.

**`imaging.add`** — with `path`: decodes the picture, crops it (`crop`, or the centred square), processes it into a
480 x 480 device image (README "Recipes" `wallpaper`), stores it and appends it to the slot's list; with `starter`:
appends that starter. Adding a picture or starter already in the list changes nothing and returns it. Runs off the
controller task; typically under 2 s for a 12-megapixel JPEG. The result's `id` is the added (or already listed)
wallpaper's.

**`imaging.remove`** — takes the wallpaper out of the slot's list; a picture no slot lists any more is deleted from
the store. Removing an id that is not in the list changes nothing.

**`imaging.set`** — `wallpapers` replaces the slot's list (order = rotation order; `[]` = no wallpaper), `rotate_s`
the interval: 0 (no rotation) or 60–604800 seconds (the app offers 0, 600, 3600, 86400). Members not given keep
their value. With only `scope` it switches the scope and changes no list.

**`scope`** (on `add`, `remove`, `set`): makes that scope active for the theme and the wallpapers (through the theme
feature, README "Scope"), then edits that scope's slot. The this-computer slot, while never written, starts as a
copy of the global one. Without `scope` the active scope's slot is edited.

**`slot`** (on `get`, `add`, `remove`, `set`; the gaps1 contract's row 7 rules for theme and power): reads or edits that
slot **without switching the scope**. Editing the inactive slot changes no section and sends no notification (the
result is that slot). `slot` together with `scope` → `-32602` `data.key: "slot"`.

**`imaging.image`** — a wallpaper's device image (as the keyboard shows it: cropped, darkened, dithered) as a PNG,
`size` x `size` pixels, `size` 16–480 (default 128). For thumbnails (128 for the 64 px thumbnail at 2x) and the Home
preview (270, 280, at the window's scale).

## Errors

Codes are the existing ones of `host/docs/IPC.md` §4; this feature adds none.

| method | code | when |
|---|---|---|
| any | -32602 | ill-typed params; `data.key` names the param |
| `imaging.inspect`, `imaging.add` | -32602 | `path` not absolute or a directory (`data: {"key": "path", "reason": "path"}`); larger than 64 MiB, a side above 12,000 px or more than 48,000,000 px (`reason` `too_large`); not PNG or JPEG (`reason` `unsupported`, `fixtures/ipc_imaging_add_error_unsupported.json`); truncated or malformed (`reason` `corrupt`) |
| `imaging.inspect`, `imaging.add` | -32004 | the file is unreadable |
| `imaging.add` | -32602 | both or neither of `path` and `starter`; `crop` with `size` 0 or leaving the picture (`data: {"key": "crop", "reason": "outside"}`, `fixtures/ipc_imaging_add_error_crop.json`); an unknown `starter` (`data.key: "starter"`); the list already holds 64 (`data: {"key": "wallpapers", "reason": "full"}`) |
| `imaging.remove` | -32602 | `id` neither a starter nor a stored picture (`data: {"key": "id", "reason": "unknown"}`) |
| `imaging.set` | -32602 | no `wallpapers`, `rotate_s` or `scope`; an unknown id (`data: {"key": "wallpapers[<i>]", "reason": "unknown"}`, `fixtures/ipc_imaging_set_error_unknown.json`); an id twice (`reason` `duplicate`); more than 64 (`reason` `full`); `rotate_s` 1–59 or above 604800 (`data.key: "rotate_s"`); a bad `scope` (`data.key: "scope"`) |
| `get`, `add`, `remove`, `set` | -32602 | a bad `slot`, or `slot` with `scope` (`data.key: "slot"`, `fixtures/ipc_imaging_set_slot_error.json`) |
| `imaging.image` | -32602 | unknown `id` (`data.key: "id"`); `size` outside 16–480 (`data.key: "size"`) |
| `imaging.image` | -32004 | the stored file is missing or unreadable |
| `add`, `remove`, `set` | -32004 | the store, `library.json` or `config.toml` could not be written (nothing changed) |
| `add`, `remove`, `set` with `scope` | the theme's error | the theme feature refused the scope switch (`theme.set`'s code and data; the slot write is undone) |

## Clarifications

* **Atomicity** — every edit is all-or-nothing: the picture is processed first (no lock held), then, under the
  feature's lock, the stored file is written, then `[imaging]` (through `crate::config::edit_section`), then the scope
  switch if any, each undone on a later failure; then `ProfileSections::changed("theme")`, then the `imaging`
  notification. Edits are applied one at a time in arrival order.
* **Device delivery** — no method waits for the device; all work without one. The profile feature syncs the changed
  `theme.cbor` and uploads the files the card lacks (now if linked, else after the next handshake); its `profile`
  topic reports the sync. A slot change that does not change the effective keys (an edit of the other scope's slot)
  changes no section.
* **Scope views in the app** — like the theme's (`docs/contracts/theme/ipc.md` "Scope", `design/patterns/scope.md`) with
  the gaps1 contract's `slot`: the "All computers" view of a computer that uses its own wallpapers reads
  `imaging.get {"slot": "global"}` and edits with `"slot": "global"`; the app sends `slot` only when the service reported
  `slot` in `Wallpapers`.
* **Images in results** are PNG, 8-bit RGB (RGBA only where a picture has transparency), base64 without line breaks.
  The largest result (`imaging.image` 480, a noise picture) stays under 1 MiB.
* **Logs** never contain picture contents; file paths appear at `debug` only.
* `m80ctl imaging get | inspect <path> | add <path> [--crop x,y,size] [--scope s] | add --starter <id> [--scope s] |
  remove <id> [--scope s] | set [--ids a,b,…] [--rotate <s>] [--scope s] | image <id> <out.png> [--size n]` maps
  one-to-one onto these methods (`image` writes the decoded PNG to `out.png`; `--ids ''` sends `[]`).
