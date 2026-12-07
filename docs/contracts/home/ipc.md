# IPC: `home.*` (service ↔ UI/CLI)

Part of the home contract (`README.md`). JSON-RPC 2.0 over the m80d socket; framing, conventions and the error table:
`host/docs/IPC.md`. Rust types: `m80_ipc::api::home`. Examples: `fixtures/ipc_home_*.json` (`fixtures/README.md`). No
method talks to the device: the layout reaches it as this computer's profile section `home.cbor`.

| method | params | result |
|---|---|---|
| `home.get` | — | `Home` |
| `home.set` | `{"media"?: bool, "widgets"?: [Widget]}` (at least one) | `Home` |

**Amended on 2026-11-14 (clock contract N1)**: `clock_12h` left `Home` and `home.set`; 12- or
24-hour time is the keyboard's `clock.h12`, read and set with `settings.get` / `settings.set`
(`docs/contracts/clock/ipc.md`). A `home.set` from an older client that carries `clock_12h` has it ignored (alone, it
changes nothing and returns `Home`). The IPC fixtures lose the member with the clock contract's pre-commit P5.

Notification topic **`home`** (via `subscribe`); the notification method is also `home`, its params the whole `Home`,
sent on subscribe and whenever it changes (`fixtures/ipc_home_notification.json`).

## Types

| type | shape |
|---|---|
| `Home` | `{"media": bool, "widgets": [Widget], "stat_keys": [StatKey]}` — `media`: the media widget shows on Home and media is read on this computer at all (`docs/contracts/media/`); `stat_keys`: every key a strip may show, in the order the app offers them |
| `Widget` | `{"kind": "stats", "keys": [text, text, text]}` — one strip, its three values left to right |
| `StatKey` | `{"key": text, "label": text, "hue": uint}` — `label` as the keyboard shows it, `hue` the hue index 0–8 (theme contract "Hue index") |

The six stat keys, in `stat_keys` order: `cpu` (CPU, 6), `gpu` (GPU, 7), `mem` (MEM, 4), `gpu_mem` (GPU MEM, 7),
`cpu_temp` (TEMP, 1), `gpu_temp` (GPU TEMP, 1) (README "Stats strip"). They are the gaps1 contract's stat ids; its
seventh, `net`, is not offered in a strip.

## Methods

**`home.get`** — never fails; works without a device.

**`home.set`** — sets the given members; the others keep their value. `widgets` replaces the whole list: 0–3 entries,
each `kind` `"stats"` with exactly three keys from `stat_keys` (a key may appear in several columns). Persisted in
`[home]` of `config.toml`; changes the `home.cbor` section when the result differs (`ProfileSections::changed("home")`),
then notifies. Setting the current values again changes nothing and sends no notification.

## Errors

Codes are the existing ones of `host/docs/IPC.md` §4; this feature adds none.

| method | code | when |
|---|---|---|
| any | -32602 | ill-typed params; `data.key` names the param |
| `home.set` | -32602 | no member (`data.key: "params"`); more than 3 widgets (`data.key: "widgets"`, `fixtures/ipc_home_set_error_count.json`); a `kind` other than `stats` (`data.key: "widgets[<i>].kind"`); `keys` not exactly 3 (`data.key: "widgets[<i>].keys"`); an unknown key, or `net` (`data.key: "widgets[<i>].keys[<j>]"`, `fixtures/ipc_home_set_error_key.json`) |
| `home.set` | -32004 | `config.toml` could not be written (nothing changed) |

## Clarifications

* **Per computer, no scope**: like Quick Actions, the Home layout is always this computer's; there is no `scope`.
* **Atomicity**: validate, persist, swap, `changed("home")`, notify; a failed write changes nothing and sends nothing.
* **Device delivery**: no method waits for the device; the profile feature syncs the section (now if linked, else after
  the next handshake).
* **Media**: `home.set {"media": false}` also stops the media feature reading anything (media contract "Privacy"); the
  media feature reports it as `media.get` `enabled` false.
* `m80ctl home get | set [--media on|off] [--strip k1,k2,k3]… [--no-strips]` (no `--clock` since the clock contract: `m80ctl set clock.h12 true`) maps one-to-one onto
  these methods (each `--strip` adds one entry in order; `--no-strips` sends `"widgets": []`).
