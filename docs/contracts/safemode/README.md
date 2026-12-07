# Contract: safe mode (flash fail-safe)

**Goal:** a firmware build of ours can never leave the keyboard unable to reach the chip's ROM download
mode. Gate: this feature is merged and tested before any m80fw image is written to real hardware.

> **Amended on 2026-11-15 (design hand-off: design-system 12d5a34 and e26eb6d, approved by the owner).** The design
> now specifies everything this contract's screens show (`design/components/keyboard/safe-mode-screen.md`,
> `hold-cue.md`, `flash-mode-screen.md`; `design/screens/keyboard/system.md`, `boot.md`). What it confirms as built:
> the USB line's place and style (16, 48, up to 448 x 20, `type.text-s`, `fixed.muted`), every cause's title and three
> lines exactly as `safemode_copy.c` has them (the home hold's row included), line 3 "Flash mode gets the keyboard
> ready for the flashing tool." for every cause, and Flash mode = the flash mode screen in place (no restart). What
> changes (built by the follow-up lane `polish-fw`): **(1)** an off time
> of 100 s or more on the USB line reads `>99` ("back on the cable after >99 s off, …"), not `1... s off` ("Safe mode
> behaviour"); **(2)** the home hold gets its cue, design request SM-D1 answered (trigger 5, last bullet); **(3)** the
> restart look before flash mode reads "RESTARTING IN FLASH MODE" (`boot.md`; "Normal-boot obligations"); **(4)** the
> start-up screen's long-wait line reads "FOR SAFE MODE: PLUG IN, THEN HOLD THE SCREEN" (the wording rule of trigger 4,
> "plug in, then hold"); **(5)** the copy table has no row for "requested with the flash flag": that state always shows
> the flash mode screen, and `sm_screen_copy()`'s "Asked for flash mode" / "Ready for the flashing tool. Unplug and
> replug to leave." is never drawn (checked in `safemode_ui.c`: `s_flash_screen = res->flash`, never cleared, and
> `build_screen()` then always builds the flash mode screen), so it goes. Edits: trigger 5, "Safe mode behaviour",
> "Normal-boot obligations", "Acceptance tests", "Requests to other contracts (hw-fix2)".

## Background (verified on the real unit, `re/FINDINGS.md` §9)

* ROM download mode is reached through the chip's USB-Serial-JTAG device (`303a:1001`): the flashing tool's
  reset sequence works whenever that device is on the bus.
* In normal operation the stock firmware presents only its TinyUSB CDC device ("Espressif Device"); the
  USB-Serial-JTAG device is gone. Our `hw` profile does the same when it routes the connector to USB-OTG.
  A firmware that hangs after that switch cannot be reached by the flashing tool.
* Secure boot and flash encryption are off; the bootloader and partition table on the unit equal the
  vendor-published ones. **m80fw flashes only the app partition** (`factory`, 0x10000, max 0x500000) and never
  touches the bootloader or partition table.

## Rule

The safe-mode decision is the first thing `app_main` does. Nothing that can hang or crash for
hardware reasons, and nothing that gives up the USB-Serial-JTAG device, runs before it.

## Triggers, evaluated in this order

1. **Boot loop** — `consecutive_unconfirmed_boots >= 3`. A boot is *confirmed* after 30 s of healthy running
   (UI task and link task both alive). The counter lives in RTC no-init memory with a magic + CRC (so it
   survives panic/watchdog/software resets and is treated as 0 after power loss or corruption). A restart the
   firmware itself requested (REBOOT, settings) does not count.
2. **Request** — a flag in the same RTC record set by `control.REBOOT {"mode": "safe"}` or by the UI.
3. **M-Panel removed at start-up** — self-arming, as specified in `docs/contracts/hw-align/README.md`
   ("M-Panel trigger"), which replaces the earlier rule: LDO channel 4 at 3.3 V, GPIO45 with its pull-down, a
   settling time, then the 8 contacts read 3 times 10 ms apart (all equal = a stable sample); rule of the vendor's
   0.13.4 build: **0xFF = no panel**. The trigger fires only on an *armed* unit — an earlier confirmed boot stored
   the stable non-0xFF value it read (NVS `safemode/panel_seen`, read early without ever writing NVS) — that now
   reads a stable 0xFF. A unit whose panel reads 0xFF, or reads nothing sensible this early, never arms, so the
   trigger can never force safe mode by a wrong guess about the contacts. GPIO register access only, no drivers;
   a failure to power the contacts means "not evaluated".
4. **Finger held on the screen at start-up** — checked only if 1–3 did not trigger, on every boot whatever the
   reset reason (a finger held through a restart works too; a "Start normally" boot skips it with the others):
   bring up I2C0 (20 ms transaction timeout), pulse the FT5x06's reset (GPIO22 low 10 ms), then read it every
   20 ms:
   * **wait for its first valid report**, at most **600 ms** after the reset's release. A report is valid when
     the controller's identification registers (0xA3 chip, 0xA6 firmware, 0xA8 vendor) are set — before it
     scans, an FT5x06 reads 0x00 everywhere — or when it reports a touch. (On the unit, first flash: it answered
     on I2C 10 ms after the reset but reported "no touch" with a finger on the screen: the old single read at
     ~20 ms could never see a finger. FT5x06-family datasheets give ~200–300 ms from reset to the first reported
     point; Linux's edt-ft5x06 waits 300 ms. The unit's figure is in the boot line and dbg.safemode below.)
   * then the **finger window: 1000 ms** from that first report (from the 600 ms bound if none came);
   * a finger first seen in the window must stay down for **1.5 s** from that sample: safe mode, cause
     `finger_held`. Lifted earlier: `released`, a normal start. No finger: `no_finger` (no valid report ever:
     `not_ready`), a normal start.
   * No I2C answer at all within 100 ms of the release: `no_controller`, a normal start (about 0.12 s). Any
     I2C/touch failure means "not triggered"; the controller failing while the finger is down: `lost`.
   Time it adds to a start: 10 ms + first report + 1000 ms with no finger (about 1.33 s with a controller that
   starts in 300 ms; at most 1.65 s); with a held finger 10 ms + first report + 1.5 s; never more than 3.19 s
   (hard cap, slow bus included). The boot line carries the timing after its closing parenthesis —
   `; touch first report 302 ms, finger -, id 55/10/79` (ms after the reset's release; ids: chip 0xA3, firmware
   0xA6, vendor 0xA8; the whole line within the 180 bytes the link's log capture keeps) — and
   `GET dbg.safemode` the same facts: `touch_ready_ms`, `touch_finger_ms` (ms after the reset's release, null =
   never), `touch_window_ms`, `touch_id` ([chip, firmware, vendor] or null) next to `touch` and `touch_ms`.
   Safe mode entered this way keeps the controller running (no second reset for the screen): the finger still
   on the glass must not reach a button.

   **Amended (hw-fix2, 0.1.2), after 0.1.1 on the unit.** The controller there (ids 64/31/11) gave its first valid
   report **~1.6 s** after the reset's release in all three boots logged (`first report 1609 ms`, power-on and
   software resets alike: the last read of the 600 ms + 1000 ms sequence), and a finger held from before plug-in
   was not reported then either. FocalTech controllers calibrate at start-up; a finger resting on the glass while
   they do is likely taken into the baseline and never reported. So:
   * **after a power-on the controller is not reset**: it has been starting since the plug went in (the unit
     reaches `app_main` ~1.59 s after power-on), RSTN is only driven high, and the same reads run at once —
     normally ready on the first read, so the window starts at once and a normal power-on start is ~0.6 s shorter
     (about 1.0 s for the check). Every other reset kind keeps the sequence above, reset first. Hard bound: a
     controller not ready without a reset follows the same 600 ms + 1000 ms rule, so the check is never longer
     than before (at most 1.65 s without a finger, 3.19 s in all); no answer within 100 ms is `no_controller`.
     The boot line says `, not reset` (or `; touch not reset` after `no_controller`) and `GET dbg.safemode` has
     `"touch_reset"`.
   * **What it detects, honestly:** a finger put on the screen just after plugging in (and kept there ~1.5 s), not
     one resting on the glass before power — that one may be part of the controller's baseline. Wording for
     people (the guide, the docs): "plug in, then put a finger on the screen and keep it there until SAFE MODE
     appears", never "hold a finger on the screen while plugging in". After a software restart the reset sequence
     gives a finger only the window's last ~10 ms on this unit (ready at ~1.6 s, the window ends at 1.6 s): there
     the home hold (trigger 5) is the way.
   * **No second reset by the driver:** the normal start-up's touch driver no longer resets a controller this
     check left running (`safemode_touch_running()`: a valid report, not lost); a reset there made the unit's
     controller blind again for ~1.6 s, ~1.3 s into Home, and would take a finger put down then into its baseline.
     After `no_controller`, `not_ready`, `lost` or `timeout` the driver resets it as before.
   * **The raw reads for the next hardware run:** one line after the boot line, `touch trace, ms after reset:
     <ms> <TD_STATUS> <chip><fw><vendor>, ..., <ms> nack, ...; <n> reads, <k> no answer` (`ms, not reset:` after a
     power-on), every read whose outcome changed — the first 12 changes, at most 6 per line (continued as `touch
     trace, more:`) — and `GET dbg.safemode` `"touch_trace"`: `[[ms, answered, TD_STATUS, chip, firmware, vendor],
     ...]`, `"touch_reads"`, `"touch_nacks"`.

5. **Finger held on the home screen** (hw-fix2, 0.1.2; the owner's choice "Add hold-on-Home"). Not a start-up
   check: during a normal start, a finger held **still** on Home for **3 s**, put down within **10 s** of Home
   first appearing, restarts into safe mode with cause **`home_hold`** (screen: "A finger was held on the home
   screen", "Start normally restarts; a finger left on the screen is ignored."; `SAFE MODE (held on Home)`). Any
   reset kind. Rules (`sm_home_hold_step()`, host-tested; fed by `components/safemode/safemode_home.c` from every
   read of LVGL's pointer input, after the power layer's wake handling, changing nothing LVGL gets):
   * only on Home: the pager's settled page is Home, rendering not paused, no ambient clock, no burn-in refresh
     pass; leaving Home ends the press (`left_home`). While the display is asleep or dimmed a press wakes it and
     is reported "released" until lifted (power contract): never a hold.
   * still: never more than **8 px** from where it went down, in x and in y (LVGL starts a swipe at its 10 px
     scroll limit: a hold that fires was never a swipe); further is `moved` until lifted.
   * a press put down after the window never counts (`late`); one put down inside it counts to its end. A finger
     already down when Home appears counts from then.
   * nothing else happens: Home has no long-press action, the dock acts on release; the firmware stops the press
     (`lv_indev_wait_release()`) and restarts through `safemode_restart(SAFEMODE_RESTART_HOME_HOLD)`, the
     `REBOOT {"mode": "safe"}` path (USB released first). Shorter holds, taps and swipes are exactly as before.
   * no loop: after **Start normally out of a `home_hold` safe mode** (record flag `LIFT_FIRST`, same power cycle
     only, one boot), a press counts only after a finger has been **seen on Home and lifted** — "no finger" alone
     proves nothing (a controller still starting, or one that took the resting hand into its baseline, reports
     none), so the first press of that boot never counts.
   * logged: `home hold: armed for 10 s on Home (hold 3000 ms, 8 px)[; after Start normally out of a home hold: a
     finger must be lifted first]`, `home hold: a finger held <ms> ms on Home (down <ms> ms after Home appeared,
     moved <px> px): restarting into safe mode`, `home hold: window over, no hold (<n> presses, longest <ms> ms,
     last <why>)`; the safe-mode boot's line `-> home_hold`; `GET dbg.safemode` `"lift_first"` and `"home_hold"`:
     `hooked`, `state` (`waiting` `armed` `holding` `fired` `over`), `lift_first`, `lifted`, `home_ms`, `presses`,
     `longest_ms`, `moved_px`, `last` (`none` `released` `moved` `left_home` `not_lifted` `late`), `hold_ms`,
     `window_ms`.
   * no new visuals in this version (no hint, no progress); design request SM-D1 below.
   * *Amended on 2026-11-15 (design hand-off, SM-D1 answered; built by `polish-fw`):* **the hold cue**
     (`design/components/keyboard/hold-cue.md`; `design/screens/keyboard/home.md`). While a press is being counted
     (`sm_home_hold_t.state` holding) and has been down for `UI_MOTION_HOLD_CUE_MS` (1000, token `motion.hold-cue`),
     an overlay shows at the top of the screen: the toast's body at 16, 16, 448 x 56 (`radius.control`, opaque
     `color.surface-2`, 1 px rim `color.line`), the text "Keep holding to restart in safe mode" at 32, 24 in
     `type.text-m` `color.text`, and an 8-segment bar 416 x 6 at 32, 56 (`bar.md`: lit `color.accent`, track
     `color.track`; solid when the theme's bar style is solid). It appears in one frame with 1 segment lit, then one
     more every 250 ms (k segments at 1000 + (k − 1) × 250 ms after the finger went down; all 8 at 2750 ms); at 3 s the
     restart look "RESTARTING IN SAFE MODE" replaces the screen as today. It is removed in one frame the moment the
     press stops counting (lifted, moved more than 8 px, Home left: Home is as it was). It never takes a touch, never
     shows while the press is not counted (outside the window, a full-screen page over Home, the corner panel open, a
     refresh pass, dimmed / ambient / off, the first press after Start normally out of a home hold), has no countdown
     number and no second line, and nothing else on Home mentions the hold. Its words are the one exception to the
     safe-mode screen's rule that nothing says how to enter safe mode (they show only to a person already holding).

The order matters: the panel check must work with a dead touch controller, and the touch check is the
convenient path when everything is healthy.

## Safe mode behaviour

* USB: do **not** route the connector to USB-OTG and do not start TinyUSB; the USB-Serial-JTAG device is on the
  connector and enumerated by the host (see "USB in safe mode": after a boot whose link port had the connector this
  takes a deliberate re-attach). Console/log output goes to it.
* No SD card, no link, no plugins, no NVS writes, no sleep logic. Watchdogs stay on and are fed by a trivial
  loop.
* Display is best-effort and optional: try the normal panel bring-up with every failure tolerated. If it
  works, show one screen: the reason ("3 failed starts", "M-Panel removed", "finger held", "requested",
  "held on Home"), the
  firmware version, one muted USB line (whether a host has
  the console and what the boot did to put it there; its "off" time, in tenths of a second, has at most four
  characters, and from 0.2.0 a longer one is cut with "..." to four: `1... s off`), and two buttons — **Start
  normally** and **Flash mode**. If
  the display or touch does not work, safe mode is still fully functional over USB.
  *Amended on 2026-11-15 (design hand-off, `safe-mode-screen.md` "The USB line"; built by `polish-fw`):* an off time
  that rounds to 100.0 s or more (more than 999 tenths) reads **`>99`**: "USB console: back on the cable after >99 s
  off, host connected" (or "…, no host yet"); 99.9 s and less keep one decimal ("1.0", "12.5"). The three USB line
  forms, their place (16, 48, up to 448 x 20, `type.text-s`, `fixed.muted`) and the repaint in place when a host takes
  the console up are the design's as built. The titles and three lines per cause are the design's table, equal to
  `safemode_copy.c` (boot loop, M-Panel removed, finger at start-up, home hold, requested, unknown); line 3 is "Flash
  mode gets the keyboard ready for the flashing tool." for every cause. There is no "requested with the flash flag"
  row: that start shows the flash-mode screen, never this one.
* **Flash mode** = show the flash-mode screen (below) and **stay** (no restart). *Amended (hw-fix2, 0.1.2):* it
  changes the screen only. 0.1.1 also took the USB-Serial-JTAG "off the bus" for 1 s (pad off) and waited for a
  host to reset it; on the unit the pad going off is no disconnect ("USB in safe mode" below), so no reset came and
  layer (b) restarted 3 s later into SAFE MODE. If no host has the console yet, the boot's own layer (b) watch goes
  on, and its full reset now comes back to the flash-mode screen (`ESCALATED` carries the flash flag whenever that
  screen is up, whatever the cause). With the console up:
  the flashing tool's own USB-JTAG reset (DTR/RTS) then reaches the ROM downloader, as with the vendor's "Enter
  Flash Mode". (Until hw-fix1 it set the force-download-boot flag and restarted; on the unit that booted m80fw
  again — see "ROM download mode".) Also reachable without the screen: the flashing tool's own reset works
  whenever the USB-Serial-JTAG is enumerated.
* **Start normally** clears the trigger for this boot only (panel-removed and finger-held are re-evaluated
  next boot) and continues the normal start-up; it resets the boot-loop counter to 1, not 0, so a firmware
  that keeps crashing returns to safe mode after two more failures.
* Safe mode never times out into a normal start.

## Normal-boot obligations

* Task watchdog (UI + link tasks, panic on timeout), interrupt watchdog and the RTC watchdog are enabled in
  the `hw` profile so a hang becomes a reset that the counter sees.
* `control.REBOOT` supports `"mode": "safe"` and `"mode": "bootloader"`: both set the RTC record, release the USB
  connector and restart; `"bootloader"` is **flash mode**: safe mode (cause "requested" with the flash flag: no
  triggers evaluated, the USB-Serial-JTAG on the connector, no TinyUSB) showing the flash-mode screen
  (`design/components/keyboard/flash-mode-screen.md`: "FLASH MODE", "Ready to install firmware", and the button
  "Leave flash mode" -- a normal restart -- only when touch works; never dims). It waits until the flashing tool
  resets the chip over the USB-Serial-JTAG, the button, or a power cycle (a normal start). Single entry:
  `void safemode_restart(safemode_restart_t mode)` (noreturn) with `SAFEMODE_RESTART_BOOTLOADER`, callable from the
  link task's timer (REBOOT) and the LVGL task (Settings' "Enter flash mode"). Nothing writes the force-download
  flag.
  *Amended on 2026-11-15 (design hand-off, `boot.md` "Flash mode requested"; built by `polish-fw`):* before a
  `SAFEMODE_RESTART_BOOTLOADER` restart the start-up screen's restart look reads **"RESTARTING IN FLASH MODE"** (all
  segments unlit, no waiting segment, the stage line only; reference `boot-restart-flash`), for Settings' Enter flash
  mode and for REBOOT `{"mode": "bootloader"}` (the app's "Restart in flash mode") alike; "RESTARTING" (normal) and
  "RESTARTING IN SAFE MODE" (safe, and the home hold) stay. The flash-mode screen follows the restart, as now. The
  start-up screen's long-wait second line reads **"FOR SAFE MODE: PLUG IN, THEN HOLD THE SCREEN"** (`boot.md` "Long
  wait"; `BOOT_LONG_HINT`), the wording rule of trigger 4.
* `control.INFO` gains `"boot_count"` (consecutive unconfirmed boots) and `"reset_reason"` (text).
* Flash geometry: 8 MB flash (the real unit), partition table byte-identical to the vendor table
  (`third_party/vendor_rom/partition-table.bin`); the build fails if the app exceeds the `factory` slot.

## USB in safe mode (hw-fix1, after the first flash)

**What the unit did (image flash-1):** after `reboot --mode safe` the screen showed SAFE MODE but the Mac saw no
device at all; after a plain `reboot` no USB-Serial-JTAG console ever appeared; `reboot --mode bootloader` booted
m80fw again. At power-on the console is always there.

**Why (from IDF v5.5.1 and the P4 ROM):**

| | after power-on | after `esp_restart()` from a boot whose link port ran | source |
|---|---|---|---|
| reset | chip | **CPU only**: `LP_AON_CLKRST.HPCPU_RESET_CTRL0` hpcore0/1_sw_reset, cause SW_CPU_RESET 0x0C; `esp_system_reset_modules_on_exit()` resets UARTs, timers, MSPI, crypto — no USB | `esp_system/port/soc/esp32p4/system_internal.c`, `hal/esp32p4/cpu_utility_ll.h` |
| `LP_SYS.USB_CTRL` (FSLS PHY mux) | 0 (USJ on PHY 0, the connector) | 3: USB_OTG11 on the connector (LP domain) | `usb_serial_jtag_ll.h` |
| USB_OTG11 clocks (`HP_SYS_CLKRST.SOC_CLK_CTRL1` bit 15, `LP_AON_CLKRST.HP_USB_CLKRST_CTRL0` bit 4) | gated by IDF's start-up | **on**: IDF gates them only after power-on/core resets (`esp_perip_clk_init()`, `RESET_REASON_CPU_SW` not in its list); `HP_SYS_CLKRST` is reset only by a chip reset | `esp_system/port/soc/esp32p4/clk.c` |
| USB_OTG11 core (DWC2 DCTL.SftDiscon, USB_WRAP pad logic) | in reset, not connected | **still connected**, its D+ pull-up on, its address and endpoints intact (its reset is `LP_AON_CLKRST.HP_USB_CLKRST_CTRL1` bit 3, LP domain; the ROM's own USB "persist" code relies on the core surviving) | `usb_wrap_ll.h`, ROM `chip_usb_dw_*` |
| USB-Serial-JTAG | pads on, enumerated by the host during the ROM | pads off (m80fw cleared them), still its old state; not reset by CPU/core resets (the flashing tool resets the chip through it and keeps talking) | `usb_serial_jtag_ll.h` |

flash-1's hand-back (`mux back + USJ pad on`, three register writes) moved the pull-up from the OTG core to the USJ
without the line ever going low. USB 2.0 needs only 2.5 µs of SE0 (TDDIS), but here there was none: the host saw no
disconnect, kept the port enabled for the CDC device it knew (m80d could open the old port for ~50 s, every request
timed out), never reset or enumerated the USJ, then dropped the dead device. **Certainty:** the CPU-only reset, the
LP-domain mux, the clock gating rule and the USJ surviving are read from the IDF/ROM sources (high); "no visible
disconnect" is the explanation that fits every observation (the old CDC port persisting ~2 s after a normal `reboot`
until the new boot's TinyUSB reset the core; ~50 s after `reboot --mode safe`) but is not measured (medium);
whether the USJ's own state after the OTG phase also needs a reset is unknown (that is what layer (b) covers).

**Layer (a), the re-attach** (`components/safemode/safemode_usb.c`) — the vendor 0.13.4 "Enter Flash Mode" sequence,
the one proven on this board (its `tinyusb_driver_uninstall()` → `dcd_disconnect()` → `usb_del_phy()`, then
`startMode=jtag` on the next boot, read from the image), with a deliberate gap:
1. *release*, first thing in every boot whose connector is not in its power-on state, and before every deliberate
   restart: if USB_OTG11 is clocked — `GAHBCFG.GlblIntrMsk=0`; `USB_WRAP.OTG_CONF` pad_pull_override=1, dp/dm
   pull-ups 0, pull-downs 1; `DCTL |= SftDiscon`; 1 ms; pad_pull_override=0; its bus and 48 MHz clocks off. Then
   USJ `CONF0.usb_pad_enable=0` and `LP_SYS.USB_CTRL` = sw_hw_usb_phy_sel 1, sw_usb_phy_sel 0 (USJ → PHY 0). Nothing
   pulls D+ up: the host sees the link port leave.
2. *gap* **1000 ms** (a host learns of a hub-port change at its next poll — a high-speed hub's status endpoint is
   typically read every 256 ms; the keyboard's USB goes through such a hub — and debounces a new connection for
   ≥ 100 ms; 1 s covers a missed poll, the debounce and the old device being dropped). It runs while the finger
   window does: no extra time on a normal start; one second on the way into safe mode.
3. *attach*: USJ APB and 48 MHz PHY clocks on, its memory on, the mux again, `INT_CLR` bus-reset/SOF, `CONF0` to its
   power-on configuration (internal PHY, no pull/pin/vref override, pads on): the host sees a new device.
4. *watch*: `USB_SERIAL_JTAG.INT_RAW.usb_bus_reset_int_raw` — the host has reset (is enumerating) the console. (SOFs
   alone prove nothing: an enabled hub port sends them to whatever is on the line.)
A plain `reboot` gets the same, so its start-up log reaches a console before the link port takes the connector again.
The connector's state at start-up is logged (`USB at start-up: <found> (USB_CTRL …, USJ CONF0 …, OTG11 on|off, DCTL …,
OTG_CONF …) -> <action>`; found = `power_on` | `link_port` | `handed_back` | `released` | `usj_off`) and reported in
`GET dbg.safemode` `"usb"`: `found`, `usb_ctrl`, `usj_conf0`, `otg_clock`, `otg_dctl`, `otg_conf`, `acted`, `gap_ms`,
`host_ms` (first bus reset after the attach, ms; null = none), `layer` (`-`, `a`, `b`).

**Layer (b), the fallback that does not depend on (a) being right:** if safe mode was entered from a reset that
leaves the USB as it was (software, panic, watchdog CPU/core resets), this boot re-attached the console and no host
has reset it within **3 s**, safe mode takes the console off the bus for 1 s and restarts **once** through the RTC
watchdog's full reset (stage action RESET_RTC, cause 0x10 SYS_RWDT, which also resets the RTC domain: the PHY mux, the
USB clock and reset controls; the USB peripherals start as at power-on). The decision travels in the RTC record
(flag `ESCALATED` + its reason, failed-start count and flash flag; not counted as a failed start). Against this
contract's guarantees: the decision stays first (the next boot decides from the record before anything else); it
cannot loop (escalation needs a CPU/core-reset boot, the next boot's cause is 0x10, and an escalated record never
escalates again); NVS is not involved. If the RTC record does not survive that reset, a boot with cause 0x10 and no
valid record enters safe mode as "requested" anyway — a lost record cannot become a normal start that crashes into
another escalation. The only other source of cause 0x10 is the 2nd-stage bootloader's 9 s RTC watchdog, a hang
before m80fw starts, for which safe mode is the right answer too.

**The way that never depends on either:** the finger hold at plug-in is decided on a power-on boot, where no earlier
firmware has touched the USB.

**Amended (hw-fix2, 0.1.2), from 0.1.1 on the unit** (`~/m80-update-0.1.1`, read-only):
* **The USJ's pad is not its pull-up.** The safe-mode screen's Flash mode button (USJ `CONF0.usb_pad_enable=0` for
  1 s, the mux left on PHY 0) was no disconnect: the Mac kept the console listed throughout, never reset it, and the
  console vanished only at layer (b)'s RTC reset 4-6 s later (back 0.68 s after it). So `usb_pad_enable=0` stops the
  USJ answering but leaves D+ pulled up; what takes it off the connector is the mux (the normal start-up's switch to
  the link port) or a chip reset. Step 1 above therefore works through the link port's `SftDiscon` gap (~1 ms of
  SE0, enough for a hub's 2.5 µs TDDIS), after which the USJ, pad off, pulls up at once: the host's first
  enumeration fails and a later retry, after the attach, succeeds (`host_ms` 1688 on a normal start; the console 4.1
  s after `reboot --mode safe`). The "gap" is a silent device, not a free line. Proven paths are unchanged
  (`reboot --mode safe` / `bootloader` from a normal run, catch.sh, layer (b)).
* **Flash mode:** screen only (above); the release now happens only before a restart or layer (b).
* **Layer (b) on the way to flash mode lands in flash mode** (the flash flag travels whenever the flash-mode screen
  is up). Its decision line could never be seen (it prints when no host has the console); the next start now says
  `USB: this start follows layer (b): the previous boot attached the console again, no host reset it within 3000
  ms, so it restarted through the RTC watchdog`.
* **Open, for the next hardware run:** after layer (a) the unit's console was enumerated but carried **no line at
  all** (`reboot` and `reboot --mode safe`: 0 lines in 25 s, not even the 10 s "waiting" line), while after layer
  (b)'s RTC reset it carried everything; the flashing tool worked over the layer (a) console (U7.3 `info.sh`). Safe
  mode now prints its start-up lines again 1 s after the host's reset instead of at it (the console driver drops
  what the FIFO cannot take while the host is still enumerating); whether the USJ's IN path needs more than that
  after an OTG phase is not known.
* **The USB line stays within 180 bytes** (the link's log capture): its notes (`after a full reset (layer b)`,
  `stale force-download flag cleared`) go on their own line `USB at start-up, also: ...` when the one line would
  be longer.
* The emulator's USJ and host models follow (`emu/periph/usj.py`, `emu/usbhost.py`: pad = answering, pull-up =
  `DP_PULLUP`/override and the mux; the host retries a failed enumeration every 2 s, five times — fitted to the two
  timings above; an RTC-domain reset is a disconnect).

**ROM download mode:** the P4 ROM (`esp32p4_rev0_rom.elf`, `main()`) picks the boot mode only from the strapping
value latched in `GPIO_STRAP_REG`; it never reads `LP_SYSTEM_REG_FORCE_DOWNLOAD_BOOT` (its only use of it is to clear
it before a core reset on its USB-OTG path), and a CPU reset does not latch the straps again. So the flag + `esp_restart()`
cannot enter the downloader (the unit: it booted m80fw). A core reset might honour it, but leaves it set (the next core
reset — e.g. the flashing tool's own hard reset after flashing — would enter the downloader again) and is unproven;
m80fw does not use it and clears a flag left set by flash-1. The proven route (vendor 0.13.4, and `tools/hw/catch.sh`
on the unit: esptool's USB-JTAG reset 218 ms after the console appeared, chip in the downloader, console still
enumerated) is the USB-Serial-JTAG on the connector plus the flashing tool's own reset — what safe mode provides.

Not done, specified only: a control request that hands the connector to the USB-Serial-JTAG without any restart (stop
TinyUSB, re-attach, the UI keeps running). It needs a protocol value and m80ctl support (host lanes); `bootloader`
already reaches the same state through safe mode, which runs less code.

## Lanes

| lane | scope |
|---|---|
| firmware | new `firmware/components/safemode/` (decision logic portable + host-tested; ESP glue; safe-mode screen), the single early call in `main/`, watchdog + flash-size config, REBOOT/INFO additions |
| emulator | chip reset modelling (software restart, panic and watchdog resets re-enter the image with RTC no-init memory, LP registers and flash preserved; power cycle clears them), a watchdog model sufficient to turn a hung task into a reset, the force-download-boot flag observable at reset, 8 MB flash |
| tools | `tools/hw/` scripts for the human to run: `backup.sh` (read-only dump + verify), `flash-app.sh` (writes only 0x10000, refuses anything else, requires a verified backup file and an explicit `--yes-flash` flag), `restore-stock.sh` (writes a verified full dump back). They are written and unit-tested with a fake esptool; **the tests never execute them against a device.** |

## Acceptance tests (emulator unless noted)

* Decision logic host tests (ASan/UBSan): every trigger, the order, counter/CRC corruption, bounded waits.
* Three injected crashes before confirmation → safe mode on the 4th boot; a confirmed boot resets the count;
  crash injection at each start-up stage (before display, during SD mount, after USB switch) via a debug
  hook compiled only into a test build.
* Hung task → watchdog reset → counted.
* Panel removed at start-up → safe mode even when the touch controller is absent/NACKs and when the display
  bring-up fails.
* Finger held → safe mode; a tap shorter than 1.5 s → normal boot; touch controller absent → normal boot
  within the time budget. Against a controller model that reports nothing until 1.6 s after its reset (the unit)
  and starts by itself at power-on: finger down at plug-in, finger arriving in the window, lifted before the hold
  time, no finger, no controller, a controller that never becomes ready, one held in reset until driven (the
  power-on path stays within the old bound), no reset after a power-on (tests/test_m80fw_safemode_touch.py).
* Home hold: 3 s still on Home → safe mode `home_hold`; 2.9 s, a tap, a hold put down 11 s after Home appeared, a
  12 px drag, a hold on another screen or while the display is asleep → nothing (Home's frame unchanged); after
  Start normally out of it a resting finger does not loop, a lifted-then-held one counts
  (tests/test_m80fw_home_hold.py; the rules host-tested in test_sm_home_hold_*). Home's gesture goldens unchanged.
* In safe mode on the `hw` profile after a power-on: the USB PHY routing registers are untouched, the virtual host
  sees the USB-Serial-JTAG device and no CDC device. After `reboot --mode safe`, `--mode bootloader` and a crash
  loop from a boot whose link port had the connector: the host sees the link port leave and the USB-Serial-JTAG
  arrive, and the flashing tool's reset reaches the downloader; "Flash mode" changes the screen only (no restart, no
  disconnect, the flashing tool gets in); layer (b) on the way to flash mode comes back to the flash-mode screen;
  layer (b) runs at most once (tests/test_m80fw_safemode_usb.py, against a host model that encodes the hypothesis
  above).
* "Start normally" proceeds to the home screen; REBOOT `safe`/`bootloader` over the link.
* *Added 2026-11-15 (design hand-off; `polish-fw`):* the USB line's `>99` (host test: 99 949 ms → "99.9", 99 950 ms,
  254 000 ms and `UINT32_MAX` → ">99"); no copy for "requested with the flash flag" (`sm_screen_copy` gives the
  requested row whatever the flag); the hold cue (emulator, `tests/test_m80fw_home_hold.py`: nothing at 0.9 s held; at
  1.0 s the overlay at 16, 16, 448 x 56 with 1 segment lit, k lit at 1000 + (k − 1) × 250 ms, 8 at 2.75 s, the restart
  look at 3 s; lifted at 2 s or moved 12 px → removed in one frame and Home's frame equal to before the press; never
  after the window, while dimmed, with the corner panel open or for the first press after Start normally out of a home
  hold; goldens of the cue in Graphite and Paper, the Graphite one compared part by part with the references
  `home-hold-cue` (4 of 8 lit) and `home-hold-cue-widgets` (7 of 8), which exist in Graphite only); the restart look "RESTARTING IN FLASH MODE" before REBOOT `bootloader` and after
  Enter flash mode is confirmed (golden `boot_restart_flash`, against the reference `boot-restart-flash`); the long-wait
  golden `boot_long` retaken with the new line (reference `boot-long`); the safe-mode screen's reference comparison
  extended to the USB line and line 3 (the references now draw both) and to the home hold (`safe-mode-home-hold`).
* The existing suites stay green; emulator runs stay deterministic.
* `tools/hw` scripts: argument/guard tests against a fake `esptool` (refuses offsets other than 0x10000,
  refuses without a backup whose SHA-256 matches a second read, refuses images larger than the slot or with
  a wrong chip id / flash size header).

## Requests to other contracts (hw-fix2)

* **Design, SM-D1** (added at the 0.2.0 integration). Target: `design/screens/keyboard/home.md` (or the
  safe-mode screen's component file). Motivation: trigger 5 above. Request:
  > Should the home screen show a cue while a finger is held on it in the first 10 s after start-up (the home hold
  > that restarts into safe mode after 3 s)? 0.1.2 shows none: no hint, no progress. If yes: what it looks like
  > (e.g. a ring filling over the 3 s around the finger, or a line of text), when it appears (at once, or after
  > ~1 s so that ordinary touches never show it), and the words if any ("Keep holding for safe mode"). It must not
  > hint at the hold outside those 10 s, and the copy rule of the safe-mode screen applies (it never tells the
  > reader how to enter safe mode) unless the design decides otherwise for this cue.

  **Answered (design-system 12d5a34, approved by the owner; recorded 2026-11-15):** yes, a cue —
  `design/components/keyboard/hold-cue.md` ("Keep holding to restart in safe mode", 8-segment bar, from 1 s held, token
  `motion.hold-cue` = `UI_MOTION_HOLD_CUE_MS` 1000, one more segment every 250 ms, the restart look at 3 s, removed the
  moment the hold stops counting); written into trigger 5 above; built by `polish-fw`. The design also took the
  safe-mode screen's spec up to 0.2.0 (the USB line, every cause's copy with this one's row, the new line 3).
* **Tools lane** (`tools/hw/**`, `tests/tools_hw/**`, `docs/FIRST-FLASH.md`): the new reason `home_hold` (screen
  text `held on Home`, `SAFE MODE (held on Home)`; `tools/hw/hw_bootlog.py` `SAFE_TEXT_ID`, `hw_report.py`'s reasons);
  the `touch trace` lines and the boot line's `, not reset` / `; touch not reset`; `USB at start-up, also:`; the
  layer (b) explanation line; a proof step for the home hold (plug in, wait for Home, hold a finger still on the
  clock for 3 s: SAFE MODE "held on Home"; Start normally with the hand left on the glass: Home stays); the finger
  hold's wording (trigger 4 above).
