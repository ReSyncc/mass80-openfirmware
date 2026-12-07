Example payloads for `theme` as JSON; every lane's tests load these files, relative to the repo root. Byte
strings are hex text (lowercase). Two kinds of file live here:

**Generated** by `tools/gen_tokens.py` from `design/tokens/themes/<id>.json` and `design/tokens/core.json`;
never edit them by hand (suite "design tokens" runs `tools/gen_tokens.py --check`, which fails on a stale,
edited or stray generated file). For each built-in theme id (`graphite`, `slate`, `midnight`, `ember`, `paper`):

| file | content |
|---|---|
| `source_<id>.json` | the theme source, `format` 1, equal as a JSON value to `design/tokens/themes/<id>.json` (`../README.md` "Theme source") |
| `resolved_<id>.json` | the resolved theme, `format` 1, 49 snapped colours in `COLOR_KEYS` order (`../README.md` "Resolved theme") |
| `section_<id>.json` | `{"cbor_hex": text}`: the canonical `theme.cbor` of that resolved theme, colours little-endian, no `alt`, `wp` or `wp_rotate_s` (`../README.md` "Profile section") |

and once each:

| file | content |
|---|---|
| `section_alt_example.json` | `{"cbor_hex": text, "decoded": object}`: a section whose top-level theme is graphite and whose `alt` carries two entries (the user themes `tide` and `dawn`, derived from slate and paper); `decoded` is the same section as JSON, byte strings as hex text |
| `invalid_<case>.json` | an invalid theme source and what the reference says about it: `{"source": object, "findings": [{"rule", "keys", "message"}]}` for a source that resolves but fails validation, or `{"source": object, "error": {"key", "message"}}` for a source the structural check rejects. Cases: `muted-contrast`, `hue-contrast`, `on-contrast`, `distinct-surfaces`, `text-after-snap`, `line-step`, `text-on-raise`, `missing-key`, `unknown-key`, `bad-format`, `bad-id`, `bad-name` (a `name` over 48 bytes of UTF-8), `bad-colour` |
| `image_fmt0.json`, `image_fmt1.json`, `image_fmt2.json` | `{"hex": text, "w": 4, "h": 4, "fmt": uint, "rgb888": [[text]] \| null, "alpha": [[uint]] \| null}`: a 4 x 4 image file in that format (`../README.md` "Image files") and what it decodes to, row by row: `rgb888` the expanded `#rrggbb` colours (null for fmt 2), `alpha` the 0–255 alpha values (null for fmt 0) |

**Hand-written** examples of the IPC (`../ipc.md`), not touched by the generator. A method file is
`{"params": object | null, "result": object}`, or `{"params": object, "error": {"code", "message", "data"}}` for
an error; the notification file is the `params` of one `theme` notification. They describe one consistent
service state: the five built-ins plus a user theme `dusk` (Midnight with a teal accent, round radius, solid
bars), `dusk` active in the "this computer" scope.

| file | method |
|---|---|
| `ipc_theme_list.json` | `theme.list` |
| `ipc_theme_get.json` | `theme.get` without `id` (the active theme, `dusk`) |
| `ipc_theme_set.json` | `theme.set {"id": "paper"}` |
| `ipc_theme_set_scope_only.json` | `theme.set {"scope": "global"}` (switches scope, keeps the global slot's `graphite`) |
| `ipc_theme_import.json` | `theme.import` of the `dusk` source over the stored `dusk` (`"replace": true`) |
| `ipc_theme_export.json` | `theme.export` |
| `ipc_theme_validate_ok.json` | `theme.validate` of the `dusk` source |
| `ipc_theme_validate_invalid.json` | `theme.validate` of a copy of Graphite whose `muted` equals `surface` (three `muted-contrast` findings) |
| `ipc_theme_delete.json` | `theme.delete {"id": "dusk"}` |
| `ipc_theme_delete_builtin_error.json` | `theme.delete {"id": "graphite"}` → `-32602`, `data.reason` `builtin` |
| `ipc_theme_notification.json` | the `active` notification that follows `ipc_theme_set.json` |

The resolved themes inside these files were computed with the reference resolver; for the built-ins they must
equal `resolved_<id>.json` (a service test checks it), so a token change that alters a built-in updates these
files in the same change. The finding values in `ipc_theme_validate_invalid.json` are plausible examples of the
shape; the generated `invalid_*.json` files are the authority for exact rules, keys and message text.

Conformance (`../README.md` "Resolution"): `source_<id>.json` must resolve to a value equal to
`resolved_<id>.json` (compared as parsed JSON; member order is not significant), that resolved theme must pass
validation with no finding, and its encoding must equal `section_<id>.json` `cbor_hex` byte for byte; the same
holds for the themes in `section_alt_example.json`. Every `invalid_<case>.json` must give exactly its findings
or its error key. The firmware decodes each `cbor_hex` and compares the words with the `resolved_<id>.json`
colours and with `UI_BUILTIN_THEMES[]` in the generated `ui_tokens.h`.
