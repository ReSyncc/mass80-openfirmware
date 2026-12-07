# IPC: `home.*`

Part of the m80d IPC API; framing, conventions and error codes: [`../IPC.md`](../IPC.md). Types:
`m80_ipc::api::home` (`host/crates/m80-ipc/src/api/home.rs`); served by
`host/crates/m80d/src/features/home/`. Contract: `docs/contracts/home/ipc.md` (normative), examples
`docs/contracts/home/fixtures/ipc_home_*.json`; behaviour `docs/contracts/home/README.md`.

This computer's Home screen on the keyboard: whether the media widget shows (and media is read at all), the stats
strips under the clock, and the two sound switches (`docs/contracts/sound/`). Per computer, no scope (like Quick
Actions). No method talks to the device: the layout reaches the keyboard as this computer's profile section
`home.cbor`, which the profile feature syncs (now if linked, else after the next handshake). 12- or 24-hour time is
not here: it is the keyboard's own setting `clock.h12` (`settings.get` / `settings.set`, clock contract).

| method | params | result |
|---|---|---|
| `home.get` | — | `Home` |
| `home.set` | `{"media"?: bool, "widgets"?: [Widget], "sound"?: bool, "sound_level"?: bool}` (at least one) | `Home` |

Topic **`home`**: notification method `home`, params the whole `Home`; sent on subscribe and whenever it changes
(`home.set`, a `profile.import`), never for a set that changes nothing.

## Types

* `Home`: `{"media": bool, "widgets": [Widget], "sound": bool, "sound_level": bool, "stat_keys": [StatKey]}`.
  `media`: the media widget shows on Home and media is read on this computer at all (`media.get` reports it as
  `enabled`); `sound`: the sound controls on Home and reading the computer's sound at all; `sound_level`: the
  keyboard's level bar for volume changes made elsewhere; `stat_keys`: every key a strip may show, in the order the
  app offers them.
* `Widget`: `{"kind": "stats", "keys": [text, text, text]}`, one strip, its three values left to right.
* `StatKey`: `{"key": text, "label": text, "hue": uint}`, `label` as the keyboard shows it, `hue` the hue index 0–8.
  The six, in order: `cpu` (CPU, 6), `gpu` (GPU, 7), `mem` (MEM, 4), `gpu_mem` (GPU MEM, 7), `cpu_temp` (TEMP,
  1), `gpu_temp` (GPU TEMP, 1): the gaps1 contract's stat ids without `net` (a rate's unit has no glyphs).

Defaults (no `[home]`, a profile import without a `home` part): media on, no strips, sound on, the level bar on.

## Methods

**`home.get`**: never fails; works without a device.

**`home.set`**: sets the members given; the others keep their value. `widgets` replaces the whole list: 0–3
entries, each `kind` `"stats"` with exactly three keys of `stat_keys` (a key may appear in several columns); other
members of an entry and unknown params are ignored, and an older client's `clock_12h` is accepted and ignored (alone,
it changes nothing and returns `Home`). In this order: validate, persist (`[home]` of `config.toml`), swap,
`ProfileSections::changed("home")` when `home.cbor`'s bytes changed (not for the sound switches), notify. Setting the
current values again writes nothing and sends nothing.

Errors (`data.key` names the member):

| code | when | `data.key` |
|---|---|---|
| -32602 | params not an object, or none of `media`, `widgets`, `sound`, `sound_level` | `params` |
| -32602 | `media`, `sound` or `sound_level` not a bool | the member |
| -32602 | `widgets` not a list, or more than 3 entries (message `at most 3 widgets`) | `widgets` |
| -32602 | an entry that is not an object or whose `kind` is not `"stats"` | `widgets[<i>].kind` |
| -32602 | `keys` absent, not a list, or not exactly 3 | `widgets[<i>].keys` |
| -32602 | a key that is not one of the six, `net` included (message `unknown stat key "<key>"`) | `widgets[<i>].keys[<j>]` |
| -32004 | `config.toml` could not be written (nothing changed, nothing sent) | — |

Members are checked `media`, `sound`, `sound_level`, then `widgets` (the count first, then entry by entry); the first
refusal is reported.

## The profile section `home.cbor`

Canonical CBOR (RFC 8949 §4.2.1) of `{"v": 1, "media": bool, "widgets": [{"keys": [text, text, text], "kind":
"stats"}]}`, every key written, `widgets` possibly empty; always written (the defaults are a 20-byte section), at
most 1024 bytes. Neither `sound` nor `sound_level` is in it (they reach the keyboard over channel 9, sound contract),
nor `h12` (clock contract). Byte-exact examples: `docs/contracts/home/fixtures/section_*.json`.

**Profile part** (`profile.export` / `profile.import`): `home` = `{"media", "widgets", "sound", "sound_level"}`
with `home.set`'s rules (an archive's `clock_12h` is ignored; a member it lacks is the default's); none is exported
for the defaults, and an archive without the part resets to them. An invalid part is refused by `profile.import`
(`-32602`, `data.errors[]` `{"part": "home", "message"}` naming the member) and nothing changes.

## Configuration

```toml
[home]
media = true            # the media widget (and reading media) on this computer
sound = true            # the sound controls on Home and reading the computer's sound
sound_level = true      # the keyboard's level bar for volume changes made elsewhere
widgets = [ { kind = "stats", keys = ["cpu", "mem", "cpu_temp"] } ]
```

Absent keys take the defaults. The section is checked at load with `home.set`'s rules: an unknown key, a value of the
wrong type, more than three strips, another kind, not three keys or a key no strip shows is reported naming the
member (`[home]: widgets[0].keys[1]: unknown stat key "npu"`) and the configuration is refused, as for every
feature section; a service built from an unvalidated configuration uses the defaults. An older config's
`clock_12h` is accepted and ignored. `home.set` rewrites the whole section through the service's one config writer
(every key, never `clock_12h`; the rest of the file is kept).

## Seam for other features

`m80d::features::home::layout(h)`: a `watch::Receiver<HomeLayout>` of the layout in force (`media`, `widgets`,
`sound`, `sound_level`, `stat_keys()`), woken by every change and only by a change; None when the home feature is not
part of the service. media-host follows `media`; sound-host follows `sound` and `sound_level`.

## CLI

```sh
m80ctl home get
m80ctl home set [--media on|off] [--strip k1,k2,k3]… [--no-strips] [--sound on|off] [--sound-level on|off]
```

One-to-one onto the methods: each `--strip` adds one strip in order (the list replaces every strip), `--no-strips`
sends `"widgets": []`, the others only the members given. `--json` prints `Home` as JSON. 12-hour time:
`m80ctl set clock.h12 true`.
