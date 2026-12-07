# Contract: display sleep and screen protection

Behaviour and rationale: `docs/DESIGN-sleep.md` (normative for behaviour; this directory is normative for
interfaces). Feature id: `power`. Device channel: **6**.

## Lanes and ownership

| lane | branch | may touch |
|---|---|---|
| firmware | `power-fw` | `firmware/components/power/**` (new component: state machine, channel 6 handler, policy in NVS, settings keys, its `test_host/` host tests), `firmware/components/protect/**` (new component: pixel shift, ambient clock, refresh pass, static watchdog — ambient and the refresh pass are full-screen overlays on `lv_layer_top()`, not pages of the UI screen registry, so they never appear in the pager or the dock), `tests/test_m80fw_power*.py` |
| service | `power-host` | `host/crates/m80d/src/features/power/**` (new), `host/crates/m80-ipc/src/api/power.rs` (new), `host/crates/m80ctl/src/cmd/power.rs` (new), `host/crates/m80-proto/src/chan/power.rs` (new) + `host/crates/m80-proto/tests/golden_power.rs`, `host/crates/m80-sim/src/chan/power.rs` (new), `host/tests/power*.rs`, `host/docs/ipc/power.md` |
| ui | `power-ui` | `host/ui/src/features/power/**` (new; its route keeps the id `sleep`, replacing the "Soon" placeholder) |

Registry lines (one per Rust crate: `features/mod.rs`, `api/mod.rs`, `cmd/mod.rs`, `chan/mod.rs` in m80-proto and
m80-sim) are added once by `tools/new-feature.sh power --chan 6` before the lanes branch; the firmware and UI
discover their parts without registry edits (`docs/EXTENDING.md`). Wire fixtures as golden vectors:
`fixtures/vectors.py` (generated `fixtures/vectors.json`).

## Acceptance tests

Firmware (emulator, virtual time; assert on `m.ledc.duty()`, the panel model's captured DCS commands and
frame output): each transition in the state table below; first touch while OFF/DIM wakes and is not
delivered to the UI; heartbeat loss → local fallback; boot = ON; policy persisted per NVS; DISPLAY events
emitted with the right `why`; pixel shift moves the frame within ±3 px over time; static-content watchdog
forces ambient mode; refresh pass precedes display-off; property test from DESIGN-sleep.md.

Service (against `m80-sim` with a fake `IdleSource`): USER_STATE on every change + 30 s heartbeat; `active`
sent immediately on first input after idle; debounce; suspend/resume ordering; POLICY_SET after HELLO and on
change; override (`keep awake`, `sleep now`) expiry; IPC round trips + `power` notifications.

Overrides and lost contact (amendment below; the follow-up lanes `power-fw2` and `power-host2` own these): the
parity scenarios P1–P11 of "Overrides and lost contact", each run against the firmware (host tests of `power_sm`,
emulator) and against the simulator.

UI (mock client): policy form validation and debounced save; live display-state indicator from
notifications; override buttons; disabled state when no device.

## State table (device)

| current | input | next | action |
|---|---|---|---|
| any | USER_STATE active, or touch | ON (touch: for `touch_awake_s` unless host active) | display off: resume rendering (panel put to sleep with DCS, see OFF: reset + init, sleep-out + display-on, backlight still 0); then backlight ramp to the user's brightness (250 ms) |
| ON | no activity for `dim_after_s` | DIM | backlight → `dim_level` (600 ms ramp) |
| DIM | no activity for `off_after_s` (from last activity) | OFF | backlight 0 → refresh pass (1.5 s) → the board's display-off path → pause rendering. The display-off path is the backlight alone by default (hw-align B5: the panel keeps refreshing, as the vendor firmware does); DCS display-off (0x28) + sleep-in (0x10) only with the run-time switch `SET dbg.panel_sleep {"on": true}` (default off, not persisted) |
| any | USER_STATE display_off / suspending, or USB suspend | OFF | as above, immediately |
| any | USER_STATE locked | per `on_lock` | |
| any | no USER_STATE for 90 s | (unchanged) | switch to local timers only |

Defaults: `dim_after_s` 120, `off_after_s` 300, `dim_level` 15, `on_lock` "off", `wake_on_touch` true,
`touch_awake_s` 30, `always_on_clock` false, `pixel_shift` true, `static_limit_s` 600.

## Seams this feature adds (firmware lane owns them)

The registry has no hook yet for two things this feature needs; the firmware lane adds them, minimal and
documented in `docs/EXTENDING.md`: (1) a display-layer offset/flush hook so the whole UI can be shifted by a
few pixels and rendering can be paused/resumed; (2) a single brightness arbiter so the user brightness
setting, dim level and off state compose (the `brightness` setting stays the user's value; the arbiter
decides the PWM duty).

`on_lock`, the `ambient` display state and the error payload for a bad policy value (`{"code": 2, "msg":
"<key>"}`) are fixed by `fixtures/vectors.json`.

## What the firmware decided (wave 1; normative for the device, `firmware/components/power/include/power_sm.h`)

Where this contract or DESIGN-sleep.md left room, m80fw does the following (host-tested in
`firmware/components/power/test_host/`, emulator-tested in `tests/test_m80fw_power*.py`):

* **Priority** (the first rule that applies decides): (1) a touch within `touch_awake_s` → ON `touch` — touch
  beats every timer, an idle or display-off host, `locked` and even USB suspend; (2) USB suspend → OFF;
  (3) USER_STATE `suspending` → OFF; (4) override `sleep` → OFF; (5) override `awake` → ON; (6) `display_off`,
  `locked` + `on_lock: off` → OFF; (7) the inactivity timers from the last activity (`locked` + `on_lock: dim`
  caps ON at DIM). `always_on_clock` turns every OFF into AMBIENT except the hard ones (2–4). So with USER_STATE
  `suspending` and a `sleep` override both in force the display is OFF with `why` `host_suspending` (m80-sim follows
  the same order since the wave-2 integration; parity tests on both sides).
* **Monotonic:** without new activity the display never gets brighter (OFF < AMBIENT < DIM < ON). Activity is a
  touch, a USER_STATE `active` (continuous while it is the live host's latest word), an `awake` override
  (continuous while in force), boot, and a USB resume while no host is live.
* **Heartbeat = USER_STATE only.** The host is live while a USER_STATE arrived within 90 s; PING, STATS and
  other traffic do not count. Without one (no idle source in m80d, a host that stopped) the device runs on its
  local timers. A HELLO drops the previous host's word (its user state), so a new session starts on local
  timers until it sends USER_STATE.
* **Overrides** (wave 1): `awake` until its `for_s` or `none`; `sleep` until a touch or an OVERRIDE
  `none`/`awake` (a USER_STATE `active` does not end it on the device: m80d sends `none` at the next user input).
  m80d re-sends a running `awake` after every HELLO. Wave 1 let overrides outlive a HELLO and a host loss; that
  is **amended**: "Overrides and lost contact" below.
* **Start-up** (integration, 2026-11-13): the start-up screen (`components/boot`) counts as activity while it
  shows: the inactivity timers run from the end of start-up (the last `M80_PHASE_LINK` hook, right before the link
  task and the cut to Home), not from power's boot hook in `M80_PHASE_SETTINGS`, so a slow start-up never dims.
* **Touch:** the first touch while not ON (OFF, AMBIENT, and DIM too) wakes and is not delivered to the UI; a
  press held ≥ 1 s keeps counting as activity every second. With `wake_on_touch` false a touch while OFF or
  AMBIENT is swallowed and ignored; while DIM it is still delivered and is activity.
* **USB:** suspend → OFF; after resume the device waits for a fresh USER_STATE if a host was live, else the
  resume itself wakes it.
* **DISPLAY events** on every transition except the boot one (boot = ON `boot` is in HISTORY only). HISTORY is
  cut to what fits the peer's negotiated frame size (≤ 52 bytes per event).
* **Policy** is stored in NVS (a 24-byte blob) only when a POLICY_SET changes it; the device logs the applied
  policy then. OVERRIDE `for_s` above 30 days → ERR 2 `for_s`; absent or null = until `none`.
* **Actuators** (all through the brightness arbiter: PWM duty = min(the user's `brightness`, the power limit)):
  OFF = backlight 0 → refresh pass → the board's display-off path → rendering paused (a wake during the refresh
  pass aborts it). "Panel sleep" / "panel asleep" in this contract means that path (`dbg.power` `panel_awake`
  false): **backlight only by default** (hw-align B5; no DCS command reaches the panel, which keeps refreshing);
  with `SET dbg.panel_sleep {"on": true}` (run time only, not persisted) also DCS display-off + sleep-in, and
  the wake then re-initialises the panel (reset pulse, init table, sleep-out, display-on). AMBIENT from a lit
  UI: backlight 0 → refresh pass → ambient overlay → ramp to `dim_level`. Waking renders a fresh frame first
  (~80 ms), then (DCS path only) sleep-out/display-on, then the ramp.
* **Protection** (`protect` component): pixel shift moves the whole UI 1 px every 60 s along a closed 7×7 spiral
  (±3 px, 96 steps) while lit, centred when `pixel_shift` is off; the dock (chrome) hides 10 s after the last
  touch while ON (not configurable) and returns on a touch; the static watchdog samples a 30×30 luma grid every
  2 s, a change is ≥ 10 % of samples moving by > 24, a pixel-shift step is never a change, and after
  `static_limit_s` without one it latches ON → AMBIENT (`static_watchdog`) until a touch, a fresh host `active`
  or an `awake` override; the ambient clock moves every 30 s. The refresh pass is 12 full-screen phases of
  125 ms; `dbg.power` SET `{"refresh": true}` runs one on demand ("clear ghosting"), `{"usb": "suspend"|"resume"}`
  injects bus events for tests.
* **Diagnostics:** GET `dbg.power` (state, why, host/user/override, limit, panel/paused, offsets, chrome, ambient,
  refresh and watchdog counters). It does not include the policy (POLICY_GET does).

Known differences of the simulator (`m80-sim`, used by the service tests) that stay: it models no pixel shift,
refresh pass or static watchdog. Its host-state and override behaviour must follow "Overrides and lost contact".

## Overrides and lost contact (amended, wave 2, 2026-11-13)

**Decided** (rulings of 2026-11-13: every override ends at a HELLO and a `link` override after 90 s without a
frame, D2/D3; the service drops its own record likewise, S2/S3): a "keep awake" override set from a computer ends
when the keyboard has lost contact with the service for a defined time, and the normal sleep policy resumes. Built today (wave 1), the two device implementations
differ: **m80fw** keeps every override across a host loss and a HELLO, so an `awake` "until cancelled" from a
service that died keeps the screen on for ever; **m80-sim** forgets the host's state *and* every override once no
host frame of any channel arrived for 90 s, keeps overrides across a HELLO, and also uses "any frame" as the
heartbeat for the host's user state where m80fw uses USER_STATE only. From this amendment on both must do exactly
the following (normative for the device; m80fw `power_sm.h` and `m80-sim` `chan/power.rs`):

| # | rule |
|---|---|
| D1 | An override has an **origin**: `link` (set by OVERRIDE on channel 6) or `keyboard` (set on the keyboard's Settings page: Sleep now, Keep awake; `docs/contracts/settings-device/`). |
| D2 | **Contact** is the arrival of any valid frame from the host, on any channel (PING, INFO, STATS, USER_STATE, any request, and the host's RSP / ERR answers to the device's own requests such as CHANGED or SUBSCRIBE — integration decision, 2026-11-13: m80fw counted them from the start, m80-sim now does too). A `link` override, `awake` or `sleep`, **ends when there has been no contact for 90 s** (`POWER_CONTACT_MS` = 90 000). |
| D3 | **A new session ends every override**: when a HELLO is accepted, every override ends, `link` and `keyboard` alike. A service that still wants its `awake` re-sends it right after the handshake, with the time left (m80d does, wave 1). |
| D4 | Ending an override never brightens the display: an `awake` that ends counts as activity until the moment it ended (the existing expiry rule), so the policy resumes from there (DIM `dim_after_s` later, OFF after `off_after_s`); a `sleep` that ends leaves the display as it is until activity (the monotonic rule). The first transition after a D2 ending has `why` `host_lost`; after a D3 ending, the usual reason (`timer`, `host_active`, …). |
| D5 | Unchanged: an override ends at its `for_s`, by OVERRIDE `none` or another override, and `sleep` also by a touch. A `keyboard` override does not end by D2 (no link asked for it). |
| D6 | The host's **user state** is separate and unchanged (m80fw's wave-1 rule, now also the simulator's): it counts while a USER_STATE arrived within 90 s, other traffic does not refresh it, and a HELLO drops the previous host's user state. |

**Why 90 s.** The KVM switch and the service restart are settled by the handshake (D3), not by the timer: moving
the keyboard to another computer running the service ends the override at that computer's HELLO, seconds later; a
restarted service starts a new session with no record of the override; the same service reconnecting re-sends it
within the same handshake. The timer only has to catch a service that is gone with nobody taking over (crashed or
stopped, the computer shut down with its port still powered, a powered hub). A live service sends a frame at least
every 10 s (protocol liveness; m80d's keepalive), so 90 s is nine missed keepalives: load, a busy service or a USB
hiccup that recovers without a HELLO never ends an override (nothing would re-send it, since no HELLO follows).
90 s is also the device's existing host-loss constant (`POWER_HEARTBEAT_MS`, `why` `host_lost`) and the
simulator's, so the device keeps one notion of "host lost", and being late costs 90 s of backlight, the bound
`docs/DESIGN-sleep.md` already accepts for a silent host. The link-liveness window (15 s) would be shorter for no
gain and would end overrides during stalls that the service never notices.

**Service side** (m80d), so the desktop never shows an override the keyboard no longer has:

| # | rule |
|---|---|
| S1 | After every handshake m80d re-sends a running `awake` with the time left (built). |
| S2 | m80d ends its own record of an override (notification `{"override": null}`) once it has had **no device session for 90 s**. A session within 90 s gets S1 instead. |
| S3 | When the computer wakes from sleep (the idle source reports the resume), m80d ends its record if the sleep lasted **90 s or more** (wall-clock time since the suspend); after a shorter sleep it keeps the record and re-sends a running `awake` as in S1. |

Left as is (documented): with `idle_source = "none"` m80d cannot see the computer sleep, and a service that stays
linked but sends nothing for 90 s without sleeping (stopped in a debugger) keeps showing an override the keyboard
has ended, until its end, a cancel or the next handshake.

**Keyboard overrides** (settings-device key `power.override`): Sleep now and Keep awake on the keyboard set a
`keyboard` override at once. With a computer attached the keyboard reports it; m80d applies it exactly like
`power.override` (record, notification, OVERRIDE), and the OVERRIDE replaces the keyboard override by a `link`
override with the same end, to which D2 then applies. With no computer attached it stays the keyboard's and ends
at its time, by the row, by a touch (sleep) or at the next HELLO (D3); it is never reported later.

**Parity scenarios** (each run against m80fw — `power_sm` host tests and the emulator — and against m80-sim; S-rules
against m80d with m80-sim; `policy_default`):
* P1 `awake` without `for_s`, then only PING every 10 s (no USER_STATE) for 5 min (below `static_limit_s`): the
  override holds and the display stays ON, although the host's user state lapsed after 90 s (D2, D6).
* P1b (added at integration) `awake` without `for_s`, then nothing from the host but its answers to the device's own
  requests (a CHANGED answered with an ERR): the 90 s of D2 count from the last answer, not from the OVERRIDE (an
  answer is a frame from the host). Firmware run: one answer 9.5 s after the OVERRIDE (the device then stops
  reporting once its link lapses after 15 s of silence) moves P2's DIM `host_lost` to 90 + 120 s after the answer.
  Simulator run: a CHANGED every 10 s answered with ERR 1 holds the override for 5 min; it ends 90 s after the last
  answer.
* P2 `awake` without `for_s`, then no frame at all: ON with `why` `override` at 89 s; the override has ended at
  90 s (`dbg.power` / sim state); DIM at 90 + 120 s with `why` `host_lost`; OFF at 90 + 300 s.
* P3 `sleep`, then no frame at all: the override ends at 90 s and the display stays OFF; a touch wakes it as usual.
* P4 `awake` for 3600 s, then a HELLO (same `host_id`, and another), with nothing re-sent (device run: emulator,
  sim): the override has ended and the display stays ON until DIM 120 s after the HELLO. Service run (m80d with
  m80-sim): S1 re-sends `{"mode": "awake", "for_s": <left>}` after the handshake, the display stays ON with `why`
  `override`, and `power.get` keeps the same `until_ms`.
* P5 a `keyboard` `awake` with no link: holds through 5 min without any frame; ends at the next HELLO; ends at
  its 3600 s.
* P6 a `keyboard` `awake` with a computer attached. Firmware run (power-fw2, the test acting as the host): the
  device sends CHANGED with `settings_device_changed_awake_req`'s payload (`for_s` ≤ 3600); the test answers ok
  and sends OVERRIDE `awake` → `dbg.power` origin `link`; then P2 holds. Service run (power-host2): the
  `power.override` handler's `apply`, called directly with that value, sends OVERRIDE `awake` and records it. The
  whole path (keyboard → CHANGED → m80d → OVERRIDE) is the integration's cross-stack test.
* P7 m80d: unlinked for 60 s then linked again → the `awake` is re-sent; unlinked for 100 s → `{"override":
  null}` notified at 90 s and nothing is re-sent at the next handshake.
* P8 m80d with a fake idle source: a 120 s sleep → the record ends at the resume; a 30 s sleep → kept and re-sent.
* P9 KVM: m80d A sets `awake` until cancelled; m80d B (another config dir and `host_id`) handshakes with the same
  device → the device has no override, B's `power.get` `override` is null, A's record ends 90 s after its session
  ended.
* P10 service restart: a new m80d process with A's config handshakes → the device's override has ended, `power.get`
  `override` null.
* P11 `dbg.power` reports `ovr_origin` (`"link"` \| `"keyboard"` \| null) and `contact_ms` (ms since the last
  valid host frame, null before any).

## Follow-up lanes (not built by this amendment)

**Decided** (2026-11-13): both lanes are part of wave 2; `power-fw2` branches after the hw-align lane has merged.

**`power-fw2`** — firmware. May touch `firmware/components/power/**` and `tests/test_m80fw_power*.py`. The one
core seam it needs (item 2, `appstate_rx_age_ms`) is added by the maintainer with the wave's seam stubs, before
the lane branches. `firmware/components/power/**` is also in the hw-align lane's paths (its B5): power-fw2
branches after hw-align has merged.
1. `power_sm`: an origin per override; contact time as an input (`power_sm_contact(s, now)`, or read in
   `power_sm_tick`); D2 in `power_sm_tick` (`link` overrides only, 90 s, `host_lost`); D3 in `power_sm_hello`
   (every override ends, an `awake` counting as activity until then). Host tests for D1–D6 and the property test
   extended with link silence and HELLOs.
2. Contact source: `appstate` gains `uint32_t appstate_rx_age_ms(void)` (ms since the last valid frame from the
   host, `UINT32_MAX` before any), fed by the existing `services_on_rx` → `appstate_note_rx` (maintainer seam,
   see above); `power_core` reads it on its tick.
3. Keyboard overrides: `power_core_keyboard_override(power_ovr_t mode, uint32_t for_s)` (origin `keyboard`); the
   settings-device key `SD_KEY(power_key, .key = "power.override", .label = NULL, …)`: `encode` writes the last
   keyboard request (`mode`; for `awake` the seconds left until the end chosen on the keyboard) and returns false
   once that request has ended for any reason other than a HELLO (its end passed, a touch ended a `sleep`, the row
   turned it off, an OVERRIDE from the link replaced it); an override ended only by a HELLO (D3) is still encoded,
   so a report left unanswered when the link dropped is re-applied by the same computer after the HELLO
   (settings-device "Delivery"). `outcome` REJECTED ends the keyboard override if it is still the
   keyboard's and shows `sd_toast(FAILED, "Keep awake failed: <reason>")` or "Sleep now failed: <reason>"; DROPPED
   does nothing.
4. Settings rows (`SD_ROW`, `docs/contracts/settings-device/README.md` "The Settings page"): Sleep now (main, 200,
   button "Sleep": keyboard `sleep`), Keep awake (main, 300, switch, "FOR 1 HOUR": on = keyboard `awake` 3600 s,
   off = `none`; its level reads whether an `awake` of either origin is running, so it turns off by itself),
   Clear ghosting (About, 500, action "Run", "TAKES 2 SECONDS": `protect_refresh_start()` under the LVGL lock,
   disabled while a pass runs).
5. `dbg.power` gains `ovr_origin` and `contact_ms` (P11). Emulator tests P1–P6, P11.

**`power-host2`** — service and simulator. May touch `host/crates/m80d/src/features/power/**`,
`host/crates/m80-sim/src/chan/power.rs`, `host/tests/power*.rs`, `host/docs/ipc/power.md`.
1. m80-sim: the host's user state lives on USER_STATE only (90 s) and a HELLO drops it (`on_hello`); overrides end
   at a HELLO (D3); `link` overrides end after 90 s without any host frame (D2, today's `host_lost` path, now
   separate from the user state); a USER_STATE `active` no longer ends a `sleep` override (today's rule 3 in
   `chan/power.rs`; m80fw never did, D5 — m80d sends `none` at the next input); a test API `power::keyboard_override(sim, mode, for_s)` (origin `keyboard`; the
   test sends the CHANGED report itself with `Sim::request_raw`). Simulator tests P1–P5.
2. m80d: S2 and S3; the `power.override` `DeviceSettingHandler` (registered at start through
   `settings_device::device_settings(h)`; `apply` = exactly the built `power.override` IPC path: the same
   validation, send OVERRIDE, then record and notify — so a failed OVERRIDE records nothing; a value the IPC path
   would refuse → `Rejection("not an override")`, an OVERRIDE that fails → `Rejection("no reply")`, one the device
   refuses (e.g. `for_s` above 30 days, ERR 2) → `Rejection("refused")`). Service tests P4, P6 (service run),
   P7–P10. *Amended on 2026-11-15 (design hand-off, `design/foundations/wording.md` "Toast reasons (keyboard)";
   built by the follow-up lane `wording-host`):* the keyboard's toast reads the design's reasons, so a value the IPC
   path would refuse → **`Rejection("not supported")`** (was `not an override`), an OVERRIDE the device refuses (or a
   keyboard without the `power` capability) → **`Rejection("not accepted")`** (was `refused`); `no reply` stays.
3. `host/docs/ipc/power.md`: the override ending rules (ipc.md "Overrides").
