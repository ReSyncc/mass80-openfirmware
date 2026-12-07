# Display & Sleep

## Purpose

Sets brightness, when the keyboard screen dims and turns off, and how it avoids burn-in; shows what the screen is
doing now and why it last changed. Brightness, the sleep policy and screen protection are one power policy, shared by
all computers or this computer's own, with one scope ([Scope](../../patterns/scope.md)). When the screen turns off
while no computer is connected is the keyboard's own setting, the same with every computer, and has no scope.

## Layout

Reference window 1200 x 760; window coordinates.

| Region | x | y | w | h | When the window is resized |
|---|---|---|---|---|---|
| Page header | 268 | 24 | 900 | 56 | full content width |
| Scope pill | 1009 | 24 | 159 | 32 | right edge; 995, 173 wide for "Studio Mac only" |
| Scope menu (open) | 888 | 64 | 280 | 146 | 8 under the pill, right edges aligned |
| Body (scroll container) | 268 | 104 | 900 | 632 | content height 760 in Graphite (764 with the "Overrides" pill): the page ends 24 under Without a computer, so the body scrolls by up to 128 |
| Left column | 268 | 104 | 442 | 736 | half the width: Brightness, Sleep, Without a computer |
| Brightness panel | 268 | 104 | 442 | 114 | height from content (118 with the "Overrides" pill) |
| Sleep panel | 268 | 234 | 442 | 440 | height from content |
| Without a computer panel | 268 | 690 | 442 | 150 | height from content: the head with the status pill "This keyboard" (96 x 24, right edge at 689), one setting row 68 high (the caption wraps to two lines; 751 to 819) with the stepper 138 x 32 at 551 |
| Right column | 726 | 104 | 442 | 623 | half the width |
| Now panel | 726 | 104 | 442 | 367 | height from content; history rows inside |
| Screen protection panel | 726 | 487 | 442 | 240 | height from content |

* Grid: two equal columns, gap 16, panels top-aligned. Below a 1040 px window: one column in the order Brightness,
  Sleep, Without a computer, Now, Screen protection.
* Without a computer comes straight after Sleep and before anything about screen protection: it is the same kind of
  timer as Sleep's Turn off after, for the time no computer is connected, so it reads next to it. It is outside the
  power policy and its scope, so it is a panel of its own whose head carries the pill "This keyboard" where the other
  panels carry their scope notes. Unscrolled (`display-sleep`) only its head shows, at the body's bottom edge
  (y 711 to 735), which says there is more below; `display-sleep-unlinked` is the page scrolled to the end.
* From 1040 to 1199 the columns are 362 to 441 wide; setting rows whose label and control do not fit put the
  control under the label ([List and table](../../components/desktop/list-and-table.md), "Narrow panels").

## Components used

[Page header](../../components/desktop/page-header.md), [Scope control](../../components/desktop/scope-control.md),
[Menu](../../components/desktop/menu.md), [Panel](../../components/desktop/panel.md),
[Slider](../../components/desktop/slider.md), [Stepper](../../components/desktop/stepper.md),
[Segmented control](../../components/desktop/segmented-control.md), [Switch](../../components/desktop/switch.md),
[List and table](../../components/desktop/list-and-table.md) (setting rows, history rows),
[Status pill](../../components/desktop/status-pill.md), [Button](../../components/desktop/button.md),
[Icon tile](../../components/desktop/icon-tile.md) (status dot), [Toast](../../components/desktop/toast.md).

## Data and actions

| Shown or done | Service method or notification | Notes |
|---|---|---|
| Brightness slider, readout | `power.get` `policy.brightness`; `power.set_policy` `{"policy": {"brightness"}}` (0 to 100) | sent 250 ms after the last change and on release; while the slot's `brightness` is null the slider shows `status` `link.device.status.brightness` and the first move sets it; a service whose `policy` has no `brightness` member at all: `settings.set` `{"key": "brightness", "value"}` as before |
| Brightness per scope | the power policy's scope (same as the rows below) | a change made on the keyboard updates the slot in effect and arrives as the `power` notification `{"policy", "scope"}` |
| Dim after, Turn off after, Dim level, When the computer locks, Wake on touch, Stay awake after a touch, Always-on clock | `power.get` `policy`; `power.set_policy` `{"policy"}` | keys `dim_after_s`, `off_after_s`, `dim_level`, `on_lock` (`off`, `dim`, `stay`), `wake_on_touch`, `touch_awake_s`, `always_on_clock`; changes batch and send 500 ms after the last edit |
| Pixel shift, Static content limit | same, `pixel_shift`, `static_limit_s` | same scope as the sleep policy |
| Clear ghosting (small secondary, `ghosting` glyph) | `power.refresh` → `{}` | enabled while linked and `display.state` is `on`; disabled otherwise with the tooltip "Wake the keyboard first"; reads "Clearing…" for 2 s after the answer (the pass runs on the keyboard); errors below |
| Scope view and notes | `power.get` `scope`, `slot`; `power.set_policy` `{"policy": {}, "scope"}` to switch | see "Scope on this page" |
| Now: state, since, reason, user | `power.get` `display`, `user`, `override`; topic `power` | wording as on Overview |
| Sleep now (`moon` glyph) | `power.override` `{"mode": "sleep"}` | |
| Keep awake for 1 hour (`awake` glyph) | `power.override` `{"mode": "awake", "for_s": 3600}` | |
| Cancel an override | `power.override` `{"mode": "none"}` | |
| Why did it sleep? | `power.history` → `events` (`state`, `why`, `t_ms`), newest first | the four newest; "Show more" lists up to 32 in the panel |
| Turn off the screen after (Without a computer) | `settings.get {"key": "power.unlinked_off_s"}` → seconds, 0 for never; `settings.set {"key": "power.unlinked_off_s", "value"}`; a change made on the keyboard arrives as the `settings_device` notification (`key` `power.unlinked_off_s`, `value`) | the keyboard's own value (clock contract K2), the same in every view of the page. A [stepper](../../components/desktop/stepper.md) like the page's other timers; its rungs are the keyboard's five choices: "5 min" (300), "15 min" (900), "30 min" (1800, the default), "1 h" (3600), "Never" (0, the top rung). A value set elsewhere that is not a rung shows as itself ("10 min" for 600) and minus and plus go to the rungs either side; a typed value is whole minutes from 1 min to 24 h (the contract's 60 to 86400, multiples of 60). Sent 500 ms after the last change, as the policy is; the notification updates the stepper in place |
| Pill "This keyboard" (Without a computer head) | none | a plain [status pill](../../components/desktop/status-pill.md), never a scope note; tooltip "Kept on the keyboard, the same with every computer." |

Clear ghosting errors: `-32001` with `device_msg` `busy`: toast "Clearing is already running"; `-32001` `display not
on` (the screen went dark between the click and the call): toast "Wake the keyboard first"; `-32003` (a firmware
that cannot clear ghosting, or no `power`): the button is disabled with the tooltip "Not available yet"; `-32000`,
`-32002`: toast "Could not clear ghosting: <reason>".

Scope on this page. Brightness, Sleep and Screen protection are one power policy with one active scope: the three
panel heads carry the same pill, and the action that goes with it ("Show", "Use all computers") sits once, on the
Brightness panel head.

| Page view | Power scope in effect | Panel heads | What an edit does |
|---|---|---|---|
| All computers | global | none | `power.set_policy` `{"policy"}` |
| All computers | this computer | "STUDIO MAC DIFFERS" on all three, "Show" on Brightness | the panels show and edit the shared values: `power.get {"slot": "global"}`, `power.set_policy {"policy", "slot": "global"}` (sent only when `power.get` reported `slot`); with an older service, the interim form: the rows are replaced by "Studio Mac uses its own settings, so the shared ones are not shown here." |
| Studio Mac only | this computer | "Overrides all computers" on all three, "Use all computers" on Brightness | `power.set_policy` `{"policy"}`; "Use all computers" sends `{"policy": {}, "scope": "global"}` |
| Studio Mac only | global | "Same as all computers" on all three | the first edit sends `{"policy": <changed keys>, "scope": "this_computer"}`; the this-computer slot starts as a copy of the shared one |

Without a computer has no scope: in every view its head carries "This keyboard" and it shows and edits the
keyboard's value. The time it sets applies only while no computer is linked; while one is, that computer's Sleep
settings apply (clock contract K3).

## States

| State | What shows |
|---|---|
| Loading | panel heads drawn; controls disabled and empty; "Loading…" after 300 ms |
| Saving | page save pill in the header, left of the scope pill: "Saving…", then "Saved" with an ok dot for 2 s |
| Could not save | pill "Could not save" (error dot); a `-32602` with `data.key` puts the message under that row's control in `color.error` and keeps the other keys; other failures: toast "Could not save sleep settings: <reason>". Without a computer: a failed `settings.set` gives the same toast and the stepper returns to the keyboard's value |
| Validation (before sending) | Turn off after shorter than Dim after: hint "Never shorter than the dim time" turns `color.error` and the value is not sent; out of range: "Use <min> to <max>." (Turn off the screen after: "Use 1 min to 24 h.", also for a value that is not whole minutes) |
| No keyboard | the policy stays editable, brightness included (the service sends it when the keyboard connects); the override buttons and Clear ghosting are disabled (Clear ghosting with the tooltip "Wake the keyboard first"); Now reads "Not connected" and "The keyboard is not connected."; history: "History appears when the keyboard is connected." Without a computer is stored on the keyboard, so it cannot be changed: the panel's unavailable state ([Panel](../../components/desktop/panel.md)): the stepper disabled with the value last read (blank if none was read), the row label in `color.muted`, and the caption "Connect the keyboard to change this" in the head, before the pill |
| Firmware without the setting | `settings.get` answers `-32001` with `device_code` 4 (a firmware before the clock contract): the stepper is disabled and blank, with the tooltip "Not available yet", as Clear ghosting on a firmware without it |
| Screen not on (dim, off, ambient) | Clear ghosting disabled with the tooltip "Wake the keyboard first" |
| Service not running | the body is the service body of its state ([App states](states.md)); the scope pill is hidden |
| Safe mode | as no keyboard |
| Display state unknown (`display` null while linked) | Now reads "The keyboard has not reported its screen state yet." |

## Further states not rendered in the reference

* **Override running, keep awake.** Now: the state line stays "On"; the sentence reads "Kept awake for another
  42 min. The screen follows the settings again at 11:42." (`until_ms`); with no end: "Kept awake until you cancel.".
  The two buttons are replaced by "Cancel" (secondary, no glyph; the `awake` glyph goes). The countdown is Geist Mono and updates
  every minute; at the end the panel returns to normal without a reload.
* **Override running, sleep now.** "Off" with "Asleep until the next touch or activity on the computer." and "Cancel".
* **Ambient.** State line "Ambient clock", dot `color.off`; reason from `why` (`static_watchdog`: "The picture had not
  changed for too long, so the screen protector took over.").
* **Always-on clock on.** The Turn off after row's caption becomes "Then the dim clock shows instead".
* **Wake on touch off.** The Stay awake after a touch row is disabled with the caption "Only when wake on touch is on".
* **Scope menu open** (`display-sleep-scope`): items "All computers" and "Studio Mac only" with captions; choosing
  one changes only the view.
* **Without a computer, a value set elsewhere** (`m80ctl settings set power.unlinked_off_s 600`, or another
  computer's app): the stepper reads "10 min"; minus goes to "5 min", plus to "15 min". The keyboard's own Screen off
  page marks none of its five choices then.
* **Without a computer, keyboard not connected**: the unavailable state in States above.

## Copy

"Display & Sleep"; "Brightness, when the screen dims and sleeps, and how it avoids burn-in."; "All computers";
"Studio Mac only"; "Brightness"; "55%"; "STUDIO MAC DIFFERS"; "Show"; "Overrides all computers"; "Use all
computers"; "Same as all computers"; "Sleep"; "Dim after"; "No activity on the computer or the screen"; "Turn off
after"; "Never shorter than the dim time"; "Dim level"; "When the computer locks"; "Turn off", "Dim", "Stay on";
"Wake on touch"; "The first touch only wakes the screen"; "Stay awake after a touch"; "Always-on clock"; "A dim
clock that moves, instead of turning off"; "Now"; "On"; "since 09:12 · 1 h 29 min"; "You are using the computer. No
override is on."; "Sleep now"; "Keep awake for 1 hour"; "Cancel"; "Why did it sleep?"; "Show more"; "Screen
protection"; "Pixel shift"; "Moves the picture a few pixels now and then"; "Static content limit"; "Then the ambient
clock takes over"; "Ghosting"; "Clear ghosting"; "Clears faint leftover images in 2 seconds"; "Without a computer";
"This keyboard"; "Kept on the keyboard, the same with every computer."; "Turn off the screen after"; "While no
computer with the MASS80 service is connected. Touch still wakes it."; "5 min", "15 min", "30 min", "1 h", "Never";
"Use 1 min to 24 h."; "Connect the keyboard to change this"; "Clearing…"; "Wake the keyboard first";
"Clearing is already running"; "Could not clear ghosting: <reason>"; "Not available yet"; "Studio Mac uses its own
settings, so the shared ones are not shown here."; "The shared value, for
every computer without its own"; "Only while the keyboard is connected to Studio Mac". History sentences: the `why`
wording in `host/ui/src/features/power/policy.ts` ("The screen was touched.", "The computer is locked.", "The idle
timer ran out.", "You are using the computer.").

## Open points

* None from the contracts: brightness per scope, the shared slot and Clear ghosting are settled by the gaps1 contract
  (rows 6, 7 and 9).
* Without a computer, the screen also dims before it turns off (a minute before, or halfway for 1 min; clock
  contract C10). The caption does not say so; the panel has room for a second line if it should.
