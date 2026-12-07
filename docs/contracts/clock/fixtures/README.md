Fixtures of the clock contract (`../README.md`, `../channel.md`, `../ipc.md`); every lane's tests load them relative to
the repo root. Two generators:

    .venv/bin/python tools/m80link.py                                 # vectors.py -> vectors.json (with every other vector file)
    .venv/bin/python docs/contracts/clock/fixtures/gen_fixtures.py    # everything else here (--check to compare)

`gen_fixtures.py` holds the reference model of the rules (the record, the restore decision, TIME_SET, the row texts,
the screen's timers without a computer, the service's re-sync decision); the expectations below are its output. A lane
that finds the model and the prose disagree stops and reports (contract rule 2). Integers can be up to 2^63 (µs since
1970, LP counts): parse them as 64-bit, not as doubles.

**Golden frames** (`vectors.py` → `vectors.json`, names `clock_*`; append only once committed), all on control
channel 0; readable payloads in `wire_examples.json`:

| vectors | message |
|---|---|
| `clock_info_rsp_none`, `_kept`, `_synced` | INFO with `clock`: a power-on with nothing set; after a restart before the handshake's TIME_SET (the last sync's facts carried); after the TIME_SET that followed a day alone (−1250 ms over 86400 s) |
| `clock_time_set_rsp`, `clock_time_set_before_floor` | TIME_SET's unchanged answer; a TIME_SET of 2025-01-01 (applied, not kept) |
| `clock_get_h12_req` / `_rsp`, `clock_set_h12_req` / `_rsp`, `clock_set_h12_err` | control GET / SET of `clock.h12`, and ERR 2 for a value that is not a bool |
| `clock_get_unlinked_off_req` / `_rsp`, `clock_set_unlinked_off_req` / `_rsp`, `clock_set_unlinked_off_err` | the same for `power.unlinked_off_s` (900 set; ERR 2 for 30 or 90) |
| `clock_changed_h12_req`, `clock_changed_h12_rsp`, `clock_changed_unlinked_off_req` | CHANGED from the keyboard (24-hour off; Screen off "Never") and the time feature's acknowledgement |

**Device** (clock-fw, clock-power-fw):

| file | content |
|---|---|
| `record_layout.json` | the slot layout (`fields`: name, offset, size, type), the magic, version, floor, and `examples`: slot bytes (`hex`) with `valid`, `invalid_because` (`crc`, `magic`, `version`, `tz`, `floor`) and the parsed `fields` |
| `restore_cases.json` | `cases`: `reset` (the ROM cause), the two `slots` as hex, `lp_now`, `cal` (this boot's period, Q19 µs) → `expect` {`state`, `why`, `slot`, `gap_ms`, `unix_us`, `tz`}; `constants` |
| `time_set_cases.json` | `steps`, one keyboard from power-on: each TIME_SET (`before_ms`, `before_valid`, `set_ms`, `tz`; `restart_before`: a kept restart happened first) → `expect` (`state`, `set_ms`, `has_skew`, `skew_ms`, `span_s`, `kept`: the record holds the time afterwards, `anchor_written`) and the INFO `clock` member then |
| `rows_text.json` | `format_hm` (Home and the ambient clock), the Keyboard page's `time`, `clock` and `tz` texts from the `struct tm` values the firmware gets, and the 24-hour switch's level |
| `unlinked_cases.json` | `power.unlinked_off_s`: `accepted` values → `text`, `choice_on` (the Screen off row that is on, or null), `dim_after_s`, `off_after_s` (null = no timer); `refused` values → the ERR 2; `effective`: linked or not → the timers in force; the five `choices` with their row ids and labels |

**Service** (clock-host):

| file | content |
|---|---|
| `resync_cases.json` | `cases`: the zone `last_sent`, the `prev` observation and the `now` one (wall and monotonic ms, `tz_min`, `tz`) → `expect` {`sync`, `why`: `zone` \| `jump` \| null} (README R3) |

**IPC** (`{"params", "result"}` or `{"params", "error"}`; the notification file is the params of one notification):

| file | content |
|---|---|
| `ipc_status_clock.json` | the part of `status` this contract adds: `link.device.status.extra.clock` (every other member as `gaps1/fixtures/ipc_status.json`) |
| `ipc_settings_get_h12.json` | `settings.get {"key": "clock.h12"}` |
| `ipc_settings_set_unlinked_off.json`, `ipc_settings_set_unlinked_off_error.json` | `settings.set` of `power.unlinked_off_s` 900, and 90 refused (`-32001`, `device_code` 2) |
| `ipc_settings_device_notification_h12.json` | the `settings_device` notification for 24-hour time turned off on the keyboard, acknowledged |
