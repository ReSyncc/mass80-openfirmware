# IPC: `deck.*` (service ↔ UI/CLI)

Part of the Deck contract (`README.md`). JSON-RPC 2.0 over the m80d socket; framing, conventions and the error
table: `host/docs/IPC.md`. Rust types: `m80_ipc::api::deck`. Examples: `fixtures/ipc_deck_*.json`
(`fixtures/README.md`). Byte strings are lowercase hex text (`sha256` 64 digits). Times are the service's wall
clock, Unix ms. No method waits for the keyboard: the layout reaches it through the profile sync (README "The
layout's path to the keyboard"), and every method works without a keyboard.

| method | params | result |
|---|---|---|
| `deck.get` | — | `{"pages": [PageCfg], "rev": uint, "delivery": Delivery}` |
| `deck.set` | `{"pages": [PageCfg]}` | `{"rev": uint, "pages": [PageCfg]}` — validated, stored in this computer's profile, icons rendered, handed to the profile sync |
| `deck.actions` | — | `{"types": [ActionType]}` — built-in types in the order below, then plugin types by `id` |
| `deck.icons.search` | `{"q": text, "limit"?: uint}` | `{"icons": [IconInfo], "total": uint, "matches": uint}` |
| `deck.icons.preview` | `{"src": IconSrc, "size": uint}` | `{"png_base64": text, "tint": bool}` |
| `deck.test` | `{"action": Action, "button"?: text}` | `{"ok": bool, "result": Result, "detail": text, "ms": uint \| null, "log": text}` |
| `deck.log` | `{"limit"?: uint}` | `{"entries": [LogEntry]}` — newest first |
| `deck.log_clear` | — | `{}` (GAPS row 13) |

Notification topic **`deck`** (via `subscribe`); the notification method is also `deck`, params exactly one of:

| params | sent when |
|---|---|
| `{"rev": uint}` | the stored configuration changed (`deck.set`, `profile.import`) |
| `{"delivery": Delivery}` | `delivery` changed |
| `{"result": LogEntry}` | a run ended or was refused (a press or `deck.test`); the same entry `deck.log` then lists first |
| `{"state": {"button": text, "state": ButtonState \| null}}` | a button's live state changed (a toggle flipped, a plugin set it) |
| `{"input": {"page": text, "button": text, "ev": text, "press": uint}}` | an INPUT arrived from the keyboard |
| `{"log_cleared": true}` | `deck.log_clear` |

On subscribe the current `{"rev"}` and then `{"delivery"}` are sent right away. Examples:
`fixtures/ipc_deck_notification_*.json`.

## Types

| type | shape |
|---|---|
| `PageCfg` | `{"id": text, "name": text, "cols": uint, "rows": uint, "buttons": [ButtonCfg]}` |
| `ButtonCfg` | `{"id": text, "x": uint, "y": uint, "w": uint, "h": uint, "label": text, "hue": uint, "bg": uint \| null, "fg": uint \| null, "kind": "push" \| "toggle" \| "folder", "target": text \| null, "action": Action \| null, "icon_src": IconSrc \| null, "icon_fill": bool, "icon": hex \| null, "imported": bool, "state": ButtonState \| null}` |
| `Action` | `{"type": text, "params": object}` (README "Action types") |
| `IconSrc` | text: `"lib:<icon id>"` (a library icon), `"img:<sha256 hex>"` (an image the service holds), or, in `deck.set` and `deck.icons.preview` only, an absolute local path of a PNG, JPEG or SVG file |
| `IconInfo` | `{"id": text, "name": text, "pack": text}` — `id` `<pack>/<name>` (e.g. `lucide/square-terminal`); `name` the words of the icon (`square terminal`) |
| `ActionType` | `{"id": text, "name": text, "plugin": text \| null, "params": JSON-Schema, "state": "press" \| "reported"}` |
| `ButtonState` | `{"on"?: bool, "label"?: text, "hue"?: uint, "badge"?: text, "progress"?: uint}` — the live values the service sends with STATE_SET; a key is absent when that property shows the layout's value |
| `Delivery` | `{"state": "delivered" \| "sending" \| "waiting" \| "unsupported" \| "failed", "message": text \| null}` |
| `Result` | `"ok"` \| `"failed"` \| `"refused"` |
| `LogEntry` | `{"t_ms": uint, "button": text \| null, "label": text, "page": text \| null, "action": Action \| null, "source": "press" \| "long" \| "test", "ok": bool, "result": Result, "detail": text, "ms": uint \| null}` |

**`PageCfg` and `ButtonCfg`.** `deck.get` and the `deck.set` result write every member. In `deck.set` params the
optional members may be absent and mean: `w`, `h` 1; `label` `""` (no label); `hue` 0; `bg`, `fg`, `target`,
`action`, `icon_src` null; `icon_fill` false. `icon`, `imported` and `state` are read-only: the service fills them
and ignores them in `deck.set` params, except `"imported": false`, which confirms an imported button (`deck.set`).
Meanings:

* `x`, `y`: the cell column and row (0-based) of the top-left cell; `w`, `h` the span in cells. Pages after the first
  reserve cell (0, 0) for the Back tile.
* `label`: 0–48 bytes of UTF-8 without control characters; the keyboard draws it upper case in `type.mono-s` when the
  cells are 80 px or more (`design/components/keyboard/tile.md`).
* `hue`: hue index 0–8 (`docs/contracts/theme/README.md` "Hue index"). `bg`, `fg`: own colours `0xRRGGBB`
  (`"Custom colours"` in the editor); each one, when not null, wins over the hue-derived background or content colour.
* `target`: folders only, the id of the page the folder opens (not the first page).
* `action`: what a press runs; null for folders (and allowed for push and toggle: a press is then refused
  `no action`).
* `icon_src`: what the icon is made from; `icon_fill` true: an image fills the whole tile body (no label drawn);
  `icon`: the SHA-256 of the rendered icon file the keyboard draws (null: no icon).
* `imported`: the button came from an imported profile and has not been tested or confirmed on this computer: a
  press is refused (`not tested on this computer`) until then (README "Import and export").
* `state`: the button's live state (`ButtonState`), null when none.
* Buttons are stored and returned in (`y`, `x`) order within their page; pages in the order given.

**`ActionType`.** `id`: built-in types are bare words (below); plugin types are `<plugin id>.<name>`. `name`: the
label of the editor's Action select. `plugin`: the plugin id, null for built-ins. `params`: a JSON-Schema (draft
2020-12) of the action's `params`; for plugin types it uses only the **form subset**: a top-level `"type":
"object"` with `properties` and `required`, each property one of `string` (optional `enum`, `maxLength`), `integer`
or `number` (optional `minimum`, `maximum`), `boolean`, each with optional `title`, `description`, `default`; nothing
nested. The editor generates plugin forms from it (`design/screens/desktop/quick-actions.md`: string → text field,
number → stepper, boolean → switch, enum → select). `state`: how a toggle with this action decides on or off
(README "Toggles and live state"): `press` (the service flips it after every successful run) or `reported` (the
action type reports it). Built-in types (`fixtures/ipc_deck_actions.json`; schemas there):

| id | name (Action select) | `params` |
|---|---|---|
| `command` | Run a command | `{"program": text, "args"?: [text], "cwd"?: text, "env"?: {text: text}}` |
| `open` | Open a file, app or link | `{"target": text}` |
| `hotkey` | Press a hotkey | `{"keys": [text]}` |
| `media` | Press a media key | `{"key": "play_pause" \| "next" \| "previous" \| "stop" \| "volume_up" \| "volume_down" \| "mute"}` |
| `text` | Type text | `{"text": text}` |
| `page` | Go to a page | `{"page": text}` |
| `multi` | Several steps | `{"steps": [Action], "delay_ms"?: uint}` |

**`Delivery`** — whether the keyboard has this configuration (README "Delivery"): `delivered` the keyboard confirmed
the profile that holds this `rev`'s section (also when no keyboard is linked now); `sending` a keyboard that can show
Quick Actions is linked and the sync carrying it is pending or running; `waiting` no keyboard is linked; `unsupported`
the linked keyboard lacks the `deck` or `profile` capability; `failed` the last sync attempt failed (`message`: the
profile feature's error message). `message` is null except for `failed`.

**`LogEntry`** — one run or refusal. `button`, `label`, `page`: the button as it was (`button` null and `label` `""`
for a `deck.test` without `button`; `page` null for tests). `action`: the action that ran (null when none was
configured). `source`: `press` (the run event was an `up`), `long` (a `long`), `test` (`deck.test`). `ok` is true
exactly when `result` is `ok`. `detail`: why it failed or was refused (the texts of README "Running a press" and
"Action types"), `""` for a success; at most 200 bytes. (*Amended on 2026-11-15, design hand-off:* `detail` keeps the
full text — code, signal, step, the system's message — for the app's activity list; only the keyboard's ACK `reason`
uses the short form of README "The keyboard's reasons".) An entry is written when its run ends, so a run still going
has none yet. `ms`: how long the run took, from the run event to its end; null when it did not start (`refused`).

## Methods

**`deck.get`** — never fails. Before the first `deck.set` the configuration is one empty page
`{"id": "main", "name": "Main", "cols": 4, "rows": 4, "buttons": []}` with `rev` 0.

**`deck.set`** — replaces this computer's whole configuration. All rules below are checked first; the first problem
is reported (`-32602`, `data.key` names it, e.g. `"pages[0].buttons[2].hue"`, with `data.reason` where listed) and
nothing changes. Then: images given by path are imported (decoded, scaled so the longer side is at most 448 px, kept
as PNG; `icon_src` becomes `img:<sha256 of that PNG>`), icons are rendered (README "Icons"), the configuration is
stored, `rev` is incremented if anything changed, live states of buttons that are gone or no longer toggles are
dropped, and the section is handed to the profile sync (`changed("deck")`, only when its bytes changed). The result
is the stored configuration, as `deck.get` would give it. A stored button's `imported` mark stays unless the params
carry `"imported": false` for it (the person opened that button in the editor and saved: confirmed) or its `action`
changed; a button that was not stored before is never imported; `"imported": true` in params never sets the mark.
Rules:

| key | rule | `data.reason` |
|---|---|---|
| `pages` | an array of 1–16 pages | |
| `pages[i].id` | 1–32 bytes, `[A-Za-z0-9_-]+`, unique among the pages | |
| `pages[i].name` | 1–48 bytes of UTF-8 after trimming, no control characters | |
| `pages[i].cols`, `.rows` | 1–6 | |
| `pages[i].buttons` | an array of at most 36 | |
| `…buttons[j].id` | 1–32 bytes, `[A-Za-z0-9_-]+`, unique across **all** pages | |
| `…buttons[j].x`, `.y`, `.w`, `.h` | `w`, `h` 1–6; the footprint inside the grid (reported on `x` or `y`, `w` or `h`) | |
| `…buttons[j].x` | the footprint overlaps a button listed before it | `overlap` |
| `…buttons[j].x` | the footprint covers cell (0, 0) of a page after the first (the Back tile) | `back` |
| `…buttons[j].label` | 0–48 bytes of UTF-8, no control characters | |
| `…buttons[j].label` | neither a label nor an `icon_src` | `empty` |
| `…buttons[j].hue` | 0–8 | |
| `…buttons[j].bg`, `.fg` | null or 0–16777215 | |
| `…buttons[j].kind` | `push`, `toggle` or `folder` | |
| `…buttons[j].target` | folders: the id of a page of this configuration other than the first; others: null | |
| `…buttons[j].action` | folders: null (`folder`); push and toggle: null or a valid action (below) | `folder` |
| `…buttons[j].icon_src` | `lib:` an icon of the library | `unknown_icon` |
| `…buttons[j].icon_src` | `img:` an image the service holds | `missing` |
| `…buttons[j].icon_src` | a path: absolute (`absolute`); a readable file of at most 20 MiB (`unreadable`); a PNG, JPEG or SVG the service can decode (`not_image`) | as stated |
| `…buttons[j].icon_fill` | true only with an image (`img:` or a path) | `image_only` |
| `…action.type` | a built-in id, a registered plugin type, or any other text matching `[a-z0-9_-]+\.[a-z0-9_.-]+` (a plugin type not loaded now: stored as is, its `params` an object of at most 16 KiB encoded) | |
| `…action.params.<member>` | the type's rules (README "Action types"); for an action that is new or differs from the stored action of the same button id, also that `program`, `cwd` and an `open` path target exist on this computer (an unchanged action is not checked again, so an imported one whose program is missing here does not block other edits) | `absolute`, `missing`, `keys` and as listed there |

**`deck.actions`** — the built-in types, then every registered plugin type (README "Seams"). Example:
`fixtures/ipc_deck_actions.json`; with a plugin type registered, `fixtures/ipc_deck_actions_plugin.json`.

**`deck.icons.search`** — searches the icon library that ships with the service (README "Icons", `host/assets/icons/`).
`q` is trimmed and split at whitespace; an icon matches when every word is a case-insensitive substring of its `name`
or of one of its tags. Order: `name` equal to `q`, then `name` starting with `q`, then other `name` matches, then tag
matches; ties by `name`. An empty `q` gives the library's suggested icons in their order, then every other icon by
`name`. `limit`: 1–200, default 48. `total`: icons in the library (the search field's placeholder, "Search 1,200
icons"); `matches`: how many matched (`total` for an empty `q`).

**`deck.icons.preview`** — a PNG of the icon at `size` × `size` (8–152) for the editor. A library icon: white with
the glyph in the alpha channel, `tint` true (the app tints it with the button's hue, as the keyboard does); an image:
full colour, centre-cropped to a square, `tint` false. Errors as for `icon_src` in `deck.set` (`data.key` `"src"`).

**`deck.test`** — runs `action` once, now, on this computer, exactly as a press would (same executor, same rules),
except that it is never refused because the computer is locked (the person is at the computer) and never sends an ACK.
It waits for the run to end, at most 10 s; a run still going then is answered `ok` with `detail` `"still running"`
and keeps running (it is logged when it ends). `log`: the last 4096 bytes of the program's output (stdout and stderr
together) for `command`, `""` otherwise. With `button` given (an id of the stored configuration whose `action` equals
`action`), the button's `imported` mark is cleared (whatever the outcome) and the entry's `button`, `label` are that
button's. Refused only when the type is not available (`result` `refused`, `detail` `action not available`).

**`deck.log`** — the most recent runs and refusals, newest first, at most `limit` (1–500, default 200). The service
keeps the last 500 across restarts.

**`deck.log_clear`** — removes every entry (memory and disk) and sends `{"log_cleared": true}`.

## Errors

Codes are the existing ones of `host/docs/IPC.md` §4; this feature adds none.

| method | code | when |
|---|---|---|
| any | -32602 | ill-typed params; `data.key` names the param |
| `deck.set` | -32602 | a rule of the table above (`fixtures/ipc_deck_set_error_*.json`); nothing changed |
| `deck.set` | -32004 | the configuration or an image could not be written (nothing changed) |
| `deck.icons.search` | -32602 | `limit` outside 1–200 (`data.key: "limit"`) |
| `deck.icons.preview` | -32602 | `size` outside 8–152 (`"size"`); `src` as `icon_src` in `deck.set` (`"src"`, same reasons) |
| `deck.test` | -32602 | `action` invalid (`data.key` `"action.params.program"` etc., as `deck.set`); `button` not a stored button with that action (`"button"`) |
| `deck.log` | -32602 | `limit` outside 1–500 (`"limit"`) |
| `deck.log_clear` | -32004 | the log file could not be removed (the in-memory log is cleared anyway) |

## Clarifications

* `deck.set` returns once stored; the keyboard shows the layout when its profile sync commits (`delivery`).
* The editor keeps unsaved drafts itself (local storage) and the "Not tested" mark too (`design/patterns/trust.md`,
  GAPS row 15); the service stores neither.
* `m80ctl deck get | set <file.json> | actions | icons <q> [--limit N] | preview <src> <size> <out.png> |
  test <action.json> [--button ID] | log [--limit N] | log-clear` maps one-to-one onto these methods (`set` reads a
  file holding `{"pages": [...]}`).
