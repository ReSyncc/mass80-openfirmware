Fixtures of the home contract (`../README.md`, `../ipc.md`); every lane's tests load them relative to the repo root.
Every JSON file here is **generated** by `gen_fixtures.py` (pure Python with cbor2, the repo's `.venv`):

    .venv/bin/python docs/contracts/home/fixtures/gen_fixtures.py          # write
    .venv/bin/python docs/contracts/home/fixtures/gen_fixtures.py --check  # compare

**Amended on 2026-11-14 (clock contract N1):** the section's `h12` and the IPC member `clock_12h`
are no longer written (12/24-hour time is the keyboard's `clock.h12`). Regenerated without them by the clock contract's
pre-commit P5 (2026-11-15): the `section_*.json` have the key order `v`, `media`, `widgets`; `section_future.json` keeps
an `h12` in its section to show it is ignored, and its `device` has none.

The profile section `home.cbor` (`../README.md` "The profile section"); `cbor_hex` is the canonical encoding the
service writes, `decoded` the same as JSON:

| file | content |
|---|---|
| `section_default.json` | the defaults: media on, no strips (20 bytes) |
| `section_strip.json` | media on, one strip `cpu`, `mem`, `cpu_temp` |
| `section_three_strips.json` | media off, three strips |
| `section_future.json` | a section a newer service might write (an unknown top-level key, a `timer` entry, a strip with an unknown key and only two keys, a strip with four keys) and an older service's `h12`; `device` = what the keyboard shows: `media`, and per usable strip its three columns (`null` = an empty column) |

Strip values (`../README.md` "Stats strip"):

| file | content |
|---|---|
| `strip_format.json` | `cases`: a stat key, the STATS values it reads (`stats`, as on the wire: ×10 for percent and °C, MiB for memory) and the text the strip shows (`—` U+2014 when absent) |

IPC (`{"params": object | null, "result": object}`, or `{"params", "error": {"code", "message", "data"}}`; the
notification file is the params of one `home` notification):

| file | method |
|---|---|
| `ipc_home_get_default.json` | `home.get` with the defaults |
| `ipc_home_get.json` | `home.get` with one strip |
| `ipc_home_set.json` | `home.set {"widgets"}` with one strip |
| `ipc_home_set_media_off.json` | `home.set {"media": false}` |
| `ipc_home_set_error_key.json` | an unknown stat key → `-32602`, `data.key` `widgets[0].keys[1]` |
| `ipc_home_set_error_count.json` | four strips → `-32602`, `data.key` `widgets` |
| `ipc_home_notification.json` | the `home` notification after `ipc_home_set.json` |
