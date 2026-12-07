# IPC: `theme.*` (service ↔ UI/CLI)

> **Accepted with changes** (2026-11-13), part of the theme contract (`README.md`, "Review
> record").

JSON-RPC 2.0 over the m80d socket; framing, conventions and the error table: `host/docs/IPC.md`. Rust types:
`m80_ipc::api::theme`. Examples: `fixtures/ipc_theme_*.json` (`fixtures/README.md`). No method talks to the
device: the effective theme and the user themes reach it as the profile section `theme.cbor` through the
profiles feature.

| method | params | result |
|---|---|---|
| `theme.list` | — | `{"themes": [ThemeInfo]}` — built-ins first in the order graphite, slate, midnight, ember, paper, then user themes by `id` |
| `theme.get` | `{"id"?: text, "slot"?: Scope}` | `{"id": text, "builtin": bool, "source": ThemeSource, "theme": ResolvedTheme \| null, "errors": [Problem], "active": Active, "slots": {"global": text, "this_computer": text \| null}}` — `id` … `errors` describe the requested theme (default: the active one; with `slot`, the one that slot puts in effect); `active` is always the theme in effect; `slots` the id each slot holds as stored |
| `theme.set` | `{"id"?: text, "scope"?: "global" \| "this_computer", "slot"?: "global" \| "this_computer"}` (at least `id` or `scope`) | `{"active": Active}` (validated + persisted + handed to the profile; error -32602 with `data.key`) |
| `theme.import` | `{"path": text, "replace"?: bool}` | `{"id": text}` (the source is checked, resolved, validated and stored; not activated) |
| `theme.export` | `{"id": text, "path": text}` | `{}` (writes the theme source as a JSON file) |
| `theme.delete` | `{"id": text}` | `{}` (user themes only; deleting the active theme falls back to graphite) |
| `theme.validate` | `{"source": object}` | `{"valid": bool, "errors": [Problem], "theme": ResolvedTheme \| null}` (stores nothing) |
| `theme.save` | `{"source": object, "replace"?: bool}` | `{"id": text}` (exactly `theme.import` with the source given inline; not activated) |

Notification topic **`theme`** (via `subscribe`); the notification method is also `theme`, params exactly one of
`{"active": Active}` (the effective theme changed: `theme.set`, a scope switch, a pick on the keyboard, an import
replacing the active theme, or deleting it) and `{"themes": [ThemeInfo]}` (the set of themes changed: an import
or a delete). When one change affects both, `active` is sent first. On subscribe the current values are sent
right away, `active` first, then `themes`. Example: `fixtures/ipc_theme_notification.json`.

## Types

| type | shape |
|---|---|
| `ThemeSource` | the theme source object, `format` 1 (`README.md` "Theme source") |
| `ResolvedTheme` | the resolved theme object, `format` 1 (`README.md` "Resolved theme"; `fixtures/resolved_<id>.json`) |
| `Scope` | `"global"` \| `"this_computer"` |
| `Active` | `{"id": text, "scope": Scope, "theme": ResolvedTheme}` |
| `ThemeInfo` | `{"id": text, "name": text, "scheme": "dark" \| "light", "builtin": bool, "on_keyboard": bool, "theme": ResolvedTheme \| null, "errors": [Problem]}` — `theme` is null exactly when `errors` is not empty (a stored user theme that fails the current rules); `on_keyboard`: the theme is in this computer's section (every built-in; a valid user theme among the first 8 by `id`, README "User themes in the section"), false for the ninth and later and for invalid ones |
| `Problem` | `{"rule": text, "keys": [text], "message": text}` |

`Problem.rule` is `source` for a structural problem (`README.md` "Theme source": missing, unknown, duplicated
or ill-typed member, a `format` other than 1, malformed colour, bad enum value, bad `id`, a `name` that is blank
or longer than 48 bytes of UTF-8, not a JSON object or not valid JSON); `keys` is then the offending member as a
dotted path (`["neutrals.bg"]`, `["switches.radius"]`, `["format"]`, `["name"]`), or `[]` when the whole document
is at fault. Otherwise `rule` is one of the validation rules `text-contrast`, `muted-contrast`, `hue-contrast`,
`on-contrast`, `distinct-surfaces`, `surface-step`, `line-step`, and `keys` the two colours of the failed check
(`["muted", "surface"]`; for the neutral hue the alias names, e.g. `["hue-neutral", "surface"]`). `message` is for
humans (e.g. `"muted-contrast: muted on surface is 1.00:1, needs 4.5:1"`); do not parse it. The generated
`fixtures/invalid_<case>.json` are the authority for exact rules, keys and messages.

## Errors

Codes are the existing ones of `host/docs/IPC.md` §4; this feature adds none.

| method | code | when |
|---|---|---|
| any | -32602 | ill-typed params; `data.key` names the param |
| `theme.get` | -32602 | unknown `id` (`data.key: "id"`) |
| `theme.set` | -32602 | neither `id` nor `scope`, or unknown `id` (`data.key: "id"`); a stored theme that fails validation (`data: {"key": "id", "errors": [Problem]}`); bad `scope` (`data.key: "scope"`) |
| `theme.set` | -32004 | the configuration could not be written (nothing changed) |
| `theme.import` | -32602 | `path` not absolute, a directory, or larger than 64 KiB (`data.key: "path"`); invalid JSON, a structural problem or a failed validation rule (`data: {"key": "path", "errors": [Problem]}`); `id` of a built-in theme, or of an existing user theme without `"replace": true` (`data.key: "id"`) |
| `theme.import` | -32004 | the file is unreadable, or the theme store is not writable (nothing stored) |
| `theme.export` | -32602 | unknown `id` (`data.key: "id"`); `path` not absolute or an existing directory (`data.key: "path"`) |
| `theme.export` | -32004 | the file could not be written (no partial file is left) |
| `theme.delete` | -32602 | `id` of a built-in theme (`data: {"key": "id", "reason": "builtin"}`, `fixtures/ipc_theme_delete_builtin_error.json`) or of no theme (`data: {"key": "id", "reason": "unknown"}`) |
| `theme.delete` | -32004 | the theme store or the configuration could not be written (nothing deleted) |
| `theme.validate` | -32602 | `source` absent (`data.key: "source"`). Anything else, including a non-object, is answered with a result. |
| `theme.get` | -32602 | `id` and `slot` together, or a bad `slot` (`data.key: "slot"`) |
| `theme.set` | -32602 | `slot` without `id` (`data.key: "id"`); `slot` with `scope`, or a bad `slot` (`data.key: "slot"`; `docs/contracts/gaps1/fixtures/ipc_theme_set_slot_error.json`); otherwise as `theme.set {"id"}` |
| `theme.save` | -32602 | `source` absent or larger than 64 KiB serialised compactly (`data.key: "source"`); a structural problem or a failed validation (`data: {"key": "source", "errors": [Problem]}`); the id of a built-in theme, or of an existing user theme without `"replace": true` (`data.key: "id"`) |
| `theme.save` | -32004 | the theme store is not writable (nothing stored) |

## Clarifications

* **Scope** — identical to power (`docs/contracts/power/ipc.md`); this method, not `profile.settings_scope`, is
  authoritative. The service keeps two slots (global, this computer), each holding a theme `id`, and one
  *active scope*. `theme.set` with a `scope` makes that scope active and, with an `id`, sets that slot;
  `theme.set {"scope": …}` alone is how to switch scope and keeps the slot's theme
  (`fixtures/ipc_theme_set_scope_only.json`). Without `scope`, `id` goes to the active scope's slot. The "this
  computer" slot starts as a copy of the global one the first time it is used. The effective theme is the active
  slot's theme, and it is the top-level theme of this computer's profile section. Initial state: global scope,
  `graphite`. If a slot names a theme that no longer exists or no longer validates, the effective theme is
  `graphite` until the slot is set again.
* **Global is per service install (accepted for v1).** Each computer's service keeps its own global slot;
  nothing synchronises global slots between computers, exactly as for power.
* **Atomicity** — every method is all-or-nothing. `theme.set` validates first, then persists slots and scope
  (`[theme]` section of `config.toml`), then signals the profile feature (`ProfileSections::changed("theme")`,
  which never fails or waits; the profile feature then calls the theme's `SectionProvider::build`), then
  notifies; if the write fails nothing changed and nothing is sent. `theme.import` stores the source only after it passed every
  check; `theme.export` writes a temporary file next to `path` and renames it into place; `theme.delete`
  removes the stored source and repoints slots in one step.
* **Device delivery** — no method waits for the device, and all work without one. The profile feature syncs a
  changed `theme.cbor` (now if linked, otherwise after the next HELLO); its `profile` topic reports the sync.
  The section carries the effective theme and, in `alt`, up to 8 user themes (`README.md` "User themes in the
  section"), so `theme.set`, `theme.import` and `theme.delete` can each change it. Setting the theme that is
  already effective changes nothing (same section bytes, same profile rev) and sends no notification.
* **Picks on the keyboard** arrive through the settings-device contract (`docs/contracts/settings-device/`): the
  theme feature registers a `DeviceSettingHandler` for the key `theme`, whose value is the picked id (text). The
  handler applies a pick exactly like `theme.set {"id"}` on the active scope (slot, persistence, `changed`, the
  `active` notification) and answers ok; the resulting section reaches the device by the normal profile sync. It
  rejects, changing nothing, a value that is not a text (reason `not a theme id`), an unknown id (`unknown
  theme`) and a stored theme that fails validation (`theme needs fixing`); the keyboard then reverts to its
  section's theme and shows "Theme failed: <reason>". Setting the effective theme again is ok and changes nothing.
  *Amended on 2026-11-15 (design hand-off, `design/foundations/wording.md` "Toast reasons (keyboard)"):* a value that
  is not a text is rejected with `unknown theme` (not `not a theme id`); a configuration that cannot be written stays
  `could not save` (as built).
* **The other slot** (*added by `docs/contracts/gaps1/` "Row 7"*) — `theme.get {"slot"}`: `id` … `errors` describe the
  theme that slot puts in effect (its theme, or `graphite` when that theme is gone or fails validation, as for the
  active slot); `active` is unchanged. `slots` (every `theme.get`): the id each slot holds as stored;
  `this_computer` is null while that slot was never set (it is then a copy of the global one). `theme.set {"id",
  "slot"}` sets that slot's theme without switching the scope. The active slot: exactly `theme.set {"id"}`. The
  inactive slot: only the configuration changes (the section, which carries the effective theme, does not; no
  notification); an edit of the global slot while the "this computer" scope is active and its slot was never set
  first stores that slot as the copy of the global one, so the theme in effect does not change. Same validation
  and errors as `theme.set {"id"}` otherwise. A client sends `slot` only to a service that reported `slots` (an
  older one ignores the param). Examples: `docs/contracts/gaps1/fixtures/ipc_theme_get_slot.json`,
  `ipc_theme_set_slot.json`, `ipc_theme_set_slot_error.json`.
* **`theme.save`** (*added by `docs/contracts/gaps1/` "Row 40"*) — exactly `theme.import` with the source given
  inline: the same structural check, resolution and validation, the same rules for a built-in id and an existing
  user id (refused without `"replace": true`), the same storage (the canonical file `<data dir>/themes/<id>.json`),
  not activated; replacing the effective theme updates the section and sends `active` before `themes`, as import
  does. The source, serialised compactly, is at most 64 KiB. Examples: `docs/contracts/gaps1/fixtures/
  ipc_theme_save*.json`.
* **`theme.delete`** — removes a stored user theme. Built-in themes cannot be deleted. Every slot naming the
  deleted theme is set to `graphite`; if it was the effective theme, the profile section changes and an `active`
  notification precedes the `themes` notification. Deleting a theme that is not in effect still changes the
  section (`alt`).
* **`theme.validate`** — never stores and never fails for a bad theme. A structurally invalid source gives
  `{"valid": false, "errors": [one Problem with rule "source"], "theme": null}`: structural checking stops at
  the first problem, and when a source has several, which one is reported is not part of the contract. A source
  that resolves but fails validation gives `valid: false`, every failed check in the order of `README.md`
  "Validation", and the resolved `theme` (so an editor can preview it;
  `fixtures/ipc_theme_validate_invalid.json`). A valid source gives `{"valid": true, "errors": [], "theme": …}`
  (`fixtures/ipc_theme_validate_ok.json`). `theme.import` applies exactly the same checks and reports the same
  problems in `data.errors`.
* **Built-in themes are read-only.** Their ids (`graphite`, `slate`, `midnight`, `ember`, `paper`) are reserved:
  no import can replace them and no delete removes them. They come from `design/tokens/themes/<id>.json`,
  embedded in the service at build time and resolved with the service's own resolver; the service carries no
  hand-copied colour. They can be exported, e.g. as the starting point of a user theme with a new `id`.
* **User themes** are stored as their sources in the service's data directory and resolved when loaded.
  `theme.import` with `"replace": true` over an existing user theme replaces it; if it is the effective theme,
  the profile section is updated and an `active` notification follows. Exported files are the stored source as
  UTF-8 JSON, `format` 1; importing an exported file gives the same resolved theme. Theme files never contain
  images.
* **Service not running** — the UI renders from its built-in default (`tokens.css` `:root`, graphite) and needs
  no call to do so; when the service becomes reachable it calls `theme.get` and applies `active.theme`
  (`README.md` "Desktop app").
* `m80ctl theme list | get [id | --slot global|this_computer] | set [id] [--scope global|this_computer | --slot
  global|this_computer] | import <path> [--replace] | save <path> [--replace] | export <id> <path> | delete <id> |
  validate <path>` maps one-to-one onto these methods (`validate` and `save` read the file and send it as
  `source`).
