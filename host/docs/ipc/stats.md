# IPC: `stats.layout.*` and the `stats` topic

Part of the m80d IPC API; framing, conventions and error codes: [`../IPC.md`](../IPC.md). Types: `m80_ipc::api::stats` (`host/crates/m80-ipc/src/api/stats.rs`); served by `host/crates/m80d/src/features/stats/`. Which stats the keyboard shows: `docs/contracts/gaps1/README.md` "Rows 10 and 11" (fixtures `docs/contracts/gaps1/fixtures/ipc_stats_layout_*.json`).

Stats are pushed to the device at the cadence it requested (system.SUBSCRIBE; default 1 s) only while linked. `status` reports the stream settings (`stats_stream`) and the last sample (`last_stats`). `stats_stream` always follows the device's SUBSCRIBE: a keyboard that reads the layout below asks for the layout's cadence after every profile activation, so `stats_stream.interval_ms` shows a new cadence once the device has applied it (a firmware that does not read the layout never subscribes, and the cadence stays `[stats] default_interval_ms`, 1 s by default).

| method | params | result |
|---|---|---|
| `stats.layout.get` | — | `StatsLayout` |
| `stats.layout.set` | `{"shown"?: [StatId], "interval_ms"?: uint}` (at least one) | `StatsLayout`, after the change |

`StatsLayout` — `{"shown": [StatId], "interval_ms": uint}`: the stats the keyboard shows, position 1 to 4
(its 2 × 2 grid left to right, top to bottom), and the STATS cadence the device asks for. The default
(a computer that never chose one): `{"shown": ["cpu", "gpu", "mem", "net"], "interval_ms": 1000}`.

`StatId` — one of:

| id | card on the keyboard | STATS keys |
|---|---|---|
| `cpu` | CPU | `cpu`, `cpu_mhz`, `cpu_temp` |
| `gpu` | GPU ACTIVE | `gpu`, `gpu_temp` |
| `mem` | MEMORY | `mem_used`, `mem_total` |
| `net` | NETWORK | `net_up`, `net_down` |
| `cpu_temp` | CPU TEMP | `cpu_temp` |
| `gpu_mem` | GPU MEMORY | `gpu_mem_used`, `gpu_mem_total` |
| `gpu_temp` | GPU TEMP | `gpu_temp` |

`stats.layout.set`: `shown` is 1 to 4 distinct ids, `interval_ms` 1000, 2000 or 5000; a member left out
keeps its value; unknown members are ignored. All or nothing. Errors: `-32602` with `data.key` `shown`
(not an array, empty, more than 4, a repeat, an unknown id; also when neither member is given) or
`interval_ms` (`shown` is checked first); `-32004` the configuration could not be written (nothing
changed). It works with no keyboard linked: the profile sync delivers the layout later. No notification:
a client re-reads after its own `set` and after `profile.import`.

The layout is this computer's own (no scope), persisted in the stats feature's config section (absent:
the default layout; setting the default removes it):

```toml
[stats_layout]
shown = ["mem", "cpu", "net", "gpu_temp"]
interval_ms = 2000
```

It reaches the keyboard as the profile section `stats` (`stats.cbor`, at most 256 bytes; the profile
feature's `profile.get` lists it): canonical CBOR of `{"v": 1, "shown": [text], "interval_ms": uint}`
(`docs/contracts/gaps1/fixtures/stats_section_example.json`), and **no file** while the layout is the
default one, which the keyboard uses when the file is absent; so a computer that never chose a layout
keeps the profile, the rev and the sync it had. A change of the layout makes a new profile rev (synced
like any other change). `profile.export` writes the part `stats` = `{"shown", "interval_ms"}`
(`archive_part_stats.json`; none for the default layout); `profile.import` checks it as
`stats.layout.set` does and sets it, and an archive without the part resets the layout to the default.

With `[stats] enabled = false` nothing is pushed, and `status.problems` carries the info problem
`stats.disabled` ("Stats are turned off") for the whole run (`docs/contracts/lifecycle/README.md`
"Problem ids").

`StatsStream`: `active` (bool — stats are being pushed right now), `interval_ms` (int),
`keys` (array of strings, or `null` = all keys).

`StatsSnapshot` — the exact values pushed to the device, **in protocol units**; every field is
optional (omitted when not available or not requested by the device):

| field | unit |
|---|---|
| `cpu` | total CPU, percent × 10 (0–1000) |
| `cpu_cores` | array, per-core percent × 10 |
| `cpu_mhz` | MHz |
| `cpu_temp` | °C × 10 (signed) |
| `gpu`, `gpu_temp`, `gpu_mem_used`, `gpu_mem_total` | percent × 10, °C × 10, MiB, MiB — present where the platform reports them: macOS (Apple Silicon: utilisation and memory, total = physical RAM, no temperature; Intel Macs: as the driver reports) and Windows (utilisation and dedicated memory; temperature on NVIDIA); not on Linux yet. Multi-GPU: the busiest GPU. Sources: `crates/m80d/src/features/stats/source/gpu.rs` |
| `mem_used`, `mem_total` | MiB |
| `net_up`, `net_down` | bytes/s (physical interfaces; loopback/VPN/virtual excluded) |
| `ts` | Unix ms of the sample |

## Topic `stats`

| topic | method | params | when |
|---|---|---|---|
| `stats` | `stats` | `StatsSnapshot` | every time stats are pushed to the device (device-requested cadence, default 1 s), only while linked and the stream is active |
