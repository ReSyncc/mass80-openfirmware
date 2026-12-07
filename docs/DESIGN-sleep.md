# Planned: display sleep

Status: designed, not implemented. Additive to protocol v1 (new channel 6 "power").

**Goal:** the screen sleeps when the user is not actively using the computer and wakes the moment they are,
and it can never get stuck dark or stuck on.

## Who knows what

* The **computer** knows whether the user is active: keyboard/mouse idle time, display sleep, screen lock,
  system suspend/resume. The screen module cannot see key presses (the key matrix is a different controller),
  so the service is the primary signal.
* The **device** knows about touch, link health, and USB bus state, and owns the actual power actions.

## Protocol (channel 6 "power")

| method | dir | payload |
|---|---|---|
| USER_STATE | host→dev EVT | `{"state": "active"\|"idle"\|"display_off"\|"locked"\|"suspending", "idle_s": uint}` — sent on every change and re-sent every 30 s as a heartbeat |
| POLICY_SET | host→dev REQ | `{"dim_after_s", "off_after_s", "dim_level", "on_lock": "off"\|"dim"\|"stay", "wake_on_touch": bool, "touch_awake_s", "always_on_clock": bool}` |
| DISPLAY | dev→host EVT | `{"state": "on"\|"dim"\|"off", "why": text}` — for the UI and for logs |

## Device state machine

`ON → DIM → OFF`, driven by the newest of: host USER_STATE, local touch, link/USB events.

* `active` → ON immediately (backlight ramp, panel out of sleep, rendering resumes).
* `idle` → DIM after `dim_after_s`, OFF after `off_after_s` (timers run on the device from the last activity,
  so a lost heartbeat cannot keep the screen on).
* `display_off` / `suspending` → OFF now. `locked` → per `on_lock`.
* **Touch always wakes** the screen for `touch_awake_s` even if the host says idle; the first touch only
  wakes and is not delivered to the UI (no accidental Deck presses).
* OFF means: backlight PWM 0, the board's display-off path (backlight only by default, as the vendor firmware
  does; DCS display-off + sleep-in only with `dbg.panel_sleep` on: `docs/contracts/hw-align/README.md` B5), LVGL
  rendering paused, CPU frequency lowered, plugins get a `suspend` callback; touch controller and link stay alive.
* Optional always-on clock: instead of OFF, a very dim clock that shifts position periodically.

## Robustness rules (what makes it "robust")

1. **Host silent** (service not running, crashed, computer off but port still powered): no heartbeat for 90 s
   → fall back to device-local policy: stay on while touched, otherwise OFF after `off_after_s`.
2. **USB suspend/resume** from the bus is honoured directly (computer went to sleep → OFF; resume → wait for
   USER_STATE, wake on `active`).
3. **Reboot / KVM switch:** boot with the screen on, then follow rule 1 until a host says HELLO.
4. State changes are debounced (no flicker when the user is typing intermittently at the idle threshold) and
   the host sends `active` immediately on the first input after idle.
5. Policy is stored per computer profile with a global default; sane built-in defaults apply before any
   host has configured it.
6. Every transition records its reason; the last N are readable over the link for debugging "why did it
   sleep / not sleep".

## Host side

`IdleSource` trait with per-platform implementations: macOS (HID idle time, display sleep, screen lock,
sleep/wake notifications), Windows (last-input time, monitor power, session lock, suspend/resume). A manual
override in the UI: "keep awake for 1 h", "sleep now". Media playback or a full-screen presentation can
optionally count as active.

## Tests

* Firmware in the emulator with virtual time: every transition in the state machine, asserted on backlight
  duty, the panel's captured sleep/wake commands, and paused frame output; touch-wake swallows the first tap;
  heartbeat-loss fallback; boot behaviour.
* Service against the simulator with a fake `IdleSource`: debouncing, immediate `active`, heartbeat cadence,
  suspend/resume sequences, per-profile policy push.
* Property test: for any interleaving of host states, touches and link drops, the device never stays OFF
  with a touch in the last `touch_awake_s`, and never stays ON longer than `off_after_s` without activity.

## Display protection (image retention)

**Panel type.** The stock firmware drives an ST7701 controller with a separate PWM backlight on GPIO23
(`re/FINDINGS.md`). ST7701 is a TFT-LCD driver and an OLED has no backlight, so this is a backlit **LCD, not
OLED**. Listings describe it as IPS; that is unconfirmed. Consequence: the risk is *image retention*
(a static image leaving a faint, usually temporary ghost) plus slow backlight-LED ageing — not the permanent
per-pixel wear OLEDs suffer. Retention gets worse with long static content, high brightness and heat.

Layers, cheapest first; all on by default, each configurable:

1. **Sleep** (above) — a dark, sleeping panel cannot retain anything. This is the main protection.
2. **Auto-dim** before sleep, and a brightness cap; lower drive = less stress and longer backlight life.
3. **Pixel shift** — the whole UI drifts by 1–3 px on a slow orbit (every few minutes), invisible in use.
   Implemented once in the display layer so every screen and plugin gets it for free.
4. **No permanently static chrome** — status icons/dock auto-hide after a few seconds; clock digits and
   static labels are the usual ghost sources, so the home clock subtly changes position or layout over time.
5. **Screensaver / ambient mode** between "active" and "off": slow-moving clock, drifting wallpaper
   (slow pan/zoom), or wallpaper rotation. Used when the user wants the screen visible while idle
   ("always-on clock"), never a static frame.
6. **Wallpaper rotation** on a timer for the home screen.
7. **Refresh pass** — when going to sleep, and after long static periods, play a few seconds of full-screen
   moving greys/inversion to relax the liquid crystal; also exposed as a manual "clear ghosting" action.
8. **Static-content watchdog** — the firmware tracks how long the frame has been (nearly) unchanged at high
   brightness; past a threshold it forces layer 5 regardless of what a plugin is drawing. Plugins cannot opt out.

Tests: emulator checks that over N virtual minutes of a static screen the frame's pixel offset changes
(shift), chrome hides, the watchdog fires and switches to ambient mode, and the refresh pass runs before
display-off; property test that no pixel region stays identical beyond the configured limit while lit.
