# IPC: `time.sync`

Part of the m80d IPC API; framing, conventions and error codes: [`../IPC.md`](../IPC.md). Types: `m80_ipc::api::time` (`host/crates/m80-ipc/src/api/time.rs`); served by `host/crates/m80d/src/features/time/`.

| method | params | result |
|---|---|---|
| `time.sync` | — | `TimeSyncResult` |

## `time.sync`

Sends TIME_SET now (the service also sends it on its own, below). Result —
what was sent: `{"unix_ms": int, "tz_min": int (UTC offset in minutes, e.g. -420), "tz": string|null}`.
`tz` is the local zone's POSIX TZ rule when available (e.g. `"MST7MDT,M3.2.0,M11.1.0"`; macOS and
Linux), otherwise the IANA name (e.g. `"America/Denver"`; Windows).

Errors: `-32000`, `-32001`, `-32002`, `-32006`.

## When the service sends TIME_SET

`docs/contracts/clock/README.md` "On the computer":

| # | when |
|---|---|
| R1 | after every handshake (a device that restarted behind a surviving connection makes a new handshake) |
| R2 | every `[time] sync_interval_secs` (default 3600) while linked |
| R3 | at once when a check, every 60 s while linked, finds the zone (`tz_min` or `tz`) different from the last TIME_SET sent (DST on a computer that sends only `tz_min`, travel, a changed system zone), or the wall clock moved by more than 2000 ms more or less than the monotonic clock since the previous check (an NTP step, a manual change, a wake from sleep where the monotonic clock stood still) |

Nothing is sent while unlinked. R3 needs no configuration (60 s and 2000 ms are fixed). A `time.sync` counts as a
TIME_SET sent for R3.

## Keyboard-wide settings

`clock.h12` (12-hour time) and `power.unlinked_off_s` (the screen's off time without a computer) are kept on the
keyboard, the same with every computer (`docs/contracts/clock/` K2). Read and change them with `settings.get` /
`settings.set {"key", "value"}` (`ipc/settings.md`; a firmware without them answers `-32001` with `device_code` 4). The
time feature registers an acknowledger for each with the settings-device seam (R4): a change made on the keyboard is
answered ok and stored nowhere on the computer, so `settings_device.get` lists both keys and the `settings_device`
notification of such a report has outcome `ok` (`docs/contracts/clock/fixtures/ipc_settings_device_notification_h12.json`).

The keyboard's own clock state (INFO `clock`: `state`, `set_ms`, `skew_ms`, `span_s`) is in `status` as
`link.device.status.extra.clock` (`docs/contracts/clock/channel.md`), and `status.service.last_time_sync_ms` is when
the keyboard last answered a TIME_SET.
