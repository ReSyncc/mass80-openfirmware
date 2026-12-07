Example payloads for `deck` as JSON; every lane's tests load these files, relative to the repo root. Byte strings are
lowercase hex text; loaders convert per the field type in the contract (`../channel.md`, `../ipc.md`, `../README.md`).

**Generated**, never edited by hand: `gen_fixtures.py` writes every `.json` here except `vectors.json`
(`.venv/bin/python docs/contracts/deck/fixtures/gen_fixtures.py`; `--check` exits 1 when a file is stale);
`vectors.py` → `vectors.json` through `python tools/m80link.py` (append only). Both are deterministic.

All files tell one story. The computer is **Studio Mac** (the design's sample name; `host_id`
`a0a1a2a3a4a5a6a7a8a9aaabacadaeaf` of the profiles fixtures). Its configuration, `rev` 7:

| page | cell | button | kind | label | hue | icon | action |
|---|---|---|---|---|---|---|---|
| `main` "Main" 4 × 4 | (0, 0) | `mute` | push | Mute | 1 red | `lib:lucide/mic-off` | hotkey shift + meta + m |
| | (1, 0) | `term` | push | Terminal | 6 blue | `lib:lucide/square-terminal` | command `/usr/bin/open -a Terminal` |
| | (2, 0) | `lights` | toggle (on) | Lights | 3 yellow | `lib:lucide/lightbulb` | command `/usr/local/bin/hue toggle desk` |
| | (3, 0) | `lock` | push | Lock | own colours `bg` 0x1F2A37, `fg` 0xF5D76E | `lib:lucide/lock` | hotkey ctrl + meta + q |
| | (0, 1), 2 × 1 | `deploy` | push | Deploy | 2 orange | `lib:lucide/rocket` | command `/Users/studio/bin/deploy.sh --prod` in `/Users/studio/site` |
| | (2, 1) | `cover` | push | Site | 0 | `img:f495…` (a user image, fmt 1) | open `https://studio.example` |
| | (3, 3) | `more` | folder → `media` | More | 0 | `lib:lucide/folder` | — |
| `media` "Media" 4 × 4 | (0, 0) | Back tile | | | | | |
| | (1, 0) | `play` | push | Play | 5 teal | `lib:lucide/play` | media play_pause |
| | (2, 0) | `louder` | push | (none) | 5 teal | `lib:lucide/volume-2` | media volume_up |
| | (0, 1) | `signoff` | push | Sign-off | 7 purple | (none) | text "Best,\nSam" |
| | (1, 1) | `standup` | push | Standup | 4 green | `lib:lucide/clock` | multi: open the meeting link, hotkey meta + shift + a, 500 ms apart |
| | (3, 3) | `main` | push | Main | 0 | `lib:lucide/house` | page `main` |

Device-facing (firmware and service encoder):

| file | content |
|---|---|
| `section_example.json` | `{"cbor_hex", "sha256", "bytes", "decoded"}`: the canonical `deck.cbor` of the configuration above (1,026 bytes); `decoded` the same section as JSON, members in canonical key order, byte strings as hex |
| `section_worst_case.json` | `{"rule", "bytes", "sha256", "limit", "buttons"}`: the largest section the service can write (README "Size"; the rule is `worst_case()` in `gen_fixtures.py`, so both sides generate it and compare size and hash): 123,830 bytes, 561 buttons, limit 262,144 |
| `icons.json` | `{sha256 hex: {"src", "w", "h", "fmt", "hex"}}`: the 11 icon files the section names — synthetic 36 × 36 patterns (fmt 2 for the library icons, fmt 1 for the user image), not real rasterisations; their names are their SHA-256 (README "Icons"). Tests put them at `/cache/icons/<first two hex digits>/<hex>` |
| `label_glyphs.json` | the label rule (README "Labels and the keyboard's glyph set"): the glyph set read from `design/tokens/core.json` (`glyph_set`, `spec`) and `cases` of `typed` → `built` (one `?` per code point outside the set; `deck.get` keeps `typed`) |
| `grid.json` | the grid geometry (README "Grid geometry"): `axes` per cell count 1–6 (`gap`, `cell`, `offset`, `starts`), `glyph_by_cell`, and `cases` with screen coordinates of the tile body, the glyph box and size, and the label line and width (`label` null when no label is drawn) |
| `library_test.json` | a 14-icon library in the format of `host/assets/icons/library.json` (README "Lanes and ownership"), SVGs byte for byte from `design/assets/icons/lucide/`; the stub `library.json` of the scaffold is a copy |

Wire (`{"chan": 5, "kind", "method", "payload"}`; the byte-exact frames are in `vectors.json`):

| file | message |
|---|---|
| `state_set.json` | STATE_SET: `lights` on |
| `state_set_full.json` | STATE_SET of every property on `mute` (label, icon, hue, badge, progress) |
| `state_set_reset.json` | STATE_SET returning every property of `mute` to the layout (`null`) |
| `input_down.json`, `input_long.json`, `input_up.json` | press 12 on `term`: down, long (the run event), up |
| `input_cancel.json` | press 13 on `term`, cancelled |
| `page_dev.json`, `page_host.json` | PAGE: the keyboard opened `media`; the host asks for `main` |
| `ack_ok.json` | ACK of press 12, ok |
| `ack_running.json` | ACK of press 14 (`deploy`), still running after 2 s |
| `ack_reason.json` | the final ACK of press 14, failed, `reason` `program error` (the keyboard's form of the log's `exit code 1`; README "The keyboard's reasons"; was `exit code 1` before the design hand-off of 2026-11-15) |
| `ack_refused.json` | ACK of press 15 (`term`) refused: `computer locked` |

Golden frames: `vectors.py` → `vectors.json`, names `deck_*`: the messages above (`deck_state_set_on`, `_off`,
`_full`, `_reset`; `deck_input_*`; `deck_page_dev`, `deck_page_host`; `deck_ack_ok`, `_running`, `_failed`,
`_refused`), plus `deck_ack_reason_cut` (a 60-byte detail cut to 48 bytes at a character boundary) and
`deck_layout_set_retired_err` (the device's ERR 1 to a host REQ of the retired method 1). *Amended on 2026-11-15:*
`deck_ack_failed` keeps `reason` `exit code 1` (vectors are append only); it is a valid ACK frame, but the service now
sends `program error` for that run (`ack_reason.json`). `deck_ack_reason_cut`'s detail is a plugin type's (passed as
it is, then cut).

IPC (`{"params": object | null, "result": object}`, or `{"params", "error": {"code", "message", "data"}}`;
notification files are the params of one `deck` notification):

| file | method |
|---|---|
| `ipc_deck_get.json` | `deck.get`: the configuration above, delivered |
| `ipc_deck_set.json` | `deck.set` of the same pages with `term` relabelled "Shell" → `rev` 8 |
| `ipc_deck_set_error_hue.json` | `deck.set` with `lights` hue 9 → `-32602`, `data.key` `pages[0].buttons[2].hue` |
| `ipc_deck_set_error_program.json` | `term`'s program `open` (relative) → `-32602`, `reason` `absolute` |
| `ipc_deck_set_error_overlap.json` | `cover` moved onto `deploy` → `-32602`, `reason` `overlap` |
| `ipc_deck_set_error_back.json` | `play` moved to cell (0, 0) of `media` → `-32602`, `reason` `back` |
| `ipc_deck_get_imported.json` | `deck.get` after `profile.import` of `deck_part_example.json`: every button with an action `imported`, no live state, `rev` 8, `sending` |
| `ipc_deck_actions.json` | `deck.actions`: the seven built-in types with their schemas |
| `ipc_deck_actions_plugin.json` | `deck.actions` with a plugin type `weather.refresh` registered (form-subset schema, `state` `reported`) |
| `ipc_deck_icons_search.json` | `deck.icons.search {"q": "vol", "limit": 15}` against `library_test.json` |
| `ipc_deck_icons_search_empty.json` | `deck.icons.search {"q": "", "limit": 7}`: the suggested icons, then by name |
| `ipc_deck_icons_preview.json` | `deck.icons.preview` of `lib:lucide/play` at 40 (`png_base64` compared loosely) |
| `ipc_deck_test.json` | `deck.test` of `term`'s action with `button` |
| `ipc_deck_test_failed.json` | `deck.test` of a command that prints `nope` and exits 1 |
| `ipc_deck_log.json` | `deck.log {"limit": 200}`: a failed deploy, a toggle, a long press, a refusal, a test |
| `ipc_deck_log_clear.json` | `deck.log_clear` |
| `ipc_deck_notification_result.json` | `{"result"}` for the failed deploy |
| `ipc_deck_notification_delivery.json` | `{"delivery"}` while sending |
| `ipc_deck_notification_state.json` | `{"state"}`: `lights` turned off |
| `deck_part_example.json` | the `deck` profile part (README "Import and export") of the configuration, with the user image's PNG |

Values that depend on the environment are compared loosely by the service tests: `t_ms` and `ms` (clock), the
preview PNG (its size only), and the user image's rendered icon (the fixture's `icon` hashes are synthetic; the
encoder tests take them as input).
