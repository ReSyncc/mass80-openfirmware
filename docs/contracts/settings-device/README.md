# Contract: settings changed on the keyboard

Behaviour: `design/screens/keyboard/settings.md` (the page), `design/patterns/scope.md` "On the keyboard" (where a
change goes), `design/components/keyboard/` (list row, slider, switch, button, toast, confirmation page, chip).
Feature id **`settings_device`** (this directory keeps the name `settings-device`; `settings` is the existing core
namespace for `settings.get`/`settings.set`). Device channel: none of its own; one control method, channel 0
method 8 `CHANGED` (`channel.md`). Service ↔ UI: `ipc.md`. Fixtures and golden frames: `fixtures/`. Not built yet;
wave 2, with profiles and theme (theme request 8).

**Decided** by the maintainer (2026-11-13), as the editor recommended: CHANGED is a device REQ on control method 8;
a change made with no computer attached is never reported later ("Keys"); brightness has no owner in v1 (ERR 4,
"Brightness in v1"); the id `settings_device` with the directory `settings-device` stands; the seam stubs are
committed by the maintainer's scaffold ("Seams").

It owns two things:
1. **The keyboard's Settings page**, a firmware screen that hosts rows contributed by features through a registry
   (`SD_ROW`); the page, its sub-page frame, About and the restart confirmation are this feature's, each row's
   value belongs to the feature that owns it.
2. **The device → computer path**: when a person changes a setting on the keyboard while a computer is attached,
   the device reports it (`CHANGED`), the service applies it to the owning feature's active scope exactly as that
   feature's own IPC "set" would, and the resulting state flows back to the device by the feature's normal path.
   **The service stays the source of truth** — except for the keyboard-wide keys ("Keyboard-wide keys" below).

## The Settings page (firmware)

One pager screen, always the last (`UI_SCREEN(settings_device, .order = 900, .name = "settings", .title =
"Settings", …)`), laid out as `design/screens/keyboard/settings.md`: header "SETTINGS" with the computer chip,
then the **main** rows; LINK rows open a **sub-page** (header with Back and the chip, no pager indicator, a swipe
does nothing); Restart opens the **confirmation page**. Colours only from theme tokens (theme seam); repaint budget
as the design's table.

| page | row | kind | order | contributed by | value shown / what it does | report key |
|---|---|---|---|---|---|---|
| main | Brightness (`sun`, yellow) | slider | 100 | settings-device-fw | the device's `brightness` setting; dragging sets the backlight live (`board_backlight_set`), release stores it (`settings_set_brightness`) | `brightness` (on release) |
| main | Sleep now (`moon`, purple) | button "Sleep" | 200 | power, follow-up lane `power-fw2` | a keyboard `sleep` override | `power.override` |
| main | Keep awake, "FOR 1 HOUR" (`awake`, orange) | switch | 300 | power, `power-fw2` | on = a keyboard `awake` override of 3600 s; off = `none`; turns off by itself at the end | `power.override` |
| main | Theme (`theme`, pink) | link → Theme sub-page | 400 | theme-fw | the active theme's name; the sub-page is the picker (`docs/contracts/theme/README.md` "Themes on the keyboard") | `theme` |
| main | About (`about`, blue) | link → About sub-page | 900 | settings-device-fw | `m80fw <version>`; *moves to the Keyboard sub-page when clock-fw lands ("Amended on 2026-11-15")* | — |
| about | Firmware | info | 100 | settings-device-fw | `m80fw <version>` | — |
| about | Keyboard | info | 200 | settings-device-fw | `MASS 80 · <last 4 hex digits of the device id, upper case>` | — |
| about | Storage | info | 300 | settings-device-fw | `<used> OF <total> GB` (SD card), `NO CARD` without one | — |
| about | Computer | info | 400 | settings-device-fw | dot + the computer's name (`profile_active_name`, else the HELLO `host_name`) while attached; off dot + `NO COMPUTER` | — |
| about | Clear ghosting (`ghosting`, teal), "TAKES 2 SECONDS" | action "Run" | 500 | power, `power-fw2` | runs the refresh pass (`protect_refresh_start`) | — |
| about | Restart (`restart`, red) | link → confirmation | 900 | settings-device-fw | confirmation page: "Restart" (`safemode_restart(SAFEMODE_RESTART_NORMAL)`), "Restart in safe mode" (`…_SAFE`), "Cancel" | — |

* Rows appear in (page, order, id) order; a row whose contributor is not linked into the build is simply absent
  (until `power-fw2` merges, the main page has Brightness, Theme and About). The v1 rows fill the page exactly;
  if more are contributed later the main page scrolls (a design question for then).
* **No computer attached**: every row still works locally (design "No computer"); what each key does then is
  "Keys" below. The chip reads "NO COMPUTER".
* The failure **toast** (`design/components/keyboard/toast.md`) is this feature's: `sd_toast()` shows it on
  `lv_layer_top()` over any page, one at a time (Failed 5 s, Finished and Information 3 s).
* **The dock** (decided at integration, 2026-11-13, until the design's navigation strip,
  `design/screens/keyboard/navigation.md`, replaces it): with every v1 row About sits at y 368–440, which the pager's
  dock (y 420–472, shown for 10 s after a touch) would cover. The dock is therefore not shown while the Settings
  page is the current pager page, also right after a touch, and returns on the other pages; the swipe between pages
  is unchanged and the sub-pages cover the whole screen anyway (`ui_screen_t.no_dock`, `firmware/components/ui`).

### Amended on 2026-11-14 (owner's request): Enter flash mode

The owner asked for Enter flash mode on the keyboard's Settings page (the stock firmware had Settings → Enter Flash
Mode → Confirm), and for the firmware's version and build on About. The layout and strings are the design's
(`design/screens/keyboard/settings.md` About and "Enter flash mode (confirmation page)", `confirmation-page.md`,
`list-row.md` "Detail", `design/foundations/icons.md` `download`; design ca737b7), **approved by the owner and merged
into `main` (fb43921) on 2026-11-14**. Built by settings-device-fw on the branch `flashmode-fw`.

**About** replaces the About part of the table above (the main page is unchanged):

| page | row | kind | order | contributed by | value shown / what it does | report key |
|---|---|---|---|---|---|---|
| about | Firmware | detail | 100 | settings-device-fw | `m80fw <version>` (control INFO `fw_ver`) | — |
| about | Build | detail | 110 | settings-device-fw | the first 8 characters of the build id as INFO / HELLO `build` report it, with its profile suffix (`e82efec3-hw`); without the suffix if that is wider than 320 px (it never is) | — |
| about | Built | detail | 120 | settings-device-fw | the app descriptor's build date and time, `DD MON YYYY HH:MM` upper case (`14 NOV 2026 09:32`); a date it cannot read is shown as given, in upper case; an image without the stamp shows `NOT RECORDED` (muted) | — |
| about | Keyboard | detail | 200 | settings-device-fw | as before | — |
| about | Storage | detail | 300 | settings-device-fw | as before | — |
| about | Computer | detail | 400 | settings-device-fw | as before | — |
| about | Clear ghosting (`ghosting`, teal), "TAKES 2 SECONDS" | action "Run" | 500 | power, `power-fw2` | as before | — |
| about | Restart (`restart`, red) | link → confirmation | 900 | settings-device-fw | as before | — |
| about | Enter flash mode (`download`, orange), "TO INSTALL FIRMWARE" | link → confirmation | 910 | settings-device-fw | the flash-mode confirmation below | — |

* **Detail rows** (seam addition): `SD_ROW_DETAIL` is appended to `sd_row_kind_t` in `sd_rows.h` (existing kinds keep
  their values): a 32 px row for a fact that is read, not tapped — the label as the key in `type.mono-s` upper case
  `color.muted` at y 6, the value as an INFO row's (strong part `color.text`, the `\1` / `\2` dot and `\t` marks)
  at y 6 with its right edge at 448, cut with "..." when wider than 320 px; a hairline at the top; no target.
  `SD_ROW_INFO` stays the 56 px key-value row.
* Positions with every v1 row: the six facts at y 48, 80, 112, 144, 176, 208; Clear ghosting 240, Restart 312, Enter
  flash mode 384 (ends at 456). The page is full. Overflow follows "The Settings page" above: a page whose rows do not
  fit between y 48 and 464 scrolls vertically (the test build, whose About also carries `tst_action`, does); a further
  row in a real build is a design question for then (the design: "a further row needs a second page or a change to
  this layout").
* **The flash-mode confirmation** (the confirmation page with one action; full screen, no header, no chip): hero
  204, 64, 72 x 72 with the 28 px `download` glyph; question "Enter flash mode?" at y 152; consequence "THE SCREEN
  STOPS SO FIRMWARE CAN BE INSTALLED." / "TO LEAVE, UNPLUG THE KEYBOARD AND PLUG IT IN." at y 184 (two lines of 20);
  primary "Enter flash mode" 16, 264, 448 x 64; no secondary (y 328–408 empty); "Cancel" 16, 408, 448 x 56, back to
  About unchanged. It is not a third action on the Restart page (a confirmation holds at most two actions and
  Cancel). Both confirmation pages are one table in the firmware (`sd_confirm()`, `sd_fmt.c`), host-tested.
* **What the primary does**: it calls `safemode_restart(SAFEMODE_RESTART_BOOTLOADER)` — the one entry point control
  REBOOT `{"mode": "bootloader"}` calls — and nothing else, after the log line `flash mode chosen on the keyboard`.
  How the chip reaches the ROM downloader, and the screen shown while it waits
  (`design/components/keyboard/flash-mode-screen.md`; `design/screens/keyboard/system.md` "Flash mode"), are the safe-mode component's (`docs/contracts/safemode/`; the hardware-fix lane): when that
  changes, the row has the new behaviour with no change here. Since hw-fix1 (m80fw 0.1.1, merged for 0.2.0) it is flash
  mode: a restart into safe mode with the flash-mode screen and the USB-Serial-JTAG on the connector, and the flashing
  tool's own reset reaches the ROM downloader (`docs/contracts/safemode/` "USB in safe mode", "ROM download mode").
* **No computer**: a local action; it works with no computer attached. With one attached, the link drops as a
  consequence; nothing is reported first (there is no report key for it, and none is added).
* All strings are compiled in, within the glyph sets of their type roles (`design/tokens/core.json`: `type.text-m`
  Latin-1, `type.mono-s` ascii-plus); the Build and Built values are ASCII.
* `dbg.settings` `rows` now lists `about_build`, `about_built` and `flash_mode` (after `restart`); `{"open":
  "flash_mode"}` opens its confirmation.
* **Firmware version**: the version shown (Firmware), reported (`fw_ver`) and printed has one source, `PROJECT_VER` in
  `firmware/CMakeLists.txt` (`docs/ARCHITECTURE.md` "Firmware versions"); `main` with this wave is 0.2.0.

Acceptance tests (added):
* Host: the Build and Built texts (`sd_fmt_build`, `sd_fmt_built`: 8 characters with and without the profile,
  `__DATE__` / `__TIME__` to `DD MON YYYY HH:MM`, padded days, unreadable dates and times, buffer cuts); both
  confirmation pages as data (question ends with "?" and starts with the primary's verb, one primary at 264, Cancel
  plain at 408 and last, at most two actions and Cancel, at most two consequence lines each within 448 px of
  `type.mono-s`, ASCII and upper case, the 28 px hero glyph compiled in); `download` compiled in at 20 and 28 px.
* Emulator: About shows Firmware = `m80fw ` + INFO `fw_ver` (= `PROJECT_VER`), Build from INFO `build`, Built from
  the image's app descriptor, in the positions above, the six keys muted, the Enter flash mode row's tile, glyph,
  sub-label and chevron; with no computer the row is there and enabled; in every built-in theme About has the row on
  the page and About and the flash-mode confirmation pass the token audit; the confirmation's hero, question, two
  lines, primary, empty y 328–408 and Cancel; goldens `m80fw_settings_about*.png` (Build and Built values masked)
  and `m80fw_settings_flash*.png` in graphite and paper; a swipe over the primary is no tap; Cancel returns to About
  unchanged with no restart and no report; confirming — with a computer attached and with none ever attached —
  logs `flash mode chosen on the keyboard` and `restart (into flash mode: safe mode, USB console for the flashing
  tool)` once each, the reset record is `('cpu', 0x0C, download=False)`, safe mode starts ("requested, flash mode")
  with the flash-mode screen and the USB-Serial-JTAG present, the flashing tool's reset (`kb.esptool_reset()`) then
  puts the emulator in ROM download mode (integration of 0.2.0: before hw-fix1 the emulator modelled a direct restart
  into the downloader, `restart (into ROM download mode)`, `download=True`), and no
  CHANGED was sent.

### Amended on 2026-11-15 (design hand-off: design-system 12d5a34 and e26eb6d, approved by the owner)

Four things the approved design settles for this feature's page, its toast and its reasons. Interfaces, types, fields
and fixtures are unchanged; the work is in the follow-up lanes (`polish-fw`, `clock-fw`, `wording-host`).

* **About moves under Keyboard** (`design/screens/keyboard/settings.md`; clock design requests C-D1 answered). The main
  page keeps five rows and does not scroll: Brightness (100), Sleep now (200), Keep awake (300), Theme (400), and
  **Keyboard** ("SAME ON EVERY COMPUTER", chevron, `kbd`, green; the clock contract's row, order 450) in the slot About
  had (y 368). **About** becomes the last row of the Keyboard sub-page — after Time, Clock, Time zone (detail rows),
  24-hour time and Screen off — at y 288 to 360, the same LINK row as before (`about`, glyph `about`, hue blue, value
  `m80fw <version>`, chevron); its sub-page and the two confirmations under it are unchanged, and its back control
  returns to the Keyboard page. The path to Enter flash mode is **Settings → Keyboard → About → Enter flash mode** (and
  Restart likewise). In the registry: the row `about` gets `.page = SD_PAGE_KEYBOARD` (allocated by the clock
  contract's pre-commit P4) and an order after Screen off (900); nothing else of the seam changes. Built by
  **clock-fw**, which owns the Keyboard page (its lane text names this one-line exception in
  `firmware/components/settings_device/sd_rows_own.c` and the settings tests and goldens it retakes). Until clock-fw
  merges, About stays on the main page as the table above says. `dbg.settings {"open": "about"}` still opens About
  directly (as the first open level).
* **Enter flash mode, after the primary** (`settings.md` "Enter flash mode chosen"; `boot.md` "Flash mode requested"):
  the restart look reads "RESTARTING IN FLASH MODE", then the flash mode screen after the restart. The row still calls
  only `safemode_restart(SAFEMODE_RESTART_BOOTLOADER)`; the look is the start-up screen's (`docs/contracts/safemode/`,
  built by `polish-fw`), so nothing here changes.
* **The toast's room rule** (`design/components/keyboard/toast.md` "Room"; built by `polish-fw` inside `sd_toast()`,
  whose signature stays): the toast stays one line, 384 px of `type.text-m`. A text that fits is drawn as it is.
  Otherwise, for "<Label> failed: <reason>", the **label** is cut with "..." at its end to the room " failed: " (68 px
  in Geist) and the reason leave, but never to less than 126 px; if the line still does not fit (a reason that is not
  one of ours), the whole line is cut with "..." at 384 px as before. "<Label> failed", "<Label> finished" and
  "<Label> needs the computer" cut the label the same way and keep the words after it whole. Every caller keeps
  passing the joined text (settings-device's own `SD_KEY` toasts, power's "Keep awake failed: …", deck-fw's and
  sound-fw's toasts); `sd_toast()` finds the label as the text before the first " failed: " or before a final
  " failed", " finished" or " needs the computer", and measures with the active `type.text-m` face (Geist or
  Alexandria).
* **The reasons** (`design/foundations/wording.md` "Toast reasons (keyboard)"): a reason is lower case, has no full
  stop, no code and no signal name, completes "<Label> failed: ", and is at most 190 px of `type.text-m` (about 18
  characters). For this page's labels ("Theme", "Keep awake", "Sleep now") the reasons are exactly: `not accepted`
  (turned down with no cause; also the fallback for a cause without wording, and the keyboard's own reading of ERR 2,
  as now), `no reply`, `unknown theme`, `theme needs fixing`, `could not save`, `not supported`. Changed in the
  service (follow-up lane `wording-host`): the theme handler's `not a theme id` becomes **`unknown theme`**
  (`docs/contracts/theme/`); the power handler's `not an override` becomes **`not supported`** and its `refused`
  becomes **`not accepted`** (`docs/contracts/power/`). The wire is unchanged (`{"ok": false, "reason"}`, 1 to 48
  bytes, cut by this feature); `fixtures/` already carry `unknown theme` only.
* **Not applied: the Choice row kind.** The design's Screen off page uses a new list-row kind, Choice
  (`design/components/keyboard/list-row.md`: 72 high, no icon tile, the title at x 0, y 24, the 20 px `check` glyph in
  `color.accent` at the right of the row in force only, the whole row the target, a tap on the chosen row does
  nothing). `sd_row_kind_t` has no such kind and this amendment changes no interface; the clock contract's interim
  (five switch rows, one on) stands until the maintainer decides the seam addition proposed there (`SD_ROW_CHOICE`
  appended to `sd_row_kind_t`, `level` 1 for the row in force, `on_level(ctx, 1, true)` when it is picked; clock
  contract "Amended on 2026-11-15").

## Keys

What each reported key is, who applies it, and what happens with no computer attached. **A change made while no
computer is attached is never reported later**, for every key: it configures the keyboard's own state, and the
computer that links next keeps its own values (consistent with the theme contract's rule for picks).

| key | value | applied by (service) | while the report is pending | no computer attached |
|---|---|---|---|---|
| `theme` | the picked theme id | theme: as `theme.set {"id"}` on the active scope | the pick stays on screen; an activation does not replace it (theme contract) | a built-in is stored in NVS as the neutral-profile theme; an `alt` theme stays until the next activation or restart (theme contract) |
| `power.override` | `{"mode", "for_s"?}` of the last keyboard request; `for_s` recomputed from its end at every send | power (follow-up lane `power-host2`): as `power.override` — the service then sends OVERRIDE, which replaces the keyboard's override with the same one set over the link | the keyboard's override is in effect; an OVERRIDE from the service is applied as usual (it carries the same request) | the override is the keyboard's own: it ends at its time, by the row, by a touch (sleep) or at the next HELLO (`docs/contracts/power/README.md` "Overrides and lost contact") |
| `brightness` | uint 0–100 | power (docs/contracts/gaps1/ "Row 6"): power.set_policy {"policy": {"brightness": value}} | the person's value stays on the screen: a POLICY_SET's `brightness` is not applied until the report is answered (gaps1 "Row 6") | applied and stored on the keyboard (NVS), as today; the next handshake's POLICY_SET replaces it with that computer's slot value when the slot has one (gaps1 "Row 6") |

### Keyboard-wide keys (amended on 2026-11-14, clock contract N3)

Some settings belong to the keyboard itself, the same with every computer, with none and with a computer that has no
MASS80 service (`docs/contracts/clock/README.md` "Keyboard-wide and per-computer settings", K2). For them **the
keyboard is the source of truth**, the one exception to this contract's rule: they are stored on the keyboard (NVS),
read and changed by any computer's service with control GET / SET (IPC `settings.get` / `settings.set`), never carried
by a profile section, a policy or a handshake. A change made on the keyboard is reported with CHANGED like every key
(same slots, retries, outcomes and no-computer rule), only so the computer can show it: the service's handler (the
`time` feature's, clock contract R4) acknowledges `{"ok": true}` without storing or forwarding anything and never
refuses; a service without one answers ERR 4 and the keyboard keeps its value, as for any key.

| key | value | stored on the keyboard | specified in |
|---|---|---|---|
| `clock.h12` | bool: 12-hour time (false = 24-hour) | NVS `clock`/`h12` | `docs/contracts/clock/` |
| `power.unlinked_off_s` | uint: 0 (never) or 60–86400, a multiple of 60; the screen's timer while no computer is linked | NVS `power`/`unl_off_s` | `docs/contracts/clock/` |

A key joins this table only through a contract that makes it keyboard-wide, allocated by the maintainer in
`channel.md` "Keys in v1" like every key.

### Brightness in v1

Superseded by `docs/contracts/gaps1/` "Row 6": the power feature owns brightness; the report is applied to the active
slot and answered ok, `not a brightness`, `could not save` or `refused`.

No service feature owns brightness: `settings.set {"key": "brightness"}` only forwards a value to the device,
which already has it, and there is no scope for it yet (`docs/contracts/GAPS.md`). So the service answers ERR 4
"unknown key", the keyboard keeps its value and shows nothing, and the desktop sees the new level in `status`
(INFO, refreshed every 10 s). The keyboard reports the key anyway, so a later scoped-brightness contract only has to
register a handler for `brightness`; the firmware does not change.

## Reporting a change (device)

### Computer attached

`sd_attached()` is true while the link is live (`appstate_linked()`: a HELLO seen and a frame within the last
15 s) **and** this session's service has not answered CHANGED with ERR 1. The theme contract's "computer
attached" is this.

### Delivery

* **Per-key pending slot.** `sd_changed(key)` (any task) marks the key changed: when attached it records the
  session's `host_id` with the slot and returns true; otherwise it does nothing and returns false, and the caller
  applies its no-computer rule. A slot holds no value: every send asks the key's `encode` callback for the
  **current** value (one CBOR item), so a later change simply replaces an earlier one (**last write wins**);
  `encode` returning false (nothing to report any more, e.g. the override already ended) clears the slot quietly.
* **Sending** (link task, tick): each changed key with no request in flight is sent as CHANGED, at most one in
  flight per key; keys are independent.
* **Answers** apply to the slot only if the key did not change again after that request was sent; otherwise the
  answer is ignored and the newer value is sent at once.

  | answer | the slot | the consumer (`SD_KEY` `outcome`) | on screen |
  |---|---|---|---|
  | `{"ok": true}` | cleared | `SD_OUTCOME_OK` | nothing changes (the normal path brings the service's state) |
  | `{"ok": false, "reason"}`, or ERR 2 (reason `not accepted`) | cleared | `SD_OUTCOME_REJECTED` with the reason: the consumer reverts to the value the normal path last delivered | the toast "<label> failed: <reason>" (`SD_KEY` `.label`; with `.label` NULL the consumer shows its own toast) |
  | ERR 4 | cleared | `SD_OUTCOME_DROPPED` | nothing; the local value stays |
  | ERR 1 | every slot cleared | `SD_OUTCOME_DROPPED` for each | nothing; not attached until the next HELLO |
  | ERR 3, another code, or no answer in 10 s | kept | — | — |

* **Retry** of a kept slot: after a failed attempt (ERR 3, another code, or the 10 s timeout) the next attempt
  follows 5 s later, the one after 10 s later, then 20 s, then every 60 s while attached; each is a new REQ with the
  current value. A new change of the key restarts the schedule.
* **Link lost**: slots are kept with their `host_id`. At the next HELLO — in settings-device's `M80_ON_HELLO`
  hook, so before the profile's activation tick — every CHANGED still in flight is abandoned (an answer that
  arrives later is ignored; the slot counts as not sent), a slot whose `host_id` equals the new session's (both
  present) is sent in the first tick after the HELLO response, and every other slot is cleared with
  `SD_OUTCOME_DROPPED` (a change meant for one computer never goes to another). Outcome callbacks run on the link
  task; called from the HELLO hook they must not send frames.
* Slots live in RAM: a device restart loses them (the change stays applied locally where the key stores it, e.g.
  brightness in NVS).

## Applying a report (service)

* The settings_device feature serves device REQs `(0, 8)` (`Feature::serves`), outside the controller task (it
  spawns, as long hooks must). Each report: decode (ERR 2 naming the key), find the handler registered for the key
  (ERR 4 `"unknown key"`), call `DeviceSettingHandler::apply` with the value, answer `{"ok": true}` on Ok and
  `{"ok": false, "reason"}` on a `Rejection`, cutting the reason to 48 bytes at a character boundary.
* One report at a time, in arrival order (one queue for all keys). The answer is sent as soon as `apply` has
  finished; handlers persist and signal, they do not wait for a sync. **Ordering guarantee for keys delivered as a
  profile section** (`theme`): the report's effect reaches the device only after the report's answer — the answer
  goes out when `apply` returns, and a section change it caused is built no sooner than 200 ms later (profiles
  "Sync", step 4), its COMMIT later still. So an activation that arrives while such a report is pending never
  carries that report's effect, and the keyboard may keep its local value on `ok` and wait for the next delivery
  (theme: "Themes on the keyboard"). Keys delivered over a channel may arrive before the answer (`power.override`:
  the OVERRIDE is sent inside `apply`); their consumers do not shield. A handler whose IPC equivalent talks to the device
  (power: OVERRIDE) waits for that round trip; the device's 10 s timeout covers it, and a retry after a timeout
  re-applies the same value harmlessly.
* Every answered report is kept in the report log (`ipc.md`, last 32 of this service run) and sent as a
  `settings_device` notification.
* "Exactly as the feature's own IPC set would" means: same validation, same persistence, same active scope, same
  notifications, same hand-off to the device (theme: `ProfileSections::changed`; power: OVERRIDE). The handler is
  the owning feature's code, not this feature's.

## Seams

Stubs are committed by the maintainer with the scaffold, before the lanes branch (`docs/contracts/README.md`
"Seams between lanes"); the owning lane keeps the signatures.

### Firmware: rows (owner `settings-device-fw`; consumers `theme-fw`, `power-fw2`)

`firmware/components/settings_device/include/sd_rows.h` (LVGL; the consumer component `REQUIRES settings_device`
and is linked whole-archive):

```c
typedef enum { SD_PAGE_MAIN = 0, SD_PAGE_ABOUT = 1 } sd_page_t;
typedef enum { SD_ROW_SLIDER, SD_ROW_BUTTON, SD_ROW_SWITCH, SD_ROW_LINK, SD_ROW_ACTION, SD_ROW_INFO } sd_row_kind_t;

typedef struct sd_row {
    struct sd_row *next;        /* registry use */
    const char *id;             /* set by the macro; also the dbg.settings name of the row */
    sd_page_t page;
    int order;                  /* ascending within the page, ties by id */
    sd_row_kind_t kind;
    const char *label;          /* "Brightness" */
    const char *caption;        /* optional second line in mono caps ("FOR 1 HOUR"), or NULL */
    const char *glyph;          /* icon name from design/assets/icons/map.json ("sun"), or NULL */
    uint8_t hue;                /* hue index 0-8 of the row icon */
    const char *button;         /* BUTTON / ACTION: the pill text ("Sleep", "Run") */
    /* polled every UI_REFRESH_MS on the LVGL task (cheap; unchanged values cause no redraw): */
    int (*level)(void *ctx);                              /* SLIDER 0-100, SWITCH 0/1 */
    void (*value)(void *ctx, char *buf, size_t n);        /* LINK / INFO: the value at the right, or NULL */
    bool (*enabled)(void *ctx);                           /* NULL = always */
    /* actions, LVGL task: */
    void (*on_level)(void *ctx, int level, bool released); /* SLIDER drag step / release; SWITCH toggle (released true) */
    void (*on_press)(void *ctx);                          /* BUTTON, ACTION */
    void (*build_subpage)(void *ctx, lv_obj_t *body);     /* LINK: fill the sub-page body (448 x 408 at 16, 56); the
                                                             frame, header and Back are the page's */
    void *ctx;
} sd_row_t;

/*   SD_ROW(theme_row, .page = SD_PAGE_MAIN, .order = 400, .kind = SD_ROW_LINK, .label = "Theme",
 *          .glyph = "theme", .hue = 8, .value = theme_row_value, .build_subpage = theme_build_picker);   */
#define SD_ROW(id_, ...)                                                                            \
    static sd_row_t sd_row_##id_;                                                                  \
    M80_REG_CTOR(sd_row_##id_##_ctor) { sd_row_register(&sd_row_##id_); }                         \
    static sd_row_t sd_row_##id_ = { .id = #id_, __VA_ARGS__ }

void sd_row_register(sd_row_t *r);
/** Leave the open sub-page (e.g. right after a pick); LVGL task. */
void sd_subpage_close(void);

typedef enum { SD_TOAST_FINISHED, SD_TOAST_FAILED, SD_TOAST_INFO } sd_toast_kind_t;
/** The design's toast over any page; any task (marshalled to the LVGL task). */
void sd_toast(sd_toast_kind_t kind, const char *text);
```

**Amended on 2026-11-14 (sound contract R4, for the sound wave).** Two functions are added to
`sd_rows.h`:

```c
/** The toast's box is shared with the sound level bar (design level-bar.md): one of them at a time. */
/** Hide a shown toast now (no-op without one). LVGL task. */
void sd_toast_dismiss(void);
/** `hook` runs on the LVGL task right before any toast is shown, so another user of the box leaves it first.
 *  One hook; a second call replaces it; NULL removes it. */
void sd_toast_set_show_hook(void (*hook)(void));
```

Owner settings-device-fw. Both are implemented in `sd_widgets.c` (the toast's show/hide decisions in `sd_toast_q.c`):
dismiss hides the toast on the LVGL task, and the hook is called first when a toast shows, so a toast and the level bar
never overlap. Consumer: sound-fw (`docs/contracts/sound/`, decision S19).

### Firmware: reports (owner `settings-device-fw`; consumers `theme-fw`, `power-fw2`)

`firmware/components/settings_device/include/settings_device.h` (portable C, host-testable):

```c
typedef enum { SD_OUTCOME_OK, SD_OUTCOME_REJECTED, SD_OUTCOME_DROPPED } sd_outcome_t;

typedef struct sd_key {
    struct sd_key *next;        /* registry use */
    const char *id;             /* set by the macro */
    const char *key;            /* wire key, channel.md "Keys in v1" */
    const char *label;          /* toast "<label> failed: <reason>"; NULL = the consumer shows its own */
    /** Write the key's current value as one CBOR item; false = nothing to report (the slot is cleared). Link task. */
    bool (*encode)(void *ctx, m80_cbor_writer_t *w);
    /** The answer to the last report (README "Delivery"); reason is non-NULL for REJECTED. Link task. */
    void (*outcome)(void *ctx, sd_outcome_t o, const char *reason);
    void *ctx;
} sd_key_t;

/*   SD_KEY(theme_key, .key = "theme", .label = "Theme", .encode = theme_encode, .outcome = theme_outcome);  */
#define SD_KEY(id_, ...)                                                                            \
    static sd_key_t sd_key_##id_;                                                                  \
    M80_REG_CTOR(sd_key_##id_##_ctor) { sd_key_register(&sd_key_##id_); }                         \
    static sd_key_t sd_key_##id_ = { .id = #id_, __VA_ARGS__ }

void sd_key_register(sd_key_t *k);
/** The person changed `key` on the keyboard. true = it will be reported (a computer is attached); false = not (the
 *  caller applies its no-computer rule). Any task. */
bool sd_changed(const char *key);
/** A report of `key` is waiting for its answer (sent or not yet sent). Any task. */
bool sd_pending(const char *key);
/** A computer whose service accepts reports is attached (README "Computer attached"). Any task. */
bool sd_attached(void);
```

`dbg.settings` (control GET/SET, diagnostics and the consumers' test hook, owned with the seam): GET →
`{"rows": [text], "open": text | null, "attached": bool, "pending": [text], "sent": uint, "toast": text | null}`
(row ids in page order, the open sub-page's row id, keys with a pending report, CHANGED requests sent since boot,
the toast shown now); SET `{"open": "<row id>"}` opens that LINK row's sub-page, `{"close": true}` closes it; ERR 4
for an unknown row.

**Stub** (maintainer, with the scaffold): both headers as above; `sd_row_register` / `sd_key_register` keep
their lists; no screen is registered (no Settings page appears); `sd_attached` and `sd_changed` return false,
`sd_pending` false; `sd_toast` logs the text; `dbg.settings` works as specified except that `{"open"}` builds the
row's sub-page in a plain full-screen container on `lv_layer_top()` (no page around it), so `theme-fw` can test
its picker before this lane merges.

### Service: handlers (owner `settings-device-host`; consumers `theme-host`, `power-host2`)

`host/crates/m80d/src/features/settings_device/handler.rs`, re-exported from the feature module:

```rust
/// Why the owning feature refused a value; shown on the keyboard as "<what> failed: <reason>".
/// At most 48 bytes of UTF-8 on the wire (the settings_device feature cuts it at a character boundary).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejection(pub String);

pub trait DeviceSettingHandler: Send + Sync + 'static {
    /// The wire key (channel.md "Keys in v1"); one handler per key.
    fn key(&self) -> &'static str;
    /// Apply `value`, set by a person on the keyboard, to this computer's active scope exactly as the feature's
    /// own IPC "set" would (validation, persistence, notifications, hand-off to the device). Ok also when nothing
    /// changed. Must not hold the controller task (it is called from a spawned task).
    fn apply<'a>(
        &'a self,
        h: &'a crate::service::ServiceHandle,
        value: m80_proto::Value,
    ) -> crate::feature::BoxFuture<'a, Result<(), Rejection>>;
}

/// The registry, owned by the settings_device feature.
pub struct DeviceSettings { /* ... */ }

impl DeviceSettings {
    /// Registers a handler (from the owning feature's `start`). Err (and logged) if the key is taken or invalid.
    pub fn register(&self, handler: std::sync::Arc<dyn DeviceSettingHandler>) -> Result<(), String>;
}

/// The settings_device feature's registry, or None if that feature is not part of this service.
pub fn device_settings(h: &crate::service::ServiceHandle) -> Option<std::sync::Arc<DeviceSettings>>;
```

**Stub** (maintainer, with the scaffold): the types and trait above; `DeviceSettings::register` stores
handlers (refusing duplicate keys); the scaffolded `SettingsDeviceFeature` holds an `Arc<DeviceSettings>` and
`device_settings(h)` returns it; it serves no device request yet (a CHANGED is then answered ERR 1 by the core,
which a device treats as an old service). Consumers test their handler by calling `apply` directly.

## Lanes and ownership

| lane | branch | may touch |
|---|---|---|
| firmware | `settings-device-fw` | `firmware/components/settings_device/**` (the Settings screen, main page, sub-page frame, About, the restart confirmation, the Brightness row, the toast, the chip on its header, `SD_ROW` and `SD_KEY` registries, slots, delivery and retry of CHANGED, `dbg.settings`, its `test_host/`), `tests/test_m80fw_settings_device*.py` |
| service | `settings-device-host` | `host/crates/m80d/src/features/settings_device/**` (serving `(0, 8)`, `DeviceSettings`, the report log and topic, IPC), `host/crates/m80-ipc/src/api/settings_device.rs`, `host/crates/m80ctl/src/cmd/settings_device.rs`, `host/tests/settings_device*.rs`, `host/docs/ipc/settings_device.md` |
| ui | — | none in wave 2: the desktop shows a keyboard change through the owning feature's own notification (theme `active`, power `override`) |
| integration | maintainer | this contract, the seam stubs above, the row of method 8 in `docs/protocol/chan-0-control.md`, `tests/crossstack/test_settings_device.py`, the registry lines |

The rows of other features are built by those features' lanes (Theme row: theme-fw; Sleep now, Keep awake, Clear
ghosting and the `power.override` handler: the power follow-up lanes, `docs/contracts/power/README.md`).
Registry lines and stubs: `tools/new-feature.sh settings_device --lanes firmware,service,crossstack` (no
`contract` lane: this directory exists; no `ui` lane), then the seam stubs above, before the lanes branch. No
m80-proto or m80-sim module: the service decodes the payload in its own feature (typed checks in
`host/tests/settings_device*.rs` against `fixtures/vectors.json`), and tests send device requests with
`m80_sim::Sim::request_raw(0, 8, payload)`.

## Acceptance tests

Firmware (host tests under ASan/UBSan with a fake link and clock; emulator with an SD image, the test acting as
the host and answering CHANGED from `fixtures/vectors.json`):
* Registry host tests: rows in (page, order, id) order per page; keys found by name; a second registration of a
  row id or key is reported (`m80_reg_conflicts` style log) and ignored.
* Delivery host tests, one per row of "Delivery": not attached → `sd_changed` false and nothing sent; last write
  wins (three changes while one request is in flight → exactly one more request, with the third value); an answer
  to an older value is ignored; ok / rejected (outcome with the reason; toast "<label> failed: <reason>", none
  for a NULL label) / ERR 2 (`not accepted`) / ERR 4 / ERR 1 (all slots dropped, `sd_attached` false until a HELLO)
  / ERR 3 answered at once every time (attempts at 0, 5, 15, 35, 95, 155 s) and the 10 s timeout (attempts at 0,
  15, 35, 65 s); `encode` false clears quietly; link lost then a
  HELLO with the same `host_id` → sent in the first tick after the response; another `host_id` or none → dropped.
* Emulator: the Settings page is the last pager page; main, About and the restart confirmation match the design's
  geometry; goldens in graphite and paper (reviewed against `design/reference/png/keyboard/settings*.png`); every
  filled area of every Settings frame is a token of the active theme (the seam's audit).
* Emulator: dragging Brightness changes the backlight duty live and sends exactly one CHANGED on release, payload
  equal to `settings_device_changed_brightness_req`; answered with `settings_device_changed_unknown_key_err` → no
  toast, the value stays (and survives a restart, NVS); with no computer attached nothing is sent.
* Emulator: a test-build key answered with `settings_device_changed_rejected_rsp` → its outcome sees `unknown
  theme` and the toast reads "<label> failed: unknown theme" for 5 s; answered with
  `settings_device_changed_old_service_err` → no further CHANGED until the next HELLO.
* Emulator: About shows the firmware version, `NO CARD` without an SD card, `NO COMPUTER` without a link and the
  computer's name with one; Restart → confirmation → "Restart" restarts normally, "Restart in safe mode" ends in
  safe mode, "Cancel" returns; `dbg.settings` as specified.

Service (`cargo test`, against `m80-sim`; fixtures from `fixtures/`):
* Every `settings_device_*` request vector decodes to its key and value; the answers encode byte for byte to the
  response and ERR vectors.
* With a fake handler registered for `theme`: `request_raw(0, 8, …)` with the theme vector's payload calls `apply`
  with `"paper"`; Ok → `{"ok": true}`; `Rejection("unknown theme")` → `{"ok": false, "reason": "unknown theme"}`; a
  60-byte reason is cut to ≤ 48 bytes at a character boundary; no handler for the key → ERR 4 `unknown key`;
  `{"value": 1}` without `key` → ERR 2 `key`; a 300-byte value → ERR 2 `value`.
* Reports are applied one at a time in arrival order (a slow handler delays the next answer, not the order); a
  handler that takes 3 s still gets its answer sent; registering a second handler for a key is refused.
* IPC: `fixtures/ipc_settings_device_get.json`; one `settings_device` notification per answered report, equal to
  `fixtures/ipc_settings_device_notification.json` for the rejected theme report.

Cross-stack (integration): with theme and profiles merged, a pick on the emulated keyboard's Theme page reaches
`theme.get` and comes back as the section (theme contract); with the power follow-up merged, Keep awake on the
keyboard shows as `power.get` `override` `awake` and Cancel on the desktop turns the keyboard's switch off; moving
Brightness on the keyboard → ERR 4 path, and `status` shows the new level within 10 s.
