# Contract: hardware alignment (before the first flash)

**Goal:** every board assumption in m80fw that `re/FINDINGS.md` §10 marks *contradicted* or *unknown* is
either corrected to what the vendor's 0.13.4 build (the one running on the owner's unit) does, or made
harmless if it turns out wrong. Gate: merged and green before any m80fw image is written to the keyboard.

Source of truth for every pin, level, delay and register in this document: `re/FINDINGS.md` §10.2 and §10.3
(table rows are cited as "row N"). Where this contract and §10 disagree, §10 wins and the lane reports it.

The owner will **not** remove the M-Panel to test anything. Nothing in this lane may depend on knowing what
the owner's panel reads on its contacts; see "M-Panel trigger" for how the firmware finds that out by itself.

## Board changes (all profiles)

| # | change | row |
|---|---|---|
| B1 | LCD reset: GPIO27, active low, pulsed on **every** boot before the panel init table, with the vendor's timing (take the pulse width and the delay before the first DCS command from §10.2). Also pulsed on the wake path if the panel was put to sleep with DCS (B5). | 1 |
| B2 | Touch reset: GPIO22, active low, pulsed before the FT5x06 is first addressed, on the normal path **and** on the safe-mode finger-hold path, with the vendor's timing. The finger-hold time budgets in the safe-mode contract include it; if the budget must grow, grow it and say so. (hw-fix1: the controller then needs some hundreds of ms before it reports anything -- seen on the unit -- so the finger hold waits for its first valid report and watches a 1 s window; safe mode entered by the finger hold does not reset it a second time for its screen.) (hw-fix2: on the unit the first valid report comes ~1.6 s after a reset, so after a **power-on** the finger hold does not reset the controller -- it has been starting since the plug went in, RSTN only driven high -- and the normal path's driver does not reset a controller the finger hold left running; every other reset kind pulses it as before. The vendor's pulse timing stays for every pulse that is made. `docs/contracts/safemode/README.md` trigger 4, amended.) | 2 |
| B3 | GPIO20 driven low as an output, as both vendor builds do. Nothing else uses it. | 4 |
| B4 | Backlight PWM 5000 Hz (was 2500). Resolution, channel and polarity unchanged. | 5 |
| B5 | Display off = **backlight duty 0 only** by default. The DCS display-off + sleep-in path stays in the code behind a run-time switch that defaults to off and is not persisted: `SET dbg.panel_sleep {"on": bool}` / `GET dbg.panel_sleep`. Power-state behaviour, timings and every power-contract observable are otherwise unchanged; the power contract's wording "panel sleep" now means "the board's display-off path". | 8 |
| B6 | The start-up log line about the M-Panel uses the corrected rule and prints the raw value. | 10 |
| B7 | `hw` profile flash frequency 40 MHz, the value the unit's running firmware uses (row 12). The emulator profile may keep its current value. Verify the app does not set `CONFIG_BOOTLOADER_WDT_DISABLE_IN_USER_CODE` (row 15) and add a build check that fails if it ever appears. | 12, 15 |

Not changed: DSI timing, init table, SD pins, PSRAM, USB switch sequence (rows 6, 7, 11, 13, 16 are confirmed).

## M-Panel trigger (replaces trigger 3 of `docs/contracts/safemode/README.md`)

Sampling, done once in the safe-mode decision after triggers 1 and 2 have been evaluated from RTC memory:

1. Acquire LDO channel 4 at 3300 mV (the same channel the SD card uses later; the later SD bring-up must
   cope with it being already on). Failure to acquire = trigger not evaluated, never a hang or abort.
2. GPIO45 input with the internal pull-down enabled; select lines GPIO46/47/48 as before.
3. Settle (start with 20 ms; the vendor only ever reads seconds after start-up, so this value is a guess
   that the unit will confirm or refute, see "self-arming").
4. Read the 8 contacts three times, 10 ms apart: the *early sample*. All three must agree, otherwise the
   sample is "unstable" and the trigger is not evaluated.

Rule: **0xFF = no panel** (0.13.4). Any other stable value = a panel is present.

Self-arming, so that a wrong guess about this unit can never force safe mode:

* NVS namespace `safemode`, key `panel_seen` (u8). Read early with every error tolerated (missing
  partition, corrupt NVS, missing key → "not armed"). The early path never erases or writes NVS.
* The trigger fires only if **armed** (`panel_seen` exists and is not 0xFF) **and** the early sample is a
  stable 0xFF.
* Arming happens on a normal boot at the moment the boot is *confirmed* (30 s healthy): if this boot's early
  sample was stable and not 0xFF, write it to `panel_seen` (only when it differs from the stored value).
  A unit whose attached panel reads 0xFF, or whose contacts do not read correctly this early, therefore never
  arms and the trigger never fires; the finger hold, the boot-loop counter and the link request remain.
* Also at confirmation time take a *late sample* with the same method (the vendor's conditions: LDO 4 long on).
* `control.INFO` gains optional keys, additive: `"panel"`: `{"early": uint|null, "late": uint|null,
  "seen": uint|null, "armed": bool}` (`null` = not sampled, unstable or unreadable). The same four values are
  printed in the start-up log and again at confirmation. This is how the first flash tells us what the
  owner's panel reads without anything being taken apart.
* `SET dbg.safemode_panel {"forget": true}` erases `panel_seen` (disarms). Normal boots only.

Safe-mode reason text for this trigger and all on-screen copy come from
`design/components/keyboard/safe-mode-screen.md` (owned by the fonts lane, not this one); this lane keeps the
existing screen and changes no pixels in safe mode.

## Emulator

* Panel model: the ST7701 stays blank (and reports it) unless it has seen a reset pulse on GPIO27 since
  power-on *or since the last chip reset of any kind*, before its init table. A test proves m80fw draws
  after a power cycle, after `esp_restart`, after a panic reset and after a watchdog reset.
* Touch model: after every reset pulse on GPIO22 the FT5x06 answers at once but reports nothing (report and
  identification registers 0x00) until `ready_ms` after the release -- 1.6 s since hw-fix2, the unit's 1589-1609 ms
  (`kb.set_touch_ready()`; None = never); at power-on it starts by itself (RSTN pulled up on the board,
  `kb.set_touch_power_on(False)` models a controller held in reset until GPIO22 drives it), as if powered 1.59 s
  before the app starts. Not modelled: the unit's controller did not report a finger that was already on the glass
  at power-up (its start-up calibration takes it into the baseline, inferred) -- the guide and prove.sh ask for the
  finger just after plug-in.
* USB model (hw-fix1, corrected by hw-fix2; docs/contracts/safemode "USB in safe mode"): CPU and core resets keep the
  USB peripherals running and the host's view; the host enumerates the USB-Serial-JTAG only after it has seen the
  line without a pull-up. The USJ pad going off (`CONF0` `usb_pad_enable` 0) stops its replies but does **not** take
  the pull-up off: no disconnect, as on the unit; an RTC-domain reset is one; a failed enumeration is retried every
  2 s. ROM download mode needs a core reset (strap latch) or the flashing tool's reset (`kb.esptool_reset()`).
* LCD ID: the emulator answers the ST7701 ID read with `FF 77 01`; the unit reads `FF FF FF` (0.1.1, every start) and
  works. Left as it is (note only): the firmware only logs the ID, nothing depends on it, and changing the model would
  change no behaviour a test checks; a lane that makes the ID matter changes the model then and says why.
* Pogo model: contact reads are only valid while LDO 4 is on and GPIO45's pull-down is enabled; otherwise the
  model returns a deliberately wrong value (document which) so tests prove the order. Default attached panel
  = the "dark" id from §10.2; `set_panel` supports dark, snowMonster, none (0xFF) and an arbitrary raw value.
  The stock-firmware tests (March build and 0.13.4) must keep passing unchanged: if the stricter models
  break them, the strictness is wrong, not the vendor firmware.
* LEDC model reports the configured frequency so B4 is asserted.

## Acceptance tests

Host (ASan/UBSan): the arming/trigger decision table — not armed + 0xFF → no trigger; armed + 0xFF → trigger;
armed + other → none; unstable → none; NVS error → none; arming writes only on confirmation, only for a stable
non-0xFF early sample, only when changed; `forget`.

Emulator: B1–B6 each asserted; first boot with a panel → normal start, armed after confirmation, INFO shows
early = late = seen; next boot with the panel removed → safe mode with the panel reason, also with the touch
controller absent; a unit that boots with no panel from the start (never armed) → normal start every time;
panel swapped to the other id → normal start and `seen` updated; finger hold still triggers and still
respects its time budget including the touch reset; display off/on under both `dbg.panel_sleep` settings
(with DCS sleep the wake path re-inits correctly); every existing suite green; runs stay deterministic.

## Lane and ownership

One lane, **hw-align**: `firmware/components/board/**`, `firmware/components/safemode/**` except the screen
drawing code, `firmware/components/power/**` (B5 only), `firmware/main/**`, `firmware/sdkconfig.defaults*`,
`emu/periph/**`, `emu/harness.py`, `emu/soc.py`, `tests/test_m80fw_hwalign*.py`, the existing tests it must
update for the new panel rule, `docs/contracts/safemode/README.md` (trigger 3 wording only),
`docs/protocol/**` for the INFO keys, and `re/FINDINGS.md` only to correct statements this work disproves.
Not in scope: Rust, the desktop UI, `firmware/components/ui/**`, fonts, the safe-mode screen's look.
