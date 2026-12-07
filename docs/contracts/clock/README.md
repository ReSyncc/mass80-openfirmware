# Contract: the clock and keyboard-wide settings (`clock`)

> Written by the clock contract author (2026-11-14). Nothing here is built. Every point marked **Decided by the
> author, to be confirmed** is listed again in "Decisions".
>
> **Reviewed on 2026-11-14**: the six open points are decided ("Decisions on review"):
> 12/24-hour time is keyboard-wide (the home contract is amended), the time-unknown look is `--:--` everywhere,
> keyboard-wide keys are settings-device's named exception (amended there), the "All computers" values stay with each
> computer's service (a known gap), 30 minutes is the maintainer's default for `power.unlinked_off_s`, and the lanes
> follow hw-fix1 and `flashmode-fw` into 0.3.0.
>
> **Amended on 2026-11-15 (design hand-off: design-system 12d5a34, approved by the owner).** The design requests C-D1
> to C-D5 are answered and closed here with the decided values and strings ("Requests to other contracts", Design):
> **C-D1** the main Settings page stays five rows — Keyboard takes About's slot (y 368) and **About moves under
> Keyboard as its last row** (path Settings → Keyboard → About → Restart / Enter flash mode), built by clock-fw with a
> one-line exception in settings-device's file; the Keyboard page's rows and their texts are the proposal, confirmed,
> with the colours of the values; **C-D2** the Screen off page is a list of five **Choice** rows (a new list-row kind:
> the `check` glyph on the row in force) with a caption, "APPLIES WHILE NO COMPUTER IS CONNECTED." or "NOW <value>, SET
> FROM A COMPUTER." — the row kind needs a seam addition that this amendment does not make (an interface change; the
> interim switch rows stand until the maintainer decides, "Settings (C11)"); **C-D3** time unknown is "--:--" in
> `color.muted` (`image.muted` on an image), with "TIME NOT SET" in place of the large layout's date and the chip
> alone on the compact date line, and "--:--" in the ambient clock's own colour and block; **C-D4** the clock glyph
> set has the hyphen (`design/tokens/core.json` `"clock": "U+002D,U+0030-003A"`, the font budget in
> `design/foundations/type.md`; pre-commit P6's design half has landed); **C-D5** the app's controls: the pill "This
> keyboard", the Appearance Clock row's note, the "Without a computer" panel on Display & Sleep, the Device page's
> CLOCK fact (`design/patterns/scope.md`, `design/screens/desktop/{appearance,display-sleep,device}.md`; reference
> `display-sleep-unlinked`). Edits: the header note here, "Decisions" C11 and C14, "Home and the ambient clock",
> "Settings (C11)", "Lanes and ownership", "Acceptance tests", "Hardware checklist" H-5, "Requests to other
> contracts" (Design), "Open points". No interface, field, key, value range or fixture changes.

The owner's request (2026-11-14, verbatim): "Also do we not have any storage on the device? I feel like we should have
global settings, settings for the keyboard that are stored ON the keyboard that work across computers, this means we
also need a settings page on the screen. We need to store the time too, its great using the computer to set the time
when needed / drifted every once in a while but the keyboard should not lose time when it restarts."

**Decided by the owner**: after a real power loss (unplugged) the clock shows dashes until a computer sets it ("Show
dashes until synced"); the keyboard never shows a saved, stale time.

This directory is normative for interfaces. Feature id **`clock`**. Device channel: **none** of its own; additions to
control channel 0 only (an INFO key, two settings keys, two CHANGED keys: `channel.md`). Service ↔ UI: no new method
(`ipc.md`). Fixtures, golden frames and the reference model: `fixtures/` (`fixtures/README.md`). Lands in the feature
wave after 0.2.0, so the image that carries it is **0.3.0** (`docs/ARCHITECTURE.md` "Firmware versions").

This contract owns:
1. **Time that survives restarts** (clock-fw): the clock record in RTC memory, its restore at start-up, the clock's
   state (`none` / `synced` / `kept`), what a TIME_SET does to it, the INFO key `clock`, `dbg.clock_keep`.
2. **The rule for keyboard-wide and per-computer settings**, and the keyboard-wide settings that were missing:
   `clock.h12` (12- or 24-hour time; clock-fw), the time zone (kept with the time; clock-fw) and
   `power.unlinked_off_s` (the screen's timer while no computer is linked; clock-power-fw).
3. **The Settings page's Keyboard row and its sub-pages** (rows contributed through the settings-device registry).
4. **The service's re-sync policy** and its acknowledgement of the keyboard-wide keys (clock-host, in the built
   `time` feature).

Not in this contract: setting the clock by hand on the keyboard and editing the time zone there (recommendation in
"Open points"); the desktop app's controls for the keyboard-wide settings (design request C-D5; until then `m80ctl
settings get|set`); moving the scoped "All computers" values onto the keyboard ("Known gap").

## Decisions

**Decided by the author, to be confirmed:**

| # | decision | where |
|---|---|---|
| C1 | The time lives in **RTC memory** (LP SRAM, `RTC_NOINIT_ATTR`): two 120-byte slots, each a wall-clock **anchor** (Unix µs) paired with the **LP timer** count taken at the same moment, plus the time zone and the last sync's facts; magic, version and CRC-32 as the safe-mode record. A restart restores anchor + (LP count now − anchor count) × slow-clock period. | "Where the time lives" |
| C2 | ESP-IDF's own RTC-backed time (`CONFIG_LIBC_TIME_SYSCALL_USE_RTC_HRT`) is **not** used; `gettimeofday()` stays on the high-resolution timer (`CONFIG_LIBC_TIME_SYSCALL_USE_HRT`, as `firmware/sdkconfig.defaults` sets it). | "Why not ESP-IDF's RTC time" |
| C3 | The anchor is rewritten **every second** (and at every TIME_SET and right after a restore), so only the last second plus the reset itself is measured with the inaccurate slow clock. | "Anchors" |
| C4 | Nothing about the time is written to **flash**: not the time (the owner's "dashes" decision leaves it no use) and not the time zone (it only means something with a known time, and every TIME_SET carries it). The two keyboard-wide preferences are in NVS. | "What flash holds" |
| C5 | A restore is refused, and the clock shows dashes, after a power-on, brownout or power-glitch reset, without a valid slot, when the LP count went back, or when the gap is over **1 hour**. | "Restore" |
| C6 | Brownout (0x0F) and power glitch (0x13) count as power loss. | "Restore" |
| C7 | Times before **2026-01-01T00:00:00Z** are never kept: a TIME_SET earlier than that is applied for the running boot as today, and it invalidates the record. | "TIME_SET" |
| C8 | Keyboard-wide settings are a named class with the **keyboard as the source of truth**; any computer's service reads and writes them with control GET/SET; a keyboard change is reported with settings-device CHANGED and acknowledged; no profile section, policy or handshake carries them. | "Keyboard-wide and per-computer settings" |
| C9 | `clock.h12` is keyboard-wide. **Decided by the maintainer** (N1); the home contract's H6 is replaced. | "Keys" |
| C10 | `power.unlinked_off_s`: one value, default **1800 s** (30 min: the maintainer's default, the owner may change it; N5), 0 = never; while no computer is linked the screen dims 60 s before it (half of it below 120 s) and turns off at it; while a computer is linked that computer's policy applies, as today. | "Screen off without a computer" |
| C11 | One new main-page row, **Keyboard** ("SAME ON EVERY COMPUTER"), opens a sub-page with Time, Clock, Time zone (detail rows), 24-hour time (switch) and Screen off (link to a choice page made of switch rows until the design gives a choice list); the time zone is read-only. *Amended 2026-11-15 (design C-D1, C-D2):* Keyboard takes About's place on the main page (five rows, no scroll) and About becomes the Keyboard page's last row; the Screen off page is the design's Choice list once its seam addition is decided. | "On the keyboard: Settings" |
| C12 | The service keeps TIME_SET after every handshake and every hour, and adds a sync at once when the computer's UTC offset or zone rule changes or its wall clock jumps by more than 2 s (checked every 60 s while linked). | "On the computer" |
| C13 | Drift is read from INFO `clock` (`skew_ms` over `span_s` of the last TIME_SET that followed at least 60 s of keeping time alone); no new method. | `channel.md` |
| C14 | While the time is not known, every time the keyboard draws reads `--:--` (Home's large and compact clock, the ambient clock); the clock glyph set gains the hyphen. **Decided by the owner, confirmed** (N2); the look is design requests C-D3 and C-D4, *answered 2026-11-15*: `--:--` in muted, "TIME NOT SET" in place of the large layout's date. | "Home and the ambient clock" |

## What survives which reset

### Sources

Read locally — ESP-IDF sources copied out of the build container into the main checkout's untracked `build/idf/`
(from the `espressif/idf:v5.5.1` image the firmware builds with; the copy carries no version stamp of its own):
`soc/esp32p4/include/soc/reset_reasons.h` (the reset levels and causes), `esp_rom/esp32p4/include/esp32p4/rom/rtc.h`
(the ROM's names for the causes, the LP_STORE register map), `esp_system/port/soc/esp32p4/clk.c` (slow-clock
selection and calibration; which clocks are re-gated after which cause), `esp_system/port/soc/esp32p4/reset_reason.c`,
`esp_system/port/soc/esp32p4/system_internal.c` (`esp_restart_noos()`), `esp_hw_support/port/esp32p4/rtc_time.c`
(`rtc_time_get()`), `esp_hw_support/port/esp32p4/include/soc/rtc.h`, `esp_hw_support/port/esp32p4/Kconfig.rtc`,
`soc/esp32p4/include/soc/clk_tree_defs.h`, `soc/esp32p4/register/soc/{reg_base.h,lp_timer_reg.h,lp_timer_struct.h}`,
`esp_hw_support/include/esp_rtc_time.h`, `esp_hw_support/include/esp_private/esp_clk.h`. Repo: the generated
`firmware/build-hw/sdkconfig` and the vendor's `ref/build_og/sdkconfig` (`CONFIG_RTC_CLK_SRC_INT_RC=y`,
`CONFIG_RTC_CLK_CAL_CYCLES=1024`; m80fw `CONFIG_ESP_TIME_FUNCS_USE_ESP_TIMER=y` only, the vendor both RTC and esp_timer),
`firmware/sdkconfig.defaults`, `re/FINDINGS.md` §9 (40 MHz crystal) and §10 (the vendor's NVS keys
`time_date/{hide_time,time_fmt,…}`, `other_cfg/screen_off_*`), `docs/contracts/safemode/README.md` on `main` and on the
branch `flash-2` (hw-fix1, 0.1.1: "USB in safe mode", layer (b)), `firmware/components/safemode/`,
`emu/soc.py` (`chip_reset`), `emu/periph/timers.py`.

**Not read locally** (upstream paths in ESP-IDF v5.5.1, cited from memory): the newlib time port
`components/newlib/…/esp_time_impl.c` (boot time in `RTC_BOOT_TIME_LOW/HIGH_REG` with the RTC timer configured);
`components/esp_hw_support/esp_clk.c` (`esp_rtc_get_time_us()`, `esp_clk_slowclk_cal_get()`); `components/hal/
lp_timer_hal.c`; `components/esp_system/panic.c` (the panic path into `esp_restart_noos()`); the 2nd-stage bootloader
(`components/bootloader_support/…`, whether it touches the LP timer or LP SRAM: assumed not, it only reloads
`.rtc.data`, as `emu/soc.py` models); esptool's flasher stub for the P4 (assumed to run in HP memory); the ESP32-P4
Technical Reference Manual, "Reset and Clock" and "RTC Timer"; Espressif's "System Time" guide (RC slow-clock
stability).

### The board

* **Crystal**: 40 MHz main crystal (`re/FINDINGS.md` §9). Its tolerance on this board is **unknown**.
* **Slow clock**: the internal **RC_SLOW, about 136 kHz** (`clk_tree_defs.h`), selected by both m80fw and the vendor
  build; ESP-IDF calibrates it against the crystal at every start-up (`select_rtc_slow_clk()`, 1024 cycles, period
  stored in `LP_STORE1`, `RTC_CLK_CAL_FRACT` 19 fractional bits). Whether a 32.768 kHz crystal is fitted to the P4's
  XTAL_32K pins is **unknown** (no finding mentions one, neither firmware uses one); this contract does not use it.
* **No clock battery** was found: unplugging removes all power from the screen module (to be confirmed by the
  existing first-flash question "Does unplugging power the screen module off completely?", `reset reason: poweron`).

### Today

`CONFIG_LIBC_TIME_SYSCALL_USE_HRT` (`firmware/sdkconfig.defaults`: "time comes from the host via TIME_SET; no RTC
dependence, deterministic in emu/"): the wall clock is the high-resolution timer (SYSTIMER, from the crystal) plus a
boot time kept in RAM, so every reset loses it. `appstate_time_valid()` is set by TIME_SET only; Home draws no time,
the ambient clock draws `--:--`, the profile store records activations as 0 until it is set, and FAT timestamps need it.

### The reset table

Certainty: **observed** on the unit, **read** in source, **inferred** from source, **unknown**.

| reset | cause (ROM name) | `esp_reset_reason()` | m80fw paths that end in it | LP SRAM: the record | LP timer: the gap's measure | the clock afterwards |
|---|---|---|---|---|---|---|
| power-on | 0x01 POWERON_RESET | `poweron` | unplugging; leaving flash mode the way its screen says (unplug) | not trusted (random contents; CRC) | starts again at 0 (inferred) | **none**: dashes (owner) |
| software CPU reset | 0x0C SW_CPU_RESET | `sw` | `safemode_restart()` (REBOOT normal / safe / bootloader, Settings Restart and Restart in safe mode, Enter flash mode); safe mode's Start normally and Leave flash mode; any `esp_restart()` | kept: **observed** (flash-1: after `reboot --mode safe` the unit showed SAFE MODE, so the record's request flag survived; `flash-2` safemode README) | keeps counting: **inferred** (a CPU reset resets the HP CPU only: `reset_reasons.h`; `esp_restart_noos()` resets the CPUs, `system_internal.c`, read) | **kept** |
| panic, task / interrupt watchdog | 0x0C, with IDF's hint | `panic`, `task_wdt`, `int_wdt` | `abort()`, a hung UI or link task (task watchdog panics), interrupts off too long | kept: inferred (the same reset; the safe-mode boot counter relies on it) | inferred | **kept** |
| MWDT core reset | 0x07 HP_SYS_HP_WDT_RESET | `wdt` | a panic that hangs (interrupt watchdog's second stage) | kept: inferred ("Core Reset: the whole digital system except RTC sub-system", `reset_reasons.h`) | inferred | **kept** |
| RWDT core reset | 0x09 HP_SYS_LP_WDT_RESET | `wdt` | m80fw's 20 s RTC watchdog backstop (`WDT_STAGE_ACTION_RESET_SYSTEM`, `safemode_esp.c`); stage 0 of the 1 s watchdog `esp_restart_noos()` arms if a restart hangs | kept: inferred | inferred | **kept** |
| RWDT system reset | 0x10 CHIP_LP_WDT_RESET | `wdt` | hw-fix1 safe mode's layer (b) escalation (`WDT_STAGE_ACTION_RESET_RTC`); the 2nd-stage bootloader's 9 s watchdog; stage 1 of `esp_restart_noos()`'s watchdog | **unknown**. IDF: "System Reset: … including RTC sub-system" (`reset_reasons.h`); the ROM calls it a chip reset (`rom/rtc.h`); `clk.c` says LP *peripheral* registers are reset from system reset up, but "lp_aon_clkrst, lp_system registers get reset only if chip reset"; the safe-mode contract plans for the record being lost | **unknown**. The LP timer is in the LP-AON block (`DR_REG_LP_TIMER_BASE` = LPAON + 0x2000, `reg_base.h`), which by `clk.c` only a chip reset resets; its `UPDATE` register has an undocumented R/W bit `MAIN_TIMER_SYS_RST` (default 0, `lp_timer_reg.h` "need_des"), whose name says "reset the timer on a system reset" | **kept** if both survive and the checks pass, otherwise **none** (the CRC or the counter check catches it). Hardware check H-2 |
| USB-Serial-JTAG reset | 0x16 / 0x17 CHIP_USB_JTAG / CHIP_USB_UART | `usb` | the flashing tool's reset into the downloader and after writing; opening the console on some hosts (first-flash "restarts while recording") | kept: inferred (IDF treats it as a core reset: `clk.c` lists it with the HP resets, not with the LP ones) | inferred | **kept**; after a **reflash** only if the new image's record has the same address, magic and version, otherwise **none** |
| brownout, power glitch | 0x0F, 0x13 | `brownout`, `pwr_glitch` | the supply dipped | not trusted, by decision C6 | not trusted | **none** |
| super watchdog | 0x12 | `wdt` | not used by m80fw | as 0x10 | as 0x10 | checked as 0x10 |
| anything else (0x03 core software, 0x05, 0x14, 0x18, 0x1A) | | | not used by m80fw | checked | checked | **kept** if the checks pass |

**Safe mode and flash mode.** Entering safe mode is a 0x0C reset; safe mode runs none of the clock's code
(`safemode_early()` never returns), so the record keeps the last normal boot's anchor and the LP timer goes on counting.
Leaving it (Start normally, Leave flash mode: 0x0C; the flashing tool's reset: 0x17) restores anchor + the whole time
spent in safe or flash mode, measured with the slow clock, within the 1-hour cap. Leaving flash mode by unplugging, as
its screen tells the person to, is a power loss: dashes.

**How sure.** The record surviving a software restart is observed on the unit; everything else in the top half of the
table is inferred from IDF's own reset taxonomy and the LP-domain layout; 0x10 is unknown in both columns. None of it
is proven in the emulator either (it models these resets, not the silicon). The design does not depend on any inferred
row being right: a reset that loses the record fails the CRC, a reset that restarts the LP timer fails the counter
check, and both end in dashes, never in a wrong time — except the one blind spot below.

**The blind spot.** A reset that restarts the LP timer *and* keeps the record would pass the counter check if the new
count were already past the anchor's. An anchor exists only after a TIME_SET, at the earliest a few seconds after the
counter last started, while the restore reads the counter in the first second or two after a reset; so the check fails
in practice. A pathological case (an anchor written within ~1 s of the counter starting) would restore a time early by
at most that second.

### Accuracy

* **Running**: the high-resolution timer, from the 40 MHz crystal. A typical crystal of ±10–20 ppm is 1–2 s a day,
  ±40 ppm 3.5 s a day; this board's is **unknown** (H-1 measures it from INFO `clock`).
* **Across a reset**: only the gap (the anchor's age, ≤ 1 s, plus the reset and start-up time to the restore, about
  1–3 s) is measured with RC_SLOW, calibrated at the start of the boot that restores. Its drift between calibrations is
  not given in anything read locally (Espressif's guide calls it temperature dependent, not read locally); even 2 % of
  4 s is 80 ms. A stay in safe or flash mode is measured the same way: 1 % of an hour is 36 s, hence the 1-hour cap
  (C5; H-3 measures the real figure).
* **With a computer attached** the service syncs at least hourly (C12), so the shown time stays within the crystal's
  error over an hour (72 ms at ±20 ppm) plus the link's latency; without one, the error grows at the crystal's rate.

### Why not ESP-IDF's RTC time

`CONFIG_LIBC_TIME_SYSCALL_USE_RTC_HRT` (the vendor's setting) would keep the boot time in `LP_STORE2/3` and add the
RTC count (not read locally). It is not used because: (1) it has no validity: after a power-on the time starts again at
1970, and after a restart nothing says whether a computer ever set it, so the "dashes" rule could not be kept; (2) the
offset between the two timers is fixed at start-up, so at the next reset the clock jumps by the slow clock's error
over the **whole** uptime since then (days: minutes off), unless something calls the private
`esp_sync_timekeeping_timers()`; (3) the time zone is not kept; (4) the emulator models no RTC-backed time, and
`sdkconfig.defaults` chose the high-resolution timer for determinism. An explicit record is smaller, testable on the
host, and states its own validity.

## Where the time lives

### The record (C1)

`RTC_NOINIT_ATTR clock_record_t clock_rtc[2];` in the clock component, next to (not inside) the safe-mode record
`safemode_rtc`; neither component touches the other's memory. Byte layout, little-endian, 120 bytes per slot
(`fixtures/record_layout.json`, with sealed examples):

| off | size | field | meaning |
|---|---|---|---|
| 0 | 4 | `magic` | `0x4B43384D` ("M8CK"; the safe-mode record is "M8SM") |
| 4 | 2 | `version` | 1; any other value is an invalid slot |
| 6 | 2 | `flags` | bit 0 `HAS_SKEW`: `skew_ms` and `span_s` are meaningful; other bits 0 |
| 8 | 4 | `seq` | +1 at every write; of two valid slots the newer wins: `(int32_t)(a.seq - b.seq) > 0` (equal: slot 0) |
| 12 | 4 | `reserved` | 0 |
| 16 | 8 | `anchor_unix_us` | the wall clock (Unix µs, UTC) at the anchor |
| 24 | 8 | `anchor_lp` | the LP timer count (`rtc_time_get()`, 48 bits) taken at the same moment |
| 32 | 8 | `set_ms` | the time the last TIME_SET set (Unix ms) |
| 40 | 8 | `skew_ms` | signed: the keyboard's clock minus that time, just before it (`HAS_SKEW`) |
| 48 | 4 | `span_s` | how long the keyboard had kept time alone before it, in seconds (`HAS_SKEW`) |
| 52 | 64 | `tz` | the TZ rule in effect as applied (the POSIX rule, or `LOC±h:mm` from `tz_min`), NUL-terminated, NUL-padded |
| 116 | 4 | `crc` | CRC-32 (IEEE 802.3, zlib's `crc32()`, the safe-mode record's `sm_crc32`) of bytes 0–115 |

A slot is **valid** when the magic, version and CRC match, `tz` has a NUL within its 64 bytes, and `anchor_unix_us` is
not before the floor (C7). 240 bytes of the 32 KB LP SRAM.

### Anchors (C3)

Written (into the slot that does not hold the newest valid record, `seq` = newest + 1, CRC last; one lock serialises
every writer) **every 1000 ms** by an `esp_timer` while the state is not `none`, at every TIME_SET, and right after a
restore; never while the time is before the floor; never in safe mode (its code does not run). A reset in the middle of
a write leaves the other slot, at most one second older, which restores just as exactly (its own anchor, its own
count). `anchor_unix_us` and `anchor_lp` are read back to back (`gettimeofday()`, `rtc_time_get()`); `set_ms`,
`skew_ms`, `span_s` and `tz` are carried from slot to slot unchanged until the next TIME_SET.

### Restore (C5, C6)

At start-up, `M80_INIT(clock_restore, M80_PHASE_SETTINGS, 50, …)` — before the profile's boot activation (900) and the
UI, so nothing that reads the time runs before it. In order, the first rule that applies decides (`fixtures/restore_cases.json`,
every case with its slot bytes):

| # | condition | outcome (`why`) |
|---|---|---|
| 1 | the ROM reset cause is 0x01, 0x0F or 0x13 | none (`power_loss`); the slots are not read |
| 2 | no valid slot | none (`no_record`) |
| 3 | of the valid slots the newest has `anchor_lp` greater than the LP count now | none (`counter_reset`) |
| 4 | Δ = count now − `anchor_lp` is above 2^40, or gap = floor(Δ × cal / 2^19) µs is above 3600 s | none (`gap_too_long`) |
| 5 | otherwise | **kept**: the wall clock = `anchor_unix_us` + gap; `TZ` = `tz` (`setenv`, `tzset`); `appstate_set_time_valid()`; an anchor is written at once |

`cal` is this boot's slow-clock period (`esp_clk_slowclk_cal_get()`, µs with 19 fractional bits); the product is formed
as `((lo × cal) >> 19) + ((hi × cal) << 13)` with `lo`/`hi` the low and high 32 bits of Δ, which is exact and cannot
overflow for Δ ≤ 2^40 (93 days at 136 kHz). A `none` outcome writes nothing until the next TIME_SET. The boot log says
which: `clock: kept (reset <reset_reason>, gap <ms> ms)` or `clock: not kept (reset <reset_reason>: <why>)`.

The clock component also checks `LP_TIMER_UPDATE_REG.MAIN_TIMER_SYS_RST` at start-up and leaves it 0 (its reset
value); `dbg.clock_keep` reports it (`lp_sys_rst`).

### States

| state | when | `appstate_time_valid()` | Home and the ambient clock | Settings "Clock" row |
|---|---|---|---|---|
| `none` | not known since the last power loss: no TIME_SET since, or a restore refused it | false | `--:--` (C14), no date | `NOT SET` |
| `synced` | a computer's TIME_SET in this boot | true | the time | `SYNCED <time of that TIME_SET>` |
| `kept` | restored at start-up from the record, no TIME_SET yet in this boot | true | the time | `KEPT SINCE RESTART` |

`appstate_time_valid()` now means "the clock is known" (a TIME_SET in this boot, or kept across a restart). Every
consumer benefits without a change: Home and the ambient clock show the time from the first frame after start-up, the
profile store stamps the handshake activation with the kept time instead of 0 (profiles "Device storage"), and files
written before the computer's first TIME_SET get correct FAT timestamps in the kept zone.

### TIME_SET (C7, C13)

TIME_SET keeps its payload, its answer `{}` and everything `svc_control.c` does today. Right after it has applied the
time and zone, it calls `clock_on_time_set()` (pre-commit P3 below), which (`fixtures/time_set_cases.json`):
* if the time set is before the floor (2026-01-01T00:00:00Z, `1767225600000` ms): invalidates both slots and stops
  anchoring; the state is `synced` for this boot (as today), and a restart shows dashes;
* otherwise: when the clock was known just before it (`before_valid`), the previous TIME_SET was not before the floor,
  and the keyboard had kept time alone for at least 60 s since it (`span` = (the clock just before − `set_ms`) / 1000,
  rounded down; `set_ms` is carried across restarts), records `skew_ms` = (the clock just before − the time set) in ms
  and `span_s`, and sets `HAS_SKEW`; a shorter span leaves the previous `skew_ms` / `span_s` as they were (two syncs
  seconds apart do not erase a day's measurement), and a sync after one before the floor records none; then it sets
  `set_ms` and `tz`, the state `synced`, and writes an anchor at once.

### What flash holds (C4)

Two preferences, no time: NVS `clock`/`h12` (u8, `clock.h12`) and `power`/`unl_off_s` (u32, `power.unlinked_off_s`),
each written only when it changes. A saved time would have no use under the owner's decision: it would never be shown;
as a lower bound for TIME_SET it adds nothing a computer could not override, and the fixed floor already rejects a
computer whose clock is unset; file timestamps from it would be wrong; the profile store's "record 0, stamp later" rule
already covers activations before the clock is known; and writing it periodically would wear the flash. The time zone
is not saved either: after a power loss the time is unknown until a TIME_SET, and every TIME_SET brings the zone (always
`tz_min`, and `tz` when the computer has a POSIX rule).

## Keyboard-wide and per-computer settings

### The rule (C8)

* **K1 — per computer.** A setting that says how the keyboard should behave with one computer, or describes that
  computer. That computer's service is its source of truth; it reaches the keyboard in the computer's profile (the
  sections `theme`, `home`, `deck`, `stats`, `plugins`) or over a channel at each handshake (the power policy, with
  `brightness`: POLICY_SET); the keyboard caches what it was last given and keeps using it after the link goes, until
  another computer's profile or policy replaces it. A scoped setting's "All computers" value is per computer in this
  sense too: each computer's service keeps its own copy ("Global is per service install", theme contract), the
  keyboard does not.
* **K2 — keyboard-wide.** A setting that must be the same with every computer, with none, and with a computer that has
  no MASS80 service. It lives on the keyboard (NVS; the clock in the RTC record), and **the keyboard is its source of
  truth**. It is changed on the keyboard's Settings page or by any computer's service with control SET (IPC
  `settings.set`), read with control GET (`settings.get`); a change made on the keyboard while a computer is attached
  is reported with settings-device CHANGED (the same slots, retries and outcomes), which the service only acknowledges;
  no profile section, no policy and no handshake carries it, so linking a computer never changes it.
* **K3 — precedence.** Where a keyboard-wide setting and a per-computer one govern the same behaviour, the per-computer
  one applies while that computer's link is live (`appstate_linked()`) and the keyboard-wide one otherwise. The one
  case in this contract: the screen's timers (the linked computer's policy; `power.unlinked_off_s` while unlinked).
  Nothing overrides `clock.h12` or the time zone (decided, N1).

Where every existing setting falls:

| setting | class | stored | note |
|---|---|---|---|
| theme, wallpaper | K1 | profile section `theme` | plus the keyboard's own neutral-profile theme in NVS for no computer (theme contract) |
| brightness | K1 when the active policy slot has one (gaps1 "Row 6"), else the keyboard's own value | NVS `brightness` (its only store) | a null slot leaves the keyboard's level: the keyboard-wide fallback already exists |
| sleep policy, screen protection | K1 | NVS blob, the last POLICY_SET | applies unlinked too today; this contract adds `power.unlinked_off_s` for that case |
| Home layout, Quick Actions, Stats layout, plugins on/off and settings | K1 | profile sections | |
| plugin packages | keyboard (installed once, for every computer) | SD card | profiles "Plugins and profiles" |
| the time and the time zone | K2, set only by a computer (TIME_SET) | RTC record | this contract |
| 12- or 24-hour time | K2 (decided, N1) | NVS `clock/h12` | this contract; `home.cbor`'s `h12` (home H6) is no longer written and is ignored when read (home amendment of 2026-11-14) |
| screen off without a computer | K2 | NVS `power/unl_off_s` | this contract |

The holes this contract closes, one line each: **12/24-hour time** cannot be set without a computer's service and
changes with the computer; **the time zone** is lost at every restart; **the screen's timers with no computer** are the
last computer's policy, and a computer without the service never sends USER_STATE, so with the default policy the
screen dims after 2 minutes and goes off after 5 while the person types. No other hole: brightness and the neutral
theme already have keyboard values, and every other setting needs a computer to mean anything. (The vendor firmware
kept the same two kinds of preference on the keyboard: `time_date/time_fmt` and `other_cfg/screen_off_idx`, re/FINDINGS
§10.)

### Known gap

The scoped "All computers" values (theme, wallpaper, the power policy with brightness) are stored by each computer's
service ("Global is per service install", theme contract), not on the keyboard, so a second computer does not see the
first one's "All computers" theme. This contract leaves that as it is (moving them would rework the scope model of
theme, imaging and power); to be revisited with the owner, who may have meant these by "global settings".

### Keys

| key | type, range | default | stored | changed by | keyboard → computer | computer → keyboard | a profile may override |
|---|---|---|---|---|---|---|---|
| `clock.h12` | bool | false (24-hour) | NVS `clock`/`h12` | both: Settings → Keyboard → 24-hour time; `settings.set` | CHANGED `{"key": "clock.h12", "value": bool}` while attached; acknowledged by the time feature (`{"ok": true}`), ERR 4 from an older service (kept, nothing shown) | control SET: stored and applied at once (Home and the ambient clock repaint their time box once) | no (decided, N1) |
| the time zone | text ≤ 63 bytes, a POSIX TZ rule as applied | none | RTC record | the computer only (TIME_SET) | — (read with `dbg.time`, shown on the Keyboard page) | TIME_SET `tz` / `tz_min` | no |
| `power.unlinked_off_s` | uint: 0 (never) or 60–86400, a multiple of 60 | 1800 (the maintainer's default; the owner may change it) | NVS `power`/`unl_off_s` | both: Settings → Keyboard → Screen off; `settings.set` | CHANGED `{"key": "power.unlinked_off_s", "value": uint}`; acknowledged by the time feature | control SET: stored, used at the next power tick | the linked computer's policy applies instead while linked (K3) |

A SET with an ill-typed or out-of-range value is ERR 2 naming the key (`clock_set_h12_err`,
`clock_set_unlinked_off_err`) and changes nothing. A change on the keyboard with no computer attached is stored and
never reported later (settings-device "Keys"); a change by SET while a keyboard report of the same key is pending
applies at once (the report's answer is DROPPED or OK and changes nothing).

## On the keyboard

### Home and the ambient clock

* Both format the time with `clock_format_hm(…, clock_h12())` (seam below): `09:41` or `9:41`; no AM or PM (the clock
  glyph set has digits and the colon only). The ambient clock today hard-codes `%H:%M` (`protect_ui.c`): clock-power-fw
  changes it; Home is home-fw's (request R-H1).
* **Time unknown (decided, C14):** wherever a time is drawn it reads `--:--` while `clock_state()` is `none` — Home's
  large and compact time box (no date then) and the ambient clock — in the clock's own type role, the clock glyph set
  having gained the hyphen (pre-commit P6). Today the firmware draws nothing on Home in that state
  (`screen_home.c`: an empty label, the date "Time not set") and the ambient clock draws `--:--` in `type.num-l`;
  clock-fw changes Home's time-unknown branch (and nothing else of Home), clock-power-fw moves the ambient clock to its
  clock face. The finished look (spacing, colour) is design request C-D3; until it answers, the time box's usual
  colour and alignment.
* *Amended on 2026-11-15 (design C-D3 answered: `design/components/keyboard/clock.md`, `ambient-clock.md`,
  `design/screens/keyboard/home.md` "States"; references `home-time-unknown`, `home-time-unknown-image`,
  `ambient-unknown`):* "--:--" is a placeholder, so it is drawn in **`color.muted`** (on an image `image.muted`), in the
  time box of the layout, centred like a time, in its type role (`type.clock-l` large, `type.clock-s` compact), the same
  in the 12- and the 24-hour form ("--:--" measures 245 px at `type.clock-l`, 142 px at `type.clock-s` in Geist; 210
  and 122 in Alexandria). **Large layout: "TIME NOT SET"** in place of the date (y 288, h 20, centred, `type.mono-s`
  uppercase, tracking 1, `color.muted`; on an image `image.text-2`) — not "no date" as written above. **Compact
  layout:** the chip alone, centred, on the date line (y 100). The chip, the widgets and the page indicator show as
  usual. The ambient clock: "--:--" in `fixed.ambient-clock`, `type.clock-s`, in the same 208 x 78 block and movement,
  changing to the time when a computer sets it. When a TIME_SET arrives the time box and the date line repaint once (a
  minute change plus a date change). The home contract is amended to match; clock-fw draws the design's line.

### Settings (C11)

Rows through the settings-device registry (`SD_ROW`); the page ids `SD_PAGE_KEYBOARD` and `SD_PAGE_SCREEN_OFF` and
`sd_rows_fill()` are the seam amendment P4 below. Every string is the author's proposal (C-D1, C-D2): ASCII, so within
`type.text-m` (Latin-1) and `type.mono-s` (ASCII plus: the middle dot and the em dash are in it).

| page | row (id) | kind | order | contributed by | shown / does | report key |
|---|---|---|---|---|---|---|
| main | Keyboard (`keyboard`), glyph `kbd`, hue green, caption `SAME ON EVERY COMPUTER` | link → Keyboard sub-page | 450 | clock-fw | its build_subpage is `sd_rows_fill(body, SD_PAGE_KEYBOARD)` | — |
| keyboard | Time (`clock_time`) | detail | 100 | clock-fw | `10:41 · THU 12 NOV`; 12-hour `9:41 AM · THU 12 NOV`; state `none`: `—` | — |
| keyboard | Clock (`clock_state`) | detail | 110 | clock-fw | `SYNCED 10:12` (the TIME_SET's local time, `9:12 AM` in 12-hour; `SYNCED 12 NOV` when not today) / `KEPT SINCE RESTART` / `NOT SET` | — |
| keyboard | Time zone (`clock_tz`) | detail | 120 | clock-fw | `MST · UTC-07:00`, `UTC+05:30`, `UTC`; `—` while `none` | — |
| keyboard | 24-hour time (`clock_h12`), glyph `clock`, hue teal | switch | 200 | clock-fw | on = 24-hour (`clock.h12` false) | `clock.h12` |
| keyboard | Screen off (`power_unlinked`), glyph `moon`, hue purple, caption `WITHOUT A COMPUTER` | link → Screen off sub-page | 300 | clock-power-fw | value `30 MIN`, `1 HOUR`, `NEVER`, … (`fixtures/unlinked_cases.json` `text`) | — |
| screen_off | After 5 minutes, 15 minutes, 30 minutes, After 1 hour, Never (`power_unlinked_300`, `_900`, `_1800`, `_3600`, `_0`) | switch | 100–500 | clock-power-fw | the switch of the value in force is on; turning one on picks it (the others turn off); turning the one that is on off does nothing; none is on when a computer set another value | `power.unlinked_off_s` |

* The texts come from the reference model (`fixtures/rows_text.json`, `unlinked_cases.json`): time from `localtime_r()`;
  the zone's offset as `localtime_r()` and `gmtime_r()` differ (as `svc_control.c` computes it); its name `tzname[isdst]`
  shown only when it is 3–6 ASCII letters and not `LOC` or `UTC`; offset 0 is `UTC`.
* Positions: on the Keyboard page the three details at y 48, 80, 112, the switch at 144, Screen off at 216 (ends 288);
  the Screen off page's five rows end at 408. The main page had five rows that fill it: with Keyboard it has six and
  scrolls by the existing overflow rule ("a page whose rows do not fit scrolls vertically") until the design places the
  row (C-D1).
* No computer: every row works; the Clock row says what the clock is; the time zone row shows the zone the last
  computer gave, or `—`.
* `dbg.settings` `rows` lists the new ids; `{"open": "keyboard"}` and `{"open": "power_unlinked"}` open the sub-pages.
* The rows are polled (`UI_REFRESH_MS`); the Time row changes once a minute (a 32 px row, 448 x 32 = 14,336 px).

*Amended on 2026-11-15 (design C-D1 and C-D2 answered: `design/screens/keyboard/settings.md` "Settings (main)",
"Keyboard (sub-page)", "Screen off (sub-page)", "About (sub-page)"; `design/components/keyboard/list-row.md` kind
Choice; references `settings`, `settings-keyboard`, `settings-keyboard-unset`, `settings-screen-off`,
`settings-screen-off-custom`, `boot-restart-flash`).* The strings above are decided, not proposals. What the design
adds or changes:

* **Main page: five rows, no scroll.** Brightness, Sleep now, Keep awake, Theme and Keyboard (y 368, in the slot About
  had; order 450 as above). Keyboard has no value. The sentence above about six rows and the overflow rule no longer
  applies.
* **About moves under Keyboard**, as the Keyboard page's last row: About (`about`, glyph `about`, hue blue, value
  `m80fw <version>`, chevron) at y 288 to 360, after Screen off. It is settings-device's existing row with `.page =
  SD_PAGE_KEYBOARD` and `.order = 900` (was `SD_PAGE_MAIN`, 900): **clock-fw** makes this one change in
  `firmware/components/settings_device/sd_rows_own.c` (its exception, "Lanes and ownership"); the About page, its rows
  and its two confirmations are unchanged, and About's back control returns to the Keyboard page. The path is
  Settings → Keyboard → About → Restart / Enter flash mode. After Enter flash mode is confirmed the restart look reads
  "RESTARTING IN FLASH MODE" (`docs/contracts/safemode/`, built by `polish-fw`; not clock-fw's). The Keyboard page then
  ends at y 360, with room for one more 72 px row.
* **Keyboard page values:** a known detail value in `color.text`; "—" and "NOT SET" in `color.muted`. The three details
  take no touches. With no computer the chip reads "NO COMPUTER" (reference `settings-keyboard-unset`: "—", "NOT SET",
  "—", 24-hour off, Screen off "NEVER").
* **Screen off page: Choice rows** (`list-row.md` "Choice"): five rows of 72 px at y 48, 120, 192, 264, 336 titled
  "After 5 minutes", "After 15 minutes", "After 30 minutes", "After 1 hour", "Never" — no icon tile, the title at x 0
  (screen x 16), y 24; the row in force shows the 20 px `check` glyph at the right (right edge 448, y 26) in
  `color.accent`, the others nothing; the title never changes colour; the whole row (448 x 71) is the target with the
  raise pressed look; a tap picks on release and moves the check (two 20 x 20 boxes repaint); a tap on the row in force
  does nothing. Exactly one row is checked, or none for a value a computer set that is not one of the five (the
  `choice_on` of `fixtures/unlinked_cases.json`: the checked row, null for none). Under the list, at y 424 (h 20), a
  caption in `type.mono-s`, uppercase, tracking 1, `color.muted`: **"APPLIES WHILE NO COMPUTER IS CONNECTED."** when a
  row is checked, **"NOW <text>, SET FROM A COMPUTER."** when none is (`<text>` = the value's `text` in
  `unlinked_cases.json`: "NOW 10 MIN, SET FROM A COMPUTER."). The caption is drawn by clock-power-fw's `build_subpage`
  under the rows it fills. **The row kind is a seam addition** (settings-device's `sd_row_kind_t` has no Choice kind):
  proposed as `SD_ROW_CHOICE` appended to `sd_row_kind_t` (existing kinds keep their values, as `SD_ROW_DETAIL` was),
  using the existing fields — `level` returns 1 for the row in force and 0 otherwise, `on_level(ctx, 1, true)` is
  called when it is picked — drawn by settings-device's page code. It is an interface change, so it is **not made by
  this amendment**: the maintainer decides it (and who commits it, as a pre-commit before clock-power-fw branches, or
  as clock-power-fw's exception in `sd_rows.h` / `sd_page.c`); until then the interim switch rows above stand and the
  caption is drawn the same way.
* Strings, all ASCII within the glyph sets: the Keyboard row's "Keyboard" / "SAME ON EVERY COMPUTER"; the header backs
  "KEYBOARD", "SCREEN OFF", "ABOUT"; the five choice titles; the two captions.

### Screen off without a computer (C10, clock-power-fw)

While `appstate_linked()` is false and `power.unlinked_off_s` = T, the power state machine's inactivity rule (rule 7 of
`power_sm.h`) uses `dim_after` = T − min(60, T / 2) and `off_after` = T instead of the policy's `dim_after_s` /
`off_after_s`; T = 0 turns both off (no timer dims or turns the screen off). Everything else is unchanged: touch, the
overrides, USB suspend, the static watchdog (AMBIENT after `static_limit_s`), `always_on_clock`, `dim_level`, the
monotonic rule and the reasons (`timer`; `host_lost` as today after a lost host). The timers run from the last
activity, as always, so a link that drops applies the unlinked values from the last activity at the next tick, and a
link that comes up applies the policy the same way. While linked nothing changes, also when the service sends no
USER_STATE (its policy is that computer's to set). `fixtures/unlinked_cases.json`: every accepted value → text, the
choice that is on, and the two timers; refused values.

### Diagnostics and test hooks

`dbg.clock_keep` (control GET/SET, owned by clock-fw):
* GET → `{"state": text, "why": "kept" | "power_loss" | "no_record" | "counter_reset" | "gap_too_long" | "not_kept",
  "gap_ms": uint | null, "slot": 0 | 1 | null, "slots": [{"valid": bool, "seq": uint, "unix_ms": uint, "lp": uint}, …2],
  "lp_now": uint, "cal": uint, "lp_sys_rst": bool, "writes": uint, "h12": bool}` (`why` is this boot's restore outcome,
  replaced by `not_kept` when a TIME_SET before the floor invalidates the record; `writes`: anchors since start-up;
  `power.unlinked_off_s` is read with its own key).
* SET `{"forget": true}`: invalidates both slots and stops anchoring until the next TIME_SET (a restart then shows
  dashes). Test builds only (`CONFIG_M80_SAFEMODE_DEBUG`, `firmware/build.sh test`): `{"reset": "cpu" | "core" |
  "rtc"}` restarts the chip 200 ms later through `safemode_restart(SAFEMODE_RESTART_NORMAL)` (0x0C, not counted as a
  failed start), `LP_SYS.SYS_SW_RST` (0x03) or a 10 ms RTC watchdog with `WDT_STAGE_ACTION_RESET_RTC` (0x10, as the
  hw-fix1 escalation does) — for hardware check H-2. The last two count as failed starts for safe mode, as any reset the
  firmware did not announce does: at most two in a row, then let the keyboard run 30 s (it confirms the boot).

## On the computer (clock-host)

The built `time` feature (`host/crates/m80d/src/features/time/`) keeps everything it does (R1, R2) and adds R3 and the
acknowledgers:

| # | rule |
|---|---|
| R1 | TIME_SET after every handshake (built; also covers a device that restarted behind a surviving connection: a new `boot_id` means a new handshake). |
| R2 | TIME_SET every `[time] sync_interval_secs` (default 3600) while linked (built). |
| R3 | Every 60 s while linked, the feature observes the computer's wall clock, a monotonic clock, `tz_min` and the zone rule `timesync::current()` would send; it sends TIME_SET at once when the offset or the rule differs from the last one sent (`zone`: DST on a computer that sends only `tz_min`, travel, a changed system zone), or when the wall clock moved by more than 2000 ms more or less than the monotonic clock since the previous observation (`jump`: an NTP step, a manual change, a wake from sleep). The decision is a pure function; `fixtures/resync_cases.json`. |
| R4 | The keyboard-wide keys `clock.h12` and `power.unlinked_off_s` get a `DeviceSettingHandler` each (registered in the time feature's `start` through `settings_device::device_settings(h)`), whose `apply` checks nothing, stores nothing and returns Ok: the keyboard owns the value (K2), the report log and the `settings_device` notification then read `ok`, and the activity history says what changed instead of "Not applied". |

No other service change: drift is in INFO `clock`, which `status` already passes through (`ipc.md`); the desktop reads
and changes the keyboard-wide keys with `settings.get` / `settings.set` (built). R3 needs no new configuration (fixed
60 s and 2000 ms, *decided by the author*).

## Seams

Stubs and pre-commits are committed by the maintainer before the lanes branch (`docs/contracts/README.md` "Seams
between lanes"); the owning lane keeps the signatures.

### CK1. The clock (owner **clock-fw**; consumers home-fw, clock-power-fw, and `svc_control.c` through P3)

`firmware/components/clock/include/clock.h` (portable C; consumers `REQUIRES clock`):

```c
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "m80_cbor.h"

typedef enum { CLOCK_NONE = 0, CLOCK_SYNCED = 1, CLOCK_KEPT = 2 } clock_state_t;

/** README "States". Any task. */
clock_state_t clock_state(void);
/** The keyboard-wide 12-hour setting (control key clock.h12; NVS clock/h12; false = 24-hour). Any task. */
bool clock_h12(void);
/** The clock's own text: "09:41" (24-hour) or "9:41" (12-hour, no AM or PM). Writes at most 6 bytes including the
 *  NUL (n >= 6), returns the length. Pure. fixtures/rows_text.json "format_hm". */
size_t clock_format_hm(char *buf, size_t n, int hour, int minute, bool h12);

/* Called by svc_control.c through weak references (pre-commit P3), on the link task. */
/** TIME_SET was applied: the wall clock just before it (before_us, Unix µs, meaningful iff before_valid), the time it
 *  set (set_us) and the TZ rule now in effect, as applied (README "TIME_SET"). */
void clock_on_time_set(int64_t before_us, bool before_valid, int64_t set_us, const char *tz);
/** Write the INFO entry "clock" (key and value) into the open INFO map (channel.md). */
void clock_info(m80_cbor_writer_t *w);
```

**Stub** (P2): `clock_state()` = `appstate_time_valid() ? CLOCK_SYNCED : CLOCK_NONE`; `clock_h12()` false;
`clock_format_hm()` as specified (it is four lines); `clock_on_time_set()` does nothing; `clock_info()` writes nothing
(INFO unchanged). Home and the ambient clock built against it show 24-hour time, as today.

### CK2. The TIME_SET and INFO hooks (pre-commit **P3**, core file `firmware/components/services/svc_control.c`)

Weak references, as the file already does for `boot_restarting`, so `services` does not depend on `clock`:
`extern void clock_on_time_set(int64_t, bool, int64_t, const char *) __attribute__((weak));` and `extern void
clock_info(m80_cbor_writer_t *) __attribute__((weak));`. `on_time_set()` reads `gettimeofday()` and
`appstate_time_valid()` before its `settimeofday()`, and after `appstate_set_time_valid()` calls `clock_on_time_set()`
with them, the time set and the applied `tz`. `on_info()` calls `clock_info(&r->w)` right after
`safemode_info_panel()`. No behaviour change while the clock component is the stub.

### CK3. Settings rows on further sub-pages (amendment of the settings-device seam, pre-commit **P4**)

In `firmware/components/settings_device/include/sd_rows.h` (owner settings-device-fw; the body is its existing About
code):

```c
typedef enum { SD_PAGE_MAIN = 0, SD_PAGE_ABOUT = 1, SD_PAGE_KEYBOARD = 2, SD_PAGE_SCREEN_OFF = 3 } sd_page_t;
/** Fill a LINK row's sub-page body with the registered rows of `page`, in (order, id) order, as About is filled
 *  (list-row.md; the body scrolls if they do not fit). For build_subpage callbacks; LVGL task. */
void sd_rows_fill(lv_obj_t *body, sd_page_t page);
```

`sd_rows_fill` is the existing `sd_page_list_build()` made public; page ids are allocated in the settings-device
contract (appended). Rows on these pages are polled while their sub-page is open, as About's are.

### CK4. The LP timer in the emulator (owner **clock-fw**, the one exception to its paths)

`emu/periph/lp_timer.py` (new): the LP timer at `0x50112000` (`lp_timer_reg.h`: `UPDATE` 0x10 with
`MAIN_TIMER_UPDATE` bit 28 latching the count, `MAIN_BUF0_LOW/HIGH` 0x14/0x18, `MAIN_BUF1_LOW/HIGH` 0x1C/0x20, the
R/W bits 29–31 kept), counting at the board's slow-clock rate (default 136000 Hz, the rate the emulated calibration
measures) from the last power cycle; registered in `emu/soc.py` `_assemble` and carried by `chip_reset`: kept for
`cpu` and `system` kinds, for `rtc` per a board switch `lp_timer_on_rtc = 'keep' | 'zero'` (default `keep`, the
inferred behaviour; tests run both), zeroed by `power`. Test hooks: `m.lp_timer.rate_hz` (a rate other than the
calibration's simulates the RC drifting after calibration), `m.lp_timer.advance_s(s)`.

### Seams this contract uses

| lane | uses | owner | state |
|---|---|---|---|
| clock-fw | `SD_ROW`, `SD_KEY`, `sd_changed`, `sd_attached`, `sd_rows_fill` | settings-device-fw | built; `sd_rows_fill` by P4 |
| clock-fw | `appstate_set_time_valid`, `appstate_time_valid`, `M80_INIT`, `M80_SETTING`, NVS | core | built |
| clock-fw | `sm_crc32` (`safemode_core.h`, portable) | safemode | built |
| clock-power-fw | `clock_format_hm`, `clock_h12` | clock-fw | stub P2 |
| clock-power-fw | `SD_ROW`, `SD_KEY`, `sd_rows_fill`; `appstate_linked` | settings-device-fw; core | built; P4 |
| home-fw | `clock_format_hm`, `clock_h12` | clock-fw | stub P2 (request R-H1) |
| clock-host | `settings_device::device_settings(h)`, `DeviceSettingHandler` | settings-device-host | built |

## Lanes and ownership

| lane | branch | may touch |
|---|---|---|
| firmware | `clock-fw` | `firmware/components/clock/**` (record, restore, anchors, states, `clock_on_time_set`, `clock_info`, `clock.h12` key with its NVS value and `SD_KEY`, the Keyboard row and the rows of `SD_PAGE_KEYBOARD` it contributes, `dbg.clock_keep`, `test_host/`), `tests/test_m80fw_clock*.py`, `tests/golden/m80fw_settings_keyboard*.png`, `tests/golden/m80fw_clock_unknown*.png`; and two exceptions: (CK4) `emu/periph/lp_timer.py` (new) plus its registration in `emu/soc.py` `_assemble` and its carry in `chip_reset` (no other line of `emu/`); (C14) the time-unknown branch of Home's clock in `screen_home.c` (`firmware/components/ui/` before the Home wave's move, `firmware/components/home/` after it), `--:--` instead of an empty time and "Time not set", nothing else of the file. *Amended 2026-11-15 (design C-D1, C-D3):* (C14) the branch draws the design's look — `--:--` in `color.muted` / `image.muted`, "TIME NOT SET" in the large layout's date line, the chip alone on the compact date line; (C-D1) a third exception, the About move: the `about` row's `.page` (`SD_PAGE_KEYBOARD`) and `.order` (900) in `firmware/components/settings_device/sd_rows_own.c` and nothing else there, the main-page row lists and the taps that reach About through the main page in `tests/test_m80fw_settings_device.py` (`ROWS`, the About, Restart and Enter flash mode paths), `tests/test_m80fw_settings_device_rows.py` (the `about` y on the main page), `tests/test_m80fw_power_contact.py` and `tests/test_m80fw_wave2.py` (their taps on About), and the goldens of the main page `tests/golden/m80fw_settings.png`, `m80fw_settings_paper.png` (and `m80fw_settings_toast.png` if it shows the main page). The About move is the C-D1 amendment above |
| firmware | `clock-power-fw` | `firmware/components/power/**` (`power.unlinked_off_s`: NVS, settings key, `SD_KEY`, the unlinked timers in `power_sm`/`power_core` with host tests, the Screen off row and the `SD_PAGE_SCREEN_OFF` rows), `firmware/components/protect/**` (the ambient clock's `clock_format_hm`, and its `--:--` in `type.clock-s` once P6 is in), `tests/test_m80fw_power_unlinked*.py`, `tests/golden/m80fw_settings_screen_off*.png` |
| service | `clock-host` | `host/crates/m80d/src/features/time/**` (R3, R4), `host/tests/time*.rs` (new), `host/docs/ipc/time.md` |
| ui | — | none: the desktop controls wait for the design (C-D5); `m80ctl settings get|set clock.h12` works with the built `settings.*`. *Amended 2026-11-15 (C-D5 answered):* the Appearance Clock row (`settings.get` / `settings.set` `clock.h12`, the pill "This keyboard", the note) is home-ui's (home contract, amended 2026-11-14); Display & Sleep's "Without a computer" panel and the Device page's CLOCK fact go to the follow-up UI lane `clock-ui` (the Display & Sleep "Without a computer" panel, the Device page's CLOCK fact). No new method: `settings.get` / `settings.set`, the `settings_device` notification and `status` `link.device.status.extra.clock` are built |
| integration | maintainer | this contract, the pre-commits below, `tests/crossstack/test_clock.py`, the texts of "Requests to other contracts", `PROJECT_VER` 0.3.0 |

**Pre-commits by the maintainer, before the clock lanes branch** (shared files; in this order):
1. **P1** `tools/new-feature.sh clock --lanes firmware,crossstack` (the firmware component skeleton, declared with
   `m80_component()`, and the cross-stack placeholder; no service feature: the work is in the built `time` feature).
2. **P2** the stub `firmware/components/clock/include/clock.h` + `clock_stub.c` (CK1).
3. **P3** the two weak hooks in `firmware/components/services/svc_control.c` (CK2).
4. **P4** `SD_PAGE_KEYBOARD`, `SD_PAGE_SCREEN_OFF` and `sd_rows_fill` in `sd_rows.h` / `sd_page.c` (CK3) — after the
   branch `flashmode-fw` (which appends `SD_ROW_DETAIL` to the same header) is merged and after wave 3's pre-commit 7
   (`sd_toast_dismiss`, `sd_toast_set_show_hook` in the same header).
5. **P5** the home fixtures without the per-computer clock (N1; before the home lanes branch, or as soon as possible if
   they have): `docs/contracts/home/fixtures/gen_fixtures.py` writes `section_*.json` without `h12` (key order `v`,
   `media`, `widgets`; `section_future.json` keeps an `h12` to show it is ignored, its `device` without it) and the
   `ipc_home_*.json` without `clock_12h`; regenerated with its `--check`. Nothing checks them against code today, so no
   check fails in the meantime; until P5 a lane reading them ignores those members.
6. **P6** the hyphen in the clock glyph set (C14, design request C-D4): `design/tokens/core.json` `clock` glyphs gain
   U+002D, the generated clock fonts and `ui_tokens.h` regenerated (`tools/gen_tokens.py`, its `--check` and
   `--font-budget`), the design's hand-off like wave 3's item 11. clock-fw's Home change and clock-power-fw's
   ambient change need it on `main`; their other work does not. *Amended 2026-11-15:* the design half is on the design
   branch (e26eb6d: `core.json` `"clock": "U+002D,U+0030-003A"`, `design/assets/fonts/measured.json`, the budget in
   `type.md`, 161.2 KB); the generated clock fonts (`firmware/components/ui/fonts/m80_font_*_clock_{l,s}.c`,
   `fonts.json`) are regenerated by the design merge's integration (branch `integ-design`), which completes P6.

**Vector files.** The golden frames of this contract are `fixtures/vectors.py` → `fixtures/vectors.json` (names
`clock_*`, contract-owned, append only); they are discovered by the C, Rust and Python suites without changes. **No
lane extends `tools/m80link_vectors/*.py` or `docs/protocol/vectors/*.json`**: the INFO key `clock` is a key the typed
host decoder does not model (it lands in `Info::extra`), like `diag.json`'s, and stays in this contract's file; typed
checks a lane wants go in its own test against `common::channel("clock")`.

**Not before** (decided, N6): every clock lane branches from a `main` that carries hw-fix1 (0.1.1: safe mode's USB
re-attach and escalation, and its emulator changes in `emu/soc.py`, `emu/harness.py`) and `flashmode-fw` (0.2.0), plus
the pre-commits P1 to P4 (P6 for the `--:--` parts, as above). clock-power-fw also waits for **gaps1-power-fw** (same paths: `firmware/components/power/**`,
`tests/test_m80fw_power*.py`); clock-host waits for **gaps1-core-host** (same paths: `features/time/**`).

## Acceptance tests

Firmware host tests (ASan/UBSan; clock-fw, `firmware/components/clock/test_host/`):
* `fixtures/record_layout.json`: every example slot parses to its fields, re-seals to the same bytes; a flipped byte
  anywhere, another magic or version, a `tz` without NUL, an anchor before the floor → invalid.
* `fixtures/restore_cases.json`: every case through the portable restore (cause, the two slots as bytes, count now,
  cal) gives its `state`, `why`, `slot`, `gap_ms` and `unix_us` exactly; `seq` wrap (0xFFFFFFFF then 0).
* `fixtures/time_set_cases.json`: every step's state, `set_ms`, `skew_ms`, `span_s`, `HAS_SKEW` and whether an anchor
  is written; the floor case invalidates both slots.
* Anchors with a fake clock and counter: one write per second into alternating slots, `seq` + 1 each; an interrupted
  write (the fake stops between the fields and the CRC) leaves the other slot restorable.
* `fixtures/rows_text.json`: `format_hm` and every row text.

Firmware host tests (clock-power-fw, `firmware/components/power/test_host/`): `fixtures/unlinked_cases.json` (texts,
the choice that is on, timers, refused values); `power_sm` with the unlinked timers: unlinked → DIM at T − 60, OFF at
T from the last activity; T = 0 → no timer transition, the static watchdog still latches AMBIENT; linked → the policy;
link lost at 100 s with T = 1800 → DIM at 1740 s after the last activity; the property test extended with link changes
(never brighter without activity).

Emulator (`tests/test_m80fw_clock*.py`, the test acting as the host; one test per reset kind, through
`kb.m.request_reset(kind, cause, why)` + `apply_reset()`, `kb.power_cycle()`, `kb.inject()` on a test build, and a
`clock_record()` helper writing the `clock_rtc` slots from `fixtures/record_layout.json` as `rtc_record()` does for
`safemode_rtc`):
* Fresh power-on: `dbg.clock_keep` `none` / `power_loss`; INFO `clock` = `clock_info_rsp_none`'s `clock`; Home's time
  box reads `--:--` (`dbg.clock` `--:--`; with P6 drawn in `type.clock-l`, golden `m80fw_clock_unknown.png` /
  `_paper.png`) with no date, in the idle and in the widgets layout; the ambient clock `--:--` (with clock-power-fw); the
  Keyboard page shows `—`, `NOT SET`, `—`; a TIME_SET replaces the dashes with the time within one refresh.
* TIME_SET `time_set_posix_tz` → `synced`; within 1.1 s `writes` ≥ 1 and the newest slot holds the time and
  `MST7MDT,M3.2.0,M11.1.0`; the Clock row `SYNCED <time>`; the zone row `MST · UTC-07:00` (or MDT in summer).
* **cpu 0x0C** (REBOOT normal, 10 min after the TIME_SET): `kept`, the boot log line, `dbg.time` `unix_ms` = the time
  set + the virtual time elapsed (± 5 ms), `TZ` restored, INFO `clock.state` `kept`, `reset_reason` `sw`; Home's first
  frame after start-up shows the time (`dbg.clock` is not `--:--` when Home first appears); a TIME_SET then gives
  `synced` with `skew_ms` within ± 5 and `span_s` 600.
* **panic** (test build, `inject('link_task', 'abort')`), **task watchdog** (`inject('link_task', 'hang')`) and
  **interrupts off** (`'hang_irq_off'`, through to the MWDT or RWDT core reset the emulator produces): `kept` each,
  with the cause the emulator records.
* **core RWDT 0x09** (`request_reset('system', 0x09)`), **core software 0x03**, **USB 0x17**: `kept`.
* **rtc 0x10** with `lp_timer_on_rtc = 'keep'`: `kept`; with `'zero'`: `none` / `counter_reset`; with the LP RAM
  cleared by the test after the reset: `no_record`. Neither shows a wrong time.
* **brownout 0x0F** and **power cycle**: `none` / `power_loss`; then TIME_SET → `synced`.
* **Safe mode round trip**: REBOOT `safe` → safe mode (the `clock_rtc` bytes do not change while it runs) → 5 min →
  Start normally → `kept` with the 5 min measured (± 5 ms); with 61 min: `none` / `gap_too_long`.
* **Flash mode**: Settings → About → Enter flash mode → the emulator's download mode (or 0.1.1's flash-mode screen) →
  `request_reset('system', 0x17, 'flashing tool reset')` → `kept`. *Amended 2026-11-15:* the path is Settings →
  Keyboard → About → Enter flash mode.
* **Drift**: `m.lp_timer.rate_hz` 1 % above the calibration, TIME_SET, 30 min, REBOOT → the time is within 100 ms
  (only the last anchor's second and the reset are counted with the fast clock).
* Corruption: the newest slot's CRC broken → the older slot restores the same time (± 5 ms); both broken →
  `no_record`.
* TIME_SET with `clock_time_set_before_floor`'s payload → applied (`dbg.time`), `why` `not_kept` at once, both slots
  invalid, and after the next REBOOT `none` / `no_record`.
* `SET clock.h12 true` (`clock_set_h12_req`) → `clock_set_h12_rsp`; Home's and the ambient clock's text `9:41`-style
  (with clock-power-fw merged: the ambient one), the switch off, the Time row `… AM ·`; survives a power cycle (NVS);
  `clock_set_h12_err` for `"yes"`; GET → `clock_get_h12_rsp`. The switch toggled on the keyboard with a computer
  attached → one CHANGED equal to `clock_changed_h12_req`; answered `settings_device_changed_unknown_key_err` → no
  toast, the value stays; answered `clock_changed_h12_rsp` → the same; no computer → nothing sent.
* Goldens `m80fw_settings_keyboard.png` / `_paper.png` (synced, 24-hour) reviewed against the design's references once
  C-D1 is answered; every filled area a theme token (the settings-device audit); the main page with the Keyboard row
  scrolls as the overflow rule says. *Amended 2026-11-15 (C-D1, C-D3 answered):* the main page has five rows and does
  not scroll (Keyboard at y 368, no About row on it); the Keyboard page has About at y 288 (frames `['keyboard',
  'about']` when reached by taps; Back from About returns to Keyboard; Restart and Enter flash mode work from there);
  the goldens are reviewed against the references `settings` (main), `settings-keyboard`, `settings-keyboard-unset`;
  `m80fw_clock_unknown.png` / `_paper.png` show "--:--" in muted and "TIME NOT SET" (reference `home-time-unknown`);
  `dbg.clock` stays `--:--`. clock-power-fw: `m80fw_settings_screen_off*.png` against `settings-screen-off` and
  `settings-screen-off-custom` (with the Choice rows once their seam is decided, else the interim switch rows), the
  caption's two forms; the ambient clock's "--:--" against `ambient-unknown`.
* A handshake activation of a cached profile after a kept restart is stamped with the kept time (`dbg.profile` /
  LIST `last_used` not 0).

Emulator (`tests/test_m80fw_power_unlinked*.py`, clock-power-fw): with a stored policy whose `static_limit_s` is 86400
(so the static watchdog stays out of the way) and no link, Home stays ON until 29 min, DIM at 29 min, OFF at 30 min
(`why` `timer`); `SET power.unlinked_off_s 0` → no DIM or OFF for 45 min; with the default `static_limit_s` (600) and
T = 0 → AMBIENT `static_watchdog` at 10 min and nothing after; linked with `power_policy_set_req` → DIM at 120 s; link silent 15 s → the unlinked timers from the last
activity; the Screen off page: picking "After 15 minutes" sends `clock_changed_unlinked_off_req`-shaped CHANGED (value
900) when attached, stores it, the row reads `15 MIN`; `clock_set_unlinked_off_err` for 30 and for 90; the ambient
clock in 12-hour.

Service (`cargo test`, clock-host): `fixtures/resync_cases.json` through the pure function; with m80-sim and a paused
clock: one TIME_SET at handshake and one per `sync_interval_secs` (R1, R2, unchanged); a fake host clock changing
`tz_min` → a TIME_SET within 61 s; a 5 s wall jump → one; a 1.5 s one → none; nothing while unlinked; the two
acknowledgers: `apply` with `true` / `900` → Ok and nothing stored; `settings_device.get` `keys` lists both; the
`clock_*` vectors decode (`common::channel("clock")`) where the lane checks them.

Cross-stack (`tests/crossstack/test_clock.py`, integration): real m80d and the emulated firmware: the handshake's
TIME_SET makes `status` `link.device.status.extra.clock.state` `synced`; `m80ctl reboot` at least 60 s after it →
after the new handshake `skew_ms` within ± 50 and `span_s` ≈ the time since that TIME_SET; with m80d stopped for 2 min of virtual time and the keyboard
restarted meanwhile, Home shows the time before m80d returns; `m80ctl set clock.h12 true` → `dbg.clock`
12-hour; the keyboard switch toggled → a `settings_device` notification with outcome `ok`.

## Hardware checklist (the owner runs these; nothing automated does)

Each on the `hw` image unless a `test` image is named; every value is read with `m80ctl status` (INFO `clock` under
`link.device.status.extra`) or `m80ctl settings get dbg.clock_keep`.

| # | question | how | expected |
|---|---|---|---|
| H-1 | How far does the keyboard drift per day on its own? | with m80d running, `m80ctl time sync`; stop m80d for 24 h with the keyboard plugged in and powered (the computer awake, or a powered hub); start m80d; read `clock.skew_ms` and `span_s` within the hour | `abs(skew_ms) / span_s` × 1000 = ppm; below 4 s per day expected |
| H-2 | Does a cause-0x10 reset keep the record and the LP timer? | `test` image: TIME_SET, then `m80ctl settings set dbg.clock_keep '{"reset": "rtc"}'`; after the restart read `dbg.clock_keep` and `dbg.safemode` | `why` `kept` (both survive), `counter_reset` (the timer restarted), `no_record` (LP SRAM lost); `dbg.safemode` `record_valid` answers the safe-mode contract's open question too |
| H-3 | How good is the slow clock over a long gap? | TIME_SET; `m80ctl reboot --mode safe`; wait 30 min; Start normally; start m80d; read `skew_ms` | `abs(skew_ms)` / 1 800 000 is the RC's error after calibration (the crystal's share over 30 min is negligible); above 1 %: lower the 1-hour cap |
| H-4 | Is a power loss a power loss? | unplug 10 s, plug in | `reset_reason` `poweron`, `clock.state` `none`, dashes until m80d syncs |
| H-5 | Does a reflash keep the time? | Settings → Keyboard → About → Enter flash mode (0.3.0 and later; *amended 2026-11-15*, About moved); `tools/hw/flash-app.sh` the same image; read `dbg.clock_keep` before m80d syncs (or the boot log line) | `kept` with `reset usb`; any other outcome is noted, not a failure |
| H-6 | Does a crash keep it? | `test` image: `inject` an abort (as in the safe-mode checks) | `kept`, `reset panic` |

## Decisions on review (2026-11-14)

Numbers are those of the author's open points (N1 to N6).

1. **N1 — 12/24-hour time is keyboard-wide** (`clock.h12`, on the keyboard), as the owner asked. The home contract is
   amended (its "Amended on 2026-11-14 (clock contract N1, N2)"): home-fw formats with
   `clock_h12()` and ignores the section's `h12`, which stays readable in old files and is never written by a new
   service; `clock_12h` leaves `[home]`, `home.get` / `home.set`, the profile part, `HomeLayout` and `m80ctl home set`;
   the app's Clock row uses `settings.get` / `settings.set {"key": "clock.h12"}`. The home fixtures that still carry the
   per-computer member are regenerated by pre-commit P5 (no check fails before it).
2. **N2 — dashes.** The owner's decision stands: `--:--` wherever a time is drawn while the time is unknown, Home
   included (C14). The clock glyph set gains the hyphen (pre-commit P6). The firmware today draws nothing on Home in
   that state (`screen_home.c`), so clock-fw changes that branch; C-D3 and C-D4 stay open as design requests for the
   look only.
3. **N3 — keyboard-wide keys are the named exception** to "the service stays the source of truth": the
   settings-device contract is amended (its "Keyboard-wide keys"), listing `clock.h12` and `power.unlinked_off_s` and
   pointing here.
4. **N4 — left as written**: the "All computers" values stay with each computer's service; no change to the profiles
   contract. Recorded as "Known gap", to be revisited with the owner.
5. **N5 — 30 minutes** is the default of `power.unlinked_off_s`: the maintainer's default, pending the owner's word;
   the owner may change it.
6. **N6 — order and version as proposed**: the clock lanes branch after hw-fix1 and `flashmode-fw` are on `main` (and
   clock-power-fw after gaps1-power-fw, clock-host after gaps1-core-host); the image is 0.3.0.

## Requests to other contracts

**R-H1 — Home (`docs/contracts/home/README.md`)** — **applied** by the maintainer's amendment of 2026-11-14 (N1, N2;
the fixtures follow with P5), for home-fw: "Clock" — "24-hour by default … with the section's
`h12` true" becomes "in the keyboard's 12- or 24-hour setting (`clock_h12()`, `docs/contracts/clock/`; the section's
`h12` is not read)", formatted with `clock_format_hm()`; H6 replaced (N1); the **time unknown** row: "no TIME_SET
since start-up (`appstate_time_valid()` false)" becomes "the clock is not known (`appstate_time_valid()` false: not set
since the last power loss, `docs/contracts/clock/`)"; home-fw's "Seams this contract uses" gains `clock.h`
(`REQUIRES clock`); the time-unknown look is `--:--` (N2).

**R-S1 — settings-device (`docs/contracts/settings-device/`)** — the keyboard-wide exception and the two keys are
**applied** (amendment of 2026-11-14, N3); the Keyboard row's line in "The Settings page" and the seam CK3 record follow
at integration: `channel.md` "Keys in v1" gains `| clock.h12 | bool |
clock (keyboard-wide: the keyboard owns it; the time feature acknowledges) | settings.set {"key": "clock.h12"} |` and
`| power.unlinked_off_s | uint 0 or 60–86400, a multiple of 60 | power (keyboard-wide; acknowledged by the time feature)
| settings.set {"key": "power.unlinked_off_s"} |`; README "Keys" gains the two rows and one paragraph: "Keyboard-wide
keys (`docs/contracts/clock/` K2): the keyboard is their source of truth; the report only tells the computer, whose
handler acknowledges without storing; with no computer attached they are stored on the keyboard as every key is."; "The
Settings page" table gains the Keyboard row (main, 450, clock-fw) and a sentence pointing to this contract for the
Keyboard and Screen off sub-pages; "Seams" records CK3 (`SD_PAGE_KEYBOARD`, `SD_PAGE_SCREEN_OFF`, `sd_rows_fill`).

**R-P1 — power (`docs/contracts/power/README.md`)**: "State table" defaults line gains "while no computer is linked
the inactivity timers come from the keyboard-wide `power.unlinked_off_s` (`docs/contracts/clock/`)"; the firmware
decisions list gains the rule of "Screen off without a computer"; `channel.md`: one sentence that the key is a control
setting, not a policy key (POLICY_SET / POLICY_GET do not carry it).

**R-C1 — protocol (`docs/protocol/chan-0-control.md`)**, at integration: the INFO row gains `"clock": {"state",
"set_ms", "skew_ms", "span_s"}?` and one paragraph from `channel.md` "INFO `clock`"; one sentence after the TIME_SET
row: "The device keeps the time across restarts other than power loss (`docs/contracts/clock/`); TIME_SET's payload and
answer are unchanged."

**R-F1 — profiles (`docs/contracts/profiles/README.md` "Device storage")**: "An activation before the device has a
valid clock (the handshake activation precedes TIME_SET)" becomes "… (the handshake activation precedes TIME_SET, unless
the clock was kept across a restart, `docs/contracts/clock/`)". No behaviour change.

**R-A1 — core comments**: `appstate.h` "wall clock" and `profile_internal.h` `clock_valid` ("TIME_SET seen this boot")
say "the clock is known (TIME_SET, or kept across a restart)"; with pre-commit P3.

**Design** — requests C-D1 to C-D5. **Answered** (design-system
12d5a34, approved by the owner; recorded 2026-11-15): C-D1 and C-D2 `design/screens/keyboard/settings.md` and
`design/components/keyboard/list-row.md` (kind Choice); C-D3 `design/components/keyboard/clock.md`, `ambient-clock.md`,
`design/screens/keyboard/home.md`; C-D4 `design/foundations/type.md`, `design/tokens/core.json`; C-D5
`design/patterns/scope.md`, `design/components/desktop/status-pill.md`, `design/screens/desktop/appearance.md`,
`display-sleep.md` (new reference `display-sleep-unlinked`), `device.md`, `design/foundations/wording.md`. The app's
strings (C-D5), for home-ui and `clock-ui`: the pill **"This keyboard"** (a plain status pill, no dot; tooltip "Kept on
the keyboard, the same with every computer."); Appearance, Home screen panel, Clock row: caption "Kept on the
keyboard, the same with every computer.", the pill, the segmented control "24-hour" / "12-hour" (`clock.h12` false /
true), with no keyboard the row disabled with "Connect the keyboard to change this.", on a firmware without the key
(`-32001`, `device_code` 4) disabled with no segment and the tooltip "Not available yet"; the panel's fixed pill
tooltip "Home screen settings are per computer, except 12 or 24 hour time."; Display & Sleep, panel "Without a
computer" (the left column's third panel, after Sleep) with the pill in its head, one row "Turn off the screen after"
with a stepper whose rungs are "5 min", "15 min", "30 min", "1 h", "Never" (a value set elsewhere shows as it is, "10
min", and steps to the rungs either side; sent 500 ms after the last change), the caption "While no computer with the MASS80 service is connected. Touch still wakes
it.", validation "Use 1 min to 24 h.", no keyboard "Connect the keyboard to change this", a firmware without the key
disabled and blank with "Not available yet", a failed `settings.set` the toast "Could not save sleep settings:
<reason>"; Device, Keyboard panel, fact **CLOCK** (beside LAST START): "Synced 10:12" (today) / "Synced 12 Nov" /
"Kept by the keyboard since its restart" / "Not set" (muted), from `status` `link.device.status.extra.clock`
(`state`, `set_ms`), not drawn while `extra.clock` is absent, and under it "Drifted 1.8 s in 3 days" (abs(`skew_ms`) /
1000 to one decimal, `span_s` / 86400 rounded, "1 day") only when both are present and `span_s` ≥ 86400.

## Open points

* **Setting the clock by hand on the keyboard: not recommended now.** It is not cheap with the existing row kinds
  (hours and minutes would need steppers or a picker, i.e. new kinds and a design), the zone would need entering too,
  and with the dashes rule it would only matter on a computer without the service — the one case where the keyboard
  never gets a time. If the owner uses it that way, it is a later contract with its own design.
* **Editing the time zone on the keyboard: no.** The computer's POSIX rule carries DST, which a picker of offsets could
  not; the row is read-only.
* **The desktop app** shows neither setting yet (C-D5); INFO `clock` could also become a "Clock" line on the Device
  page (`state`, the last sync, the measured drift). *Closed 2026-11-15:* C-D5 is answered (the Device page's CLOCK
  fact is that line; "Requests to other contracts", Design).
* The 1-hour gap cap and the 60 s skew span are guesses to be tuned by H-3 and H-1.
