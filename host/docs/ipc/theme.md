# IPC: `theme.*`

Part of the m80d IPC API; framing, conventions and error codes: [`../IPC.md`](../IPC.md). Types:
`m80_ipc::api::theme` (`host/crates/m80-ipc/src/api/theme.rs`); served by
`host/crates/m80d/src/features/theme/`. Contract: `docs/contracts/theme/ipc.md` (normative), tokens,
sources, resolution and validation `docs/contracts/theme/README.md`, examples
`docs/contracts/theme/fixtures/ipc_theme_*.json`.

Themes on the computer: the five built-in themes (embedded from `design/tokens/themes/`) and user themes
(stored as their sources in `<data dir>/themes/<id>.json`), two slots (global, this computer) with one active
scope, and the theme in effect. No method talks to the device: the effective theme and up to eight user themes
reach it as this computer's profile section `theme.cbor` through the profiles feature, which syncs it after
every change (`profile` topic).

| method | params | result |
|---|---|---|
| `theme.list` | — | `{"themes": [ThemeInfo]}`: graphite, slate, midnight, ember, paper, then user themes by `id` |
| `theme.get` | `{"id"?: text, "slot"?: Scope}` (not both) | `{"id", "builtin", "source": ThemeSource, "theme": ResolvedTheme \| null, "errors": [Problem], "active": Active, "slots": Slots}` |
| `theme.set` | `{"id"?: text, "scope"?: Scope, "slot"?: Scope}` (at least `id` or `scope`; `slot` with `id`, never with `scope`) | `{"active": Active}` |
| `theme.import` | `{"path": text, "replace"?: bool}` | `{"id": text}` (stored, not activated) |
| `theme.save` | `{"source": ThemeSource, "replace"?: bool}` | `{"id": text}` (`theme.import` with the source inline; stored, not activated) |
| `theme.export` | `{"id": text, "path": text}` | `{}` |
| `theme.delete` | `{"id": text}` | `{}` |
| `theme.validate` | `{"source": any}` | `{"valid": bool, "errors": [Problem], "theme": ResolvedTheme \| null}` (stores nothing) |

| topic | notification method | params |
|---|---|---|
| `theme` | `theme` | exactly one of `{"active": Active}` (the theme in effect or the scope changed) and `{"themes": [ThemeInfo]}` (the set of themes changed); `active` first when both change; on subscribe both, `active` first |

## Types

**ThemeSource** — the theme source object, `format` 1 (contract README "Theme source").

**ResolvedTheme** — `{"format": 1, "id", "name", "scheme": "dark" | "light", "switches": {"tile-style",
"radius", "bar-style", "typeface"}, "colors": {<49 COLOR_KEYS>: "#rrggbb"}, "default-wallpaper": text | null}`.

**Scope** — `"global"` | `"this_computer"`.

**Active** — `{"id": text, "scope": Scope, "theme": ResolvedTheme}`.

**Slots** — `{"global": text, "this_computer": text | null}`: the id each slot holds as stored; `this_computer` is
null while that slot was never set (it is then a copy of the global one). In every `theme.get` result
(`docs/contracts/gaps1/` "Row 7"); a service before it sends none and ignores `slot`, so a client sends `slot` only
to a service that reported `slots`.

**ThemeInfo** — `{"id", "name", "scheme", "builtin": bool, "on_keyboard": bool, "theme": ResolvedTheme | null,
"errors": [Problem]}`. `theme` is null exactly when `errors` is not empty (a stored user theme that fails the
current rules: unreadable, structurally invalid, failing validation, or whose `id` differs from its file name).
`on_keyboard`: every built-in, and the first 8 valid user themes by `id` (they travel in the section's `alt`).

**Problem** — `{"rule": text, "keys": [text], "message": text}`. `rule` `source`: a structural problem, `keys` the
offending member as a dotted path (`["neutrals.bg"]`) or `[]` for the whole document. Otherwise a validation rule
(`text-contrast`, `muted-contrast`, `hue-contrast`, `on-contrast`, `distinct-surfaces`, `surface-step`,
`line-step`) and the two colour tokens compared. Messages are for people.

## Behaviour

* **Scope**, as in power: `theme.set` with `scope` makes it active and, with `id`, sets that slot; `scope` alone
  switches scope. Without `scope`, `id` goes to the active scope's slot. The "this computer" slot starts as a copy
  of the global one the first time it is used. Initial state: global, graphite. A slot naming a theme that is gone
  or does not validate gives graphite until it is set again. Slots and scope live in config.toml:

  ```toml
  [theme]
  scope = "this_computer"
  global = "graphite"

  [theme.computers]                            # this computer's slot, keyed by link.host_id ("local" if none)
  0123456789abcdef0123456789abcdef = "dusk"
  ```

* **The other slot** (`docs/contracts/gaps1/` "Row 7"): `theme.get {"slot"}` describes the theme that slot puts in
  effect (its theme, or graphite when that theme is gone or fails the rules; this computer's slot while never set:
  the global one's) in `id` … `errors`; `active` and the scope are unchanged. `theme.set {"id", "slot"}` sets that
  slot's theme without switching the scope: for the active slot exactly `theme.set {"id"}`; for the inactive one
  only config.toml changes (the section carries the theme in effect, so it does not change: no
  `ProfileSections::changed`, no notification). An edit of the global slot while this computer's scope is active
  and its slot was never set (a config written by hand or by an older service) first stores this computer's slot
  as the copy of the global one it reads as, in the same write, so the theme in effect stays; `slots.this_computer`
  is then that id instead of null.
* **`theme.save`** (`docs/contracts/gaps1/` "Row 40") is `theme.import` with the source given inline instead of a
  file: the same structural check, resolution and validation (failures in `data.errors`, as `theme.validate`
  reports them), the same refusal of a built-in id and of an existing user id without `"replace": true`, the same
  canonical file `<data dir>/themes/<id>.json` (byte for byte what `theme.import` stores for that source), not
  activated; replacing the effective theme updates the section and sends `active` before `themes`. The source,
  serialised compactly, is at most 64 KiB.
* **All or nothing.** Every method checks first, then writes (theme files: temporary file + rename; config.toml:
  only the `[theme]` tables, verified by parsing back), then hands the section to the profile feature
  (`ProfileSections::changed("theme")`, called exactly when the section bytes change), then notifies. If a write
  fails nothing changed and nothing is sent (`-32004`). Setting the effective theme again changes nothing.
* **Built-in themes are read-only**: their ids are reserved; they can be exported (the export is their
  `design/tokens/themes/<id>.json`, byte for byte).
* **User themes** are stored as their sources, written in the canonical layout (members in the contract's order,
  two-space indentation); `theme.export` writes that file. Importing an exported file gives the same theme.
* **Deleting** a user theme points every slot naming it at graphite; deleting the effective theme sends `active`
  before `themes`.
* **Keyboard picks** (settings-device seam, key `theme`): applied exactly like `theme.set {"id"}` on the active
  scope; refused with `unknown theme` (also for a value that is not a text), `theme needs fixing` (or
  `could not save` when the configuration cannot be written), changing nothing.
* **Profile export/import** (`profile.export` / `profile.import`, part `theme`): `{"scope", "this_computer",
  "user_themes": [ThemeSource]}`; import checks every user theme as `theme.import` does, stores them (same id
  replaced, others kept), then sets the slot and the scope; an archive without the part resets to the global scope
  and clears the "this computer" slot.

## Errors

| method | code | `data` | when |
|---|---|---|---|
| any | -32602 | `{"key"}` | ill-typed param |
| `theme.get` | -32602 | `{"key": "id"}` | unknown `id` |
| `theme.get` | -32602 | `{"key": "slot"}` | bad `slot`; `id` and `slot` together |
| `theme.set` | -32602 | `{"key": "id"}` | neither `id` nor `scope`; `slot` without `id`; unknown `id` |
| `theme.set` | -32602 | `{"key": "id", "errors": [Problem]}` | the stored theme fails the current rules |
| `theme.set` | -32602 | `{"key": "scope"}` | bad `scope` |
| `theme.set` | -32602 | `{"key": "slot"}` | bad `slot`; `scope` and `slot` together |
| `theme.set` | -32004 | — | config.toml could not be written (nothing changed) |
| `theme.import` | -32602 | `{"key": "path"}` | `path` not absolute, a directory, or larger than 64 KiB |
| `theme.import` | -32602 | `{"key": "path", "errors": [Problem]}` | invalid JSON, a duplicated member, a structural problem or failed validation |
| `theme.import` | -32602 | `{"key": "id"}` | the id of a built-in, or of an existing user theme without `"replace": true` |
| `theme.import` | -32004 | — | the file is unreadable, or the theme store is not writable (nothing stored) |
| `theme.save` | -32602 | `{"key": "source"}` | `source` absent (or null), or larger than 64 KiB serialised compactly |
| `theme.save` | -32602 | `{"key": "source", "errors": [Problem]}` | a structural problem or failed validation |
| `theme.save` | -32602 | `{"key": "id"}` | the id of a built-in, or of an existing user theme without `"replace": true` |
| `theme.save` | -32602 | `{"key": "replace"}` | `replace` not a bool |
| `theme.save` | -32004 | — | the theme store is not writable (nothing stored) |
| `theme.export` | -32602 | `{"key": "id"}` / `{"key": "path"}` | unknown `id`; `path` not absolute or an existing directory |
| `theme.export` | -32004 | — | the file could not be written (no partial file is left) |
| `theme.delete` | -32602 | `{"key": "id", "reason": "builtin" \| "unknown"}` | a built-in theme; no such theme |
| `theme.delete` | -32004 | — | the theme store or config.toml could not be written (nothing deleted) |
| `theme.validate` | -32602 | `{"key": "source"}` | `source` absent (anything else gets a result) |

## m80ctl

`m80ctl theme list | get [ID | --slot global|this_computer] | set [ID] [--scope global|this_computer | --slot
global|this_computer] | import PATH [--replace] | save PATH [--replace] | export ID PATH | delete ID | validate PATH`
(`validate` and `save` read the file and send it as `source`; `--json` prints the raw results). Examples of the
gaps1 additions: `docs/contracts/gaps1/fixtures/ipc_theme_{get_slot,set_slot,set_slot_error,save,save_replace,
save_invalid_error,save_exists_error}.json`.
