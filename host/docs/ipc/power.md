# IPC: `power.*`

Part of the m80d IPC API; framing, conventions and error codes: [`../IPC.md`](../IPC.md). Types:
`m80_ipc::api::power` (`host/crates/m80-ipc/src/api/power.rs`); served by
`host/crates/m80d/src/features/power/`. Contract: `docs/contracts/power/ipc.md` (normative), device
channel `docs/contracts/power/channel.md`, behaviour `docs/DESIGN-sleep.md`; the brightness, the shared
slot and clear ghosting: `docs/contracts/gaps1/README.md` "Row 6", "Row 7", "Row 9" (fixtures
`docs/contracts/gaps1/fixtures/ipc_power_*.json`).

Display sleep: the service tells the device whether the user is active (channel 6 USER_STATE, from
the computer's idle time, display sleep, screen lock and suspend/resume), owns the display policy
(brightness included), relays overrides and reports what the device's display does.

| method | params | result |
|---|---|---|
| `power.get` | `{"slot"?: Scope}` | `{"policy": Policy, "display": Display \| null, "user": User, "override": Override \| null, "scope": Scope, "slot": Scope}` |
| `power.set_policy` | `{"policy": PartialPolicy, "scope"?: Scope, "slot"?: Scope}` | `{"policy": Policy, "slot": Scope}` |
| `power.override` | `{"mode": "awake" \| "sleep" \| "none", "for_s"?: uint}` | `{}` |
| `power.history` | — | `{"events": [{"state", "why", "t_ms"}]}` |
| `power.refresh` | — | `{}` |

| topic | notification method | params |
|---|---|---|
| `power` | `power` | exactly one of `{"display": Display \| null}`, `{"user": User}`, `{"override": Override \| null}`, or the policy part `{"policy": Policy, "scope": Scope}` |

All times are the **service's wall clock, Unix ms**.

## Types

**Policy** — exactly the keys and ranges of the channel's policy map:

| key | type | range | default |
|---|---|---|---|
| `dim_after_s` | uint | 5–86400 | 120 |
| `off_after_s` | uint | `dim_after_s`–86400 | 300 |
| `dim_level` | uint | 1–100 (percent) | 15 |
| `on_lock` | text | `"off"` \| `"dim"` \| `"stay"` | `"off"` |
| `wake_on_touch` | bool | | true |
| `touch_awake_s` | uint | 5–3600 | 30 |
| `always_on_clock` | bool | | false |
| `pixel_shift` | bool | | true |
| `static_limit_s` | uint | 60–86400 | 600 |
| `brightness` | uint \| null | 0–100 (percent, the user's backlight level: the same value as `settings` `brightness` and `status` `link.device.status.brightness`) | null |

`brightness` null: this slot sets no brightness and the keyboard keeps its own level. It is null for
every slot until set, including slots written before it existed; the "this computer" slot starts as
a copy of the global one, brightness included. A client before it (or any Rust client) ignores keys it
does not know.

**PartialPolicy** — any subset of those keys; `brightness` may be null (the slot sets none again), so
a full `Policy` read from `power.get` is always valid input.

**Scope** — `"global"` | `"this_computer"`.

**Display** — `{"state": "on" | "dim" | "off" | "ambient", "why": text, "since_ms": uint}`: the device's
display state and the reason of its last transition (`why`: the channel's values — `boot`,
`host_active`, `host_idle`, `host_display_off`, `host_locked`, `host_suspending`, `touch`, `timer`,
`usb_suspend`, `usb_resume`, `host_lost`, `override`, `static_watchdog`; treat unknown values as
text). `since_ms` is when the service learned of it (for the state found at link time: the device's
transition time converted through the INFO taken after HELLO). `null` while no device is linked, or
when the device has no `power` capability.

**User** — `{"state": "active" | "idle" | "display_off" | "locked" | "suspending", "idle_s": uint}`: the
state last reported to the device and the seconds since the last keyboard/mouse input (refreshed
with every sample). Tracked even without a device.

**Override** — `{"mode": "awake" | "sleep", "until_ms": uint | null}`.

## `power.get`

Params: none, or `{"slot": Scope}`. Result as above, e.g. (`docs/contracts/gaps1/fixtures/ipc_power_get.json`,
this computer's slot active):

```json
{"policy": {"dim_after_s": 60, "off_after_s": 180, "dim_level": 15, "on_lock": "off",
            "wake_on_touch": true, "touch_awake_s": 30, "always_on_clock": false,
            "pixel_shift": true, "static_limit_s": 600, "brightness": null},
 "display": {"state": "on", "why": "host_active", "since_ms": 1794500000000},
 "user": {"state": "active", "idle_s": 0},
 "override": null,
 "scope": "this_computer",
 "slot": "this_computer"}
```

`policy` is the slot `slot` names: without the param, the active scope's (the policy in effect, `slot`
= `scope`); with `{"slot"}`, that slot's ("this computer" as a copy of the global one while it was
never written). `scope` is always the active scope; reading never changes anything. A client sends
`slot` only when a `power.get` reported `slot` (an older service ignores the param and would answer
with the active slot). Errors: -32602 `data.key` `slot` for a bad `slot`. Params that are not an
object are ignored.

## `power.set_policy`

The service keeps two policy slots — **global** and **this computer** — and one *active scope*.

* With `scope`: that scope becomes active and the given keys are applied to its slot. An empty
  `policy` with a `scope` is how to switch scope; the result is then the now active slot's full
  policy. The "this computer" slot starts as a copy of the global one the first time it is used.
* With `slot`: the keys are applied to that slot **without switching the scope**. Writing the active
  slot is exactly the call without `slot`; writing the inactive one changes the config only (nothing is
  sent to the device, no notification). Writing the "this computer" slot while it was never written
  first copies the global one.
* Without `scope` or `slot`: the keys are applied to the active scope's slot.

The result is the written slot's full policy after the change and that slot (`slot`; without a
`slot` param it is the now active scope). The change is **all-or-nothing**: validated first (ranges
above; `off_after_s` ≥ `dim_after_s` after the change; `brightness` last), then persisted in the
`[power]` section of `config.toml`, then, if a device is linked and the policy in effect changed, sent
to the device (POLICY_SET, see "What the service sends the device"). When the policy in effect or the
active scope changed, the `{"policy", "scope"}` notification follows. Errors:

| code | when |
|---|---|
| -32602 | a bad value, unknown policy key, bad `scope` or `slot`, or `scope` and `slot` together (`data.key` `slot`); for the policy `data.key` names the **first** offending key in the policy key order above (then unknown keys), e.g. `{"code": -32602, "message": "invalid value for \"dim_after_s\"", "data": {"key": "dim_after_s"}}`. Also when the device rejects the policy (ERR 2): `data.key` is the device's key. Nothing was applied. |
| -32004 | the config file could not be written (nothing applied) |
| -32001 | the device rejected the policy with another error (nothing applied, file restored) |

Works without a device: the policy is pushed after the next HELLO. (A device that does not answer
does not fail the call either; the policy is pushed after the next HELLO, like every time.)

`settings.set {"key": "brightness"}` keeps its meaning (a raw device setting the service does not
store); the next POLICY_SET puts the slot's brightness back if the slot has one. The desktop sets
brightness with `power.set_policy`.

## `power.override`

* `awake` — keep the display on for `for_s` seconds (≥ 1), or until cancelled when `for_s` is omitted
  (`until_ms: null`). Re-sent with the remaining time after every handshake; the service clears it when
  it expires (notification `{"override": null}`).
* `sleep` — display off now, until the next user activity: the first keyboard/mouse input more than
  1 s after the call (the service then sends OVERRIDE `none` and USER_STATE `active` within a second),
  or a touch on the device. `for_s` is ignored; `until_ms` is `null`. Dropped when the link drops.
* `none` — cancel.

Result `{}`. Errors: -32602 (`data.key` `mode` or `for_s`), -32000 not linked, -32003 the device has
no `power` capability, -32001 / -32002 device error / timeout (the device refuses `for_s` above 30
days: -32001). Nothing is recorded when the OVERRIDE fails.

### When an override ends

`override` in `power.get` is the service's record. Besides its end, a cancel or (for `sleep`) user
input, the record ends — notification `{"override": null}` — when (contract `docs/contracts/power/README.md`
"Overrides and lost contact"):

| rule | the record ends | why |
|---|---|---|
| S2 | the service has had **no device session for 90 s** | the device has ended its override by then |
| S3 | the computer **wakes from a sleep of 90 s or more** (the idle source reports the resume; the time from the suspend notification, by the wall clock) | as S2: the device had no contact for 90 s |

A session within 90 s, or a wake after a shorter sleep, keeps the record and re-sends a running `awake`
with the time left (S1). On the device an override set over the link ends after **90 s without any frame**
from the service and at **every HELLO** (a new session); the re-send right after the handshake is what keeps
a running `awake` alive across a reconnect. So a KVM switch to another computer, or a restarted service,
leaves no override: the other computer's (or the new process's) HELLO ends it, and its `power.get` shows
none.

Left as is: with `idle_source = "none"` the service cannot see the computer sleep (S2 still applies), and
a service that stays linked but sends nothing for 90 s without sleeping (stopped in a debugger) keeps
showing an override the device has ended, until its end, a cancel or the next handshake.

### Overrides set on the keyboard

Sleep now and Keep awake on the keyboard's Settings page reach the service as a settings-device report
(key `power.override`, value `{"mode", "for_s"?}`; `docs/contracts/settings-device/`). The power feature
registers the handler at start and applies the value exactly as `power.override`: the same validation,
OVERRIDE (which turns the keyboard's override into one set over the link, with the same end), then the
record and the `{"override": ...}` notification — so the desktop shows it like any other. The keyboard is
answered with a reason when it fails (nothing is recorded):

| reason | when |
|---|---|
| `not supported` | a value `power.override` would refuse (-32602) |
| `not accepted` | the device refused the OVERRIDE (an ERR, e.g. `for_s` above 30 days), or has no `power` capability |
| `no reply` | the OVERRIDE got no answer, or could not be sent (link lost, not linked) |

### Brightness set on the keyboard

The keyboard's Brightness row reports the level it was released at (settings-device key `brightness`,
an integer 0–100). The power feature registers the handler at start and applies it exactly as
`power.set_policy {"policy": {"brightness": value}}` on the active scope: validation, the config file,
the `{"policy", "scope"}` notification, POLICY_SET (whose `brightness` the keyboard holds back while its
report is pending). It is answered ok also when nothing changed; otherwise with a reason:

| reason | when |
|---|---|
| `not a brightness` | the value is not an integer 0–100 |
| `could not save` | the configuration could not be written |
| `refused` | the device refused the POLICY_SET |

A change on the keyboard with no computer attached stays on the keyboard and is never reported; the
next handshake's POLICY_SET replaces it with this computer's slot value when the slot has one.

## `power.refresh`

Starts one refresh pass on the device ("clear ghosting": 12 full-screen phases of 125 ms) and answers
`{}` once the device has accepted it, without waiting for the pass to end. The device accepts it only
while its display is `on`. Errors:

| code | when |
|---|---|
| -32000 | no device is linked |
| -32003 | the device has no `power` capability, or its firmware has no REFRESH (ERR 1; message `the keyboard's firmware cannot clear ghosting`) |
| -32001 | the device refused: `data.device_code` 3 with `device_msg` `display not on` (the display is dim, off or ambient) or `busy` (a pass runs) |
| -32002 | no answer |

## `power.history`

The device's last (up to 32) display transitions, newest first:
`{"events": [{"state": "on", "why": "touch", "t_ms": 1794500005000}, ...]}`. `t_ms` is the service's
wall clock (the device reports its uptime; the service converts it with a fresh INFO). Errors: -32000,
-32003, -32001, -32002.

## Topic `power`

Notification method `power`, one part per notification, sent when that part changes:

```json
{"jsonrpc": "2.0", "method": "power", "params": {"display": {"state": "dim", "why": "timer", "since_ms": 1794500120000}}}
{"jsonrpc": "2.0", "method": "power", "params": {"user": {"state": "idle", "idle_s": 121}}}
{"jsonrpc": "2.0", "method": "power", "params": {"override": {"mode": "awake", "until_ms": 1794503600000}}}
```

The policy part has two keys, the policy in effect and the active scope
(`docs/contracts/gaps1/fixtures/ipc_power_notification_policy.json`):

```json
{"jsonrpc": "2.0", "method": "power", "params": {"policy": {"dim_after_s": 60, "off_after_s": 180, "dim_level": 15, "on_lock": "off", "wake_on_touch": true, "touch_awake_s": 30, "always_on_clock": false, "pixel_shift": true, "static_limit_s": 600, "brightness": 55}, "scope": "this_computer"}}
```

It is sent when the policy in effect or the active scope changes: `power.set_policy` on the active
slot, a scope switch (also when both slots are equal), a brightness set on the keyboard; not when only
the inactive slot changes, nor for a call that changes nothing.

On `subscribe`, the current values are sent right away, in the order `display`, `user`, `override`
(each possibly `null`), then the policy part. `user` is sent when the reported state changes (not for
the `idle_s` updates of heartbeats); `display: null` when the device goes away.

## What the service sends the device (channel 6)

* **POLICY_GET**, then **POLICY_SET**, after every HELLO (new link generation); POLICY_SET also
  whenever the policy in effect changes. POLICY_SET carries `brightness` when the policy in effect has
  one and omits it while it is null. A firmware that knows the key always reports `brightness` in its
  POLICY_GET answer; when the answer has none (a firmware before the key), or POLICY_GET fails (which
  does not fail the rest of the handshake's work), the service also sends control SET `brightness`
  with the policy's brightness after each POLICY_SET whose policy in effect has one, for as long as
  that session lasts.
* **USER_STATE** on every change of the reported state and at least every 30 s (heartbeat), with
  `idle_s`. The state is the first match of: suspending (between the system's sleep notification and
  the wake), `display_off` (all displays asleep), `locked` (screen locked, or another user on the
  console), `idle` (no input for `dim_after_s` of the policy in effect), `active`.
  * Towards less asleep (e.g. the first input after idle → `active`) it is sent at once.
  * Towards more asleep it is sent once seen in two samples at least 1 s apart (debounce: an input
    right at the idle threshold, or a display that wakes for a moment, does not flap the device).
  * `suspending` is sent before the system is allowed to sleep (the platform source waits for it, at
    most 2 s on macOS, 1.5 s on Windows); after the wake the fresh state is sent at once.
* **OVERRIDE** for `power.override` and for the keyboard's `power.override` report, a running `awake`
  override again after every handshake and after the wake from a computer sleep shorter than 90 s,
  `none` when a `sleep` override ends by user input.
* **HISTORY** after HELLO (to know the display state) and for `power.history`.
* **REFRESH** for `power.refresh`.

Nothing is sent to a device without the `power` capability.

Sampling cost: at most one sample per second while the user is active or idle (to see the first
input at once); while locked or with the displays asleep only on events and heartbeats when the
platform pushes display/lock changes (Windows); none while suspended. macOS polls display and lock
(no push): a sample reads the HID idle time (~0.1 µs) and re-reads display and lock state (~0.15–0.5
ms of window-server round trips) when there was input since the last read, else every 5 s.

## Configuration (`config.toml`)

```toml
[power]
idle_source = "system"        # "system" (macOS / Windows source) | "none" (no USER_STATE: the device
                              #  follows its own timers; e.g. for unattended emulator runs)
scope = "global"              # active slot

[power.global]                # the global slot (missing keys: defaults)
dim_after_s = 120
brightness = 55               # 0-100; absent: this slot sets no brightness

[power.computers.<host_id>]   # the "this computer" slot, keyed by this install's link.host_id
dim_after_s = 60              # ("local" when there is none)
```

Setting `brightness` to null removes the key.

`power.set_policy` rewrites the `[power]` tables (comments inside them are not kept; the rest of
the file is) after checking the result parses back to the same configuration. Values out of range
are rejected at load.

## Activity

The power feature records two things in the activity history (`ipc/activity.md`; kind `display`,
`docs/contracts/gaps1/README.md` "Activity kinds"): a DISPLAY to `on` from `off` or `ambient` (title
`Screen woke`) and a DISPLAY to `ambient` with `why` `static_watchdog` (title `Screen protector took
over`); `detail` is the `why`, `data` `{"state", "from", "why"}` (`from`: the display state the service
knew before, null if none). Dim and the other transitions are not recorded.
