# IPC: `imaging.*`

Part of the m80d IPC API; framing, conventions and error codes: [`../IPC.md`](../IPC.md). Types:
`m80_ipc::api::imaging` (`host/crates/m80-ipc/src/api/imaging.rs`); served by
`host/crates/m80d/src/features/imaging/`; images by `host/crates/m80-image`. Contract:
`docs/contracts/imaging/ipc.md` (normative), examples `docs/contracts/imaging/fixtures/ipc_imaging_*.json`.

Wallpapers on the computer. No method talks to the device: the theme feature's profile section `theme.cbor`
carries the active scope's wallpapers as `wp` / `wp_rotate_s`, and the profile feature uploads their files
(`/cache/wallpapers/<sha256>`, 460,812 bytes each) before the COMMIT that names them. Every method works
without a device.

| method | params | result |
|---|---|---|
| `imaging.get` | `{"slot"?: Scope}` | `Wallpapers` |
| `imaging.inspect` | `{"path": text}` | `{"w", "h", "format": "png" \| "jpeg", "preview": {"w", "h", "png_base64"}}` |
| `imaging.add` | `{"path", "crop"?: Crop, "scope"?, "slot"?}` or `{"starter", "scope"?, "slot"?}` | `{"id", "state": Wallpapers}` |
| `imaging.remove` | `{"id", "scope"?, "slot"?}` | `Wallpapers` |
| `imaging.set` | `{"wallpapers"?: [id], "rotate_s"?: uint, "scope"?, "slot"?}` (one of the first three) | `Wallpapers` |
| `imaging.image` | `{"id", "size"?: 16–480, default 128}` | `{"w", "h", "png_base64"}` |

Topic **`imaging`**: notification method `imaging`, params the active scope's `Wallpapers`; sent on subscribe
and whenever its content changes (an edit of the active slot, a scope switch made anywhere, a theme change that
changes the default). The same content is never sent twice in a row.

## Types

* `Scope`: `"global"` | `"this_computer"`, the **theme's** active scope (`theme.get` `active.scope`).
* `Wallpaper`: `{"id", "name", "starter": bool, "sha256": 64 hex, "missing"?: true}`. `id` is a starter's
  (`contour`, `phase`, `orbit`, `tide`, `fold`, `lanes`) or the first 16 hex digits of the picture's device file
  hash. `missing` (only when true): the stored file has gone; such an entry is left out of the theme section.
  Its `sha256` is the file's if the service saw it since it started, else 64 zeros (`library.json` keeps names
  only).
* `Wallpapers`: `{"scope", "slot", "wallpapers": [Wallpaper], "rotate_s", "default": bool, "starters":
  [Wallpaper]}`; `slot` is the slot the list belongs to; `default` is true while the slot has never been written
  and so reads as the theme's `default-wallpaper` (a starter, else no wallpaper) with no rotation. The
  this-computer slot, while never written, reads as the global one (`default` then follows the global slot).
* `Crop`: `{"x", "y", "size"}`, a square in the picture's displayed pixels (EXIF orientation applied).

## Methods

**`imaging.get`** reads; `slot` reads that slot without switching anything.

**`imaging.inspect`** reads a PNG or JPEG for the crop dialog and stores nothing: its displayed size and a
preview whose longer side is `min(448, the picture's)`, RGB (RGBA only for a picture with transparency; a
transparent picture whose preview would not fit one IPC line, which only incompressible noise can do, is sent
flattened over black, as the wallpaper will be).

**`imaging.add`** with `path` reads the file (absolute, at most 64 MiB), decodes it (PNG or JPEG, sides up to
12,000 px, at most 48,000,000 px), crops it (`crop`, else the centred square), scales it to 480 x 480, flattens it
over black, darkens it until white text reaches 7:1 over the Home text region, dithers it to RGB565 and stores
the file as `<data dir>/wallpapers/<id>.m80i` with its name (the file name without extension, at most 48 bytes)
in `library.json`; then appends it. With `starter`, appends that starter. Adding what is listed changes nothing
and returns it. A 12-megapixel JPEG takes well under a second in a release build.

**`imaging.remove`** takes the id out of the slot; a picture no slot (of any install in this config file) lists
any more is deleted from the store. An id that is not listed changes nothing.

**`imaging.set`** replaces the list (`[]` = no wallpaper) and / or the interval (0, or 60–604800 s). With only
`scope` it switches the scope and changes no list.

**`scope`** (add, remove, set) makes that scope active for the theme and the wallpapers (the theme feature's
`theme.set {"scope"}`, called in process after the slot is written; if it fails, the slot write is undone and the
call fails with the theme's error), then edits that slot. **`slot`** (get, add, remove, set) reads or edits that
slot without switching; `slot` with `scope` is refused. Editing the inactive slot changes no section: while this
computer's scope is active and its slot was never written, an edit of the global slot first stores this computer's
slot as the copy it reads as (in the same config write), so what the keyboard shows stays as it was. When the global
slot was never written either, that copy is the theme's default this computer showed, now written (`default`
false, which the `imaging` notification reports).

**`imaging.image`** returns a wallpaper's device file (cropped, darkened, dithered: what the keyboard shows) as
an RGB PNG of `size` x `size`.

## Errors

| method | code | `data` | when |
|---|---|---|---|
| any | -32602 | `{"key"}` | an ill-typed param (`wallpapers[<i>]` for a list entry) |
| `inspect`, `add` | -32602 | `{"key": "path", "reason": "path"}` | not absolute, or a directory |
| `inspect`, `add` | -32602 | `{"key": "path", "reason": "too_large"}` | over 64 MiB, a side over 12,000 px, over 48,000,000 px |
| `inspect`, `add` | -32602 | `{"key": "path", "reason": "unsupported"}` | not a PNG or JPEG (message "not a PNG or JPEG file") |
| `inspect`, `add` | -32602 | `{"key": "path", "reason": "corrupt"}` | truncated or malformed |
| `inspect`, `add` | -32004 | — | the file cannot be read |
| `add` | -32602 | `{"key": "path"}` / `{"key": "starter"}` | neither / both of `path` and `starter`; an unknown starter |
| `add` | -32602 | `{"key": "crop", "reason": "outside"}` | `size` 0 or leaving the picture ("the crop square leaves the picture (W x H)") |
| `add`, `set` | -32602 | `{"key": "wallpapers", "reason": "full"}` | more than 64 |
| `remove` | -32602 | `{"key": "id", "reason": "unknown"}` | neither a starter nor a stored or listed picture |
| `set` | -32602 | `{"key": "wallpapers"}` | none of `wallpapers`, `rotate_s`, `scope` |
| `set` | -32602 | `{"key": "wallpapers[<i>]", "reason": "unknown" \| "duplicate"}` | an unknown id; an id twice |
| `set` | -32602 | `{"key": "rotate_s"}` | 1–59 or over 604800 |
| get, add, remove, set | -32602 | `{"key": "slot"}` / `{"key": "scope"}` | a bad `slot` or `scope`; `slot` with `scope` |
| `image` | -32602 | `{"key": "id"}` / `{"key": "size"}` | unknown id; `size` outside 16–480 |
| `image` | -32004 | — | the stored file is missing or unreadable |
| add, remove, set | -32004 | — | the store, `library.json` or `config.toml` could not be written: nothing changed |
| add, remove, set with `scope` | the theme's | the theme's | the theme feature refused the scope switch: the slot write was undone |

## Notes

* Edits run one at a time. A picture is processed before its edit starts; the stored file, `library.json`,
  `[imaging]` and the scope switch are written in that order, each undone if a later one fails.
* `ProfileSections::changed("theme")` is called when the active scope's keys (`wp`, `wp_rotate_s`, their files)
  differ from the last ones signalled: after an edit, a theme `active` notification, and the starters'
  processing at start. An edit of the inactive slot, or a switch between two slots that read the same, calls it
  not and sends no notification.
* Starters are processed once per process (`m80_image::wallpaper` of the embedded PNGs) and written to
  `<data dir>/wallpapers/starter-<id>.m80i` at start when their bytes differ; every method waits until then.
* Config (`config.toml`): `[imaging.global]` and `[imaging.computers.<host_key>]` (`host_key` = `[link] host_id`
  in lower case, `local` when empty), each `wallpapers = [ids]`, `rotate_s = n`; an absent table is a slot that
  has never been written. Other installs' entries are kept.
* `m80ctl imaging get [--slot S] | inspect PATH | add PATH [--crop x,y,size] | add --starter ID | remove ID |
  set [--ids a,b,…] [--rotate S] | image ID OUT.png [--size N]`, the editing commands with `[--scope S |
  --slot S]`; `--ids ''` sends `[]`.
* Logs never hold picture contents; file paths appear at `debug` only.
