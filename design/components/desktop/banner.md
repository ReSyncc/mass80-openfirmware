# Banner, note and steps

## Purpose

Page-wide and inline notices: the safe-mode banner above the panels on Device; the problem banner (the MASS80 service
runs, but something needs attention) and the app's notices (first run, Start at login repaired, an unexpected end
the app recovered from), stacked under the page header; the inline note (a hint with a 16 px glyph), the inline note
and inline warning under a setting row, and the numbered step circle used by banners and checklists.

## Anatomy

**Safe-mode banner**: full content width, above the panels, 16 above the next row. 204 high at 900 wide without the
firmware button.

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Banner | padding 20, gap 16, corners `radius.desktop-panel` | `color.surface`, 1 px rim `color.line` | |
| Icon tile | 0, 0, 40, 40, neutral hue ([Icon tile](icon-tile.md)); 20 px `warn` glyph | glyph `color.warn` | |
| Title | 56, 0, fills, 24 | `color.text` | `type.desktop-emphasis`, `weight.semibold` |
| Body | 4 under the title, wraps | `color.text-2` | `type.desktop-body` |
| Ways | 16 under the body, two equal columns, gap 16 | | |
| Way | padding 12 16, gap 12, corners `radius.desktop-control` | `color.surface-2`, 1 px rim `color.line` | |
| Way title, caption | after the number circle; caption under the title | `color.text`; `color.text-2` | `type.desktop-body` `weight.semibold`; `type.desktop-caption` |
| Firmware button (only while `fw.status.keyboard.console` and `recorded` are both true) | 16 under the ways, left-aligned with them; 32 high | [Button](button.md): secondary "Update the firmware…"; "Write the firmware again…" when the keyboard already runs the build this app carries (`fw.status` `bundled.build` equals `keyboard.build`) | |
| **Number circle** | 24 x 24, round, digit centred; in a step list 2 px higher than its text line | `color.raise`; digit `color.text` | Geist Mono `type.desktop-caption`, `weight.semibold` |
| **Inline note** | full width, gap 8, top-aligned: 16 px glyph (`about`, or `shield` for the trust line), text | glyph `color.muted`; text `color.text-2`; bold words `color.text` `weight.semibold` | `type.desktop-caption` |
| Boxed note | the inline note with padding 12, corners `radius.desktop-control` | `color.surface-2` | |
| **Inline warning** | directly under a setting row, no hairline, padding 0 0 12, gap 8: 16 px `warn` glyph, text | glyph `color.warn`; text `color.text-2` | `type.desktop-caption` |
| **Inline note under a row** | as the inline warning with the `about` glyph; the text wraps (paths and versions in it in Geist Mono); it may end with a link (inline, after the text) or a small button (at the right, centred on the text, 8 after it) | glyph `color.muted`; text `color.text-2` | `type.desktop-caption`; a link in it at caption size |

**Problem banner and notice** (`overview-notices`, `overview-incident`, `state-port-busy`): one compact banner per
problem or notice, in one stack.

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Stack | the first thing in the page body, under the page header (y 104 at 1200 x 760); full content width; banners 8 apart (`space.2`); the page content starts 16 under the last (`space.4`); scrolls with the body | | |
| Banner | at least 56 high; padding 12 16 (`space.3`, `space.4`); gap 12; items centred vertically; corners `radius.desktop-panel`. Reference heights: 66 with one line of detail, 86 with two | `color.surface`, 1 px rim `color.line` | |
| Icon tile | 32 x 32 [icon tile](icon-tile.md), neutral hue, 16 px glyph by severity (below) | glyph per severity | |
| Title | one line, cut with an ellipsis | `color.text` | `type.desktop-body`, `weight.semibold` |
| Detail | under the title, wraps to at most two lines, then cut with an ellipsis; the full detail is the banner's tooltip | `color.text-2` | `type.desktop-body` |
| End slot | at the right, 8 apart: the time (incident only, 8 more before the buttons), then small buttons ([Button](button.md), 28 high) | time `color.muted` | time Geist Mono `type.desktop-caption` |
| More link | under the stack, right-aligned, 8 below the last banner: "2 more on Overview" (pages other than Overview, when more than three apply) | [Button](button.md), link | |

| Severity | Glyph | Glyph colour | Place in the stack |
|---|---|---|---|
| Error (`severity` `error`) | `alert` | `color.error` | first |
| Warning (`warning`) | `warn` | `color.warn` | second |
| Notice (the app's own: first run, repaired, incident) | `about` | `color.muted` | third |
| Info (`info`) | `about` | `color.muted` | last |

Within a severity the service's order holds (newest `since_ms` first, then `id`). Notices follow the warnings because
they are the app's news, not a fault, but they come before infos because they wait for an answer.

Where each shows:

| Page | Problem banners | Notices |
|---|---|---|
| Overview | every problem | first run, repaired, incident |
| Device | errors; problems of the areas `devices`, `time`, `service`, `fw` | none |
| Files | errors; `files` | none |
| Computers | errors; `profile` | none |
| Stats | errors; `stats` | none |
| Appearance, Theme editor, Quick Actions, Plugins, Display & Sleep | errors | none |

`link` problems are all errors, so they show everywhere. An area no page owns (a later contract's) shows on Overview,
and everywhere when it is an error. On every page but Overview at most three banners show, then the link "<n> more
on Overview". `devices.safe_mode` is never shown as a banner where the safe-mode banner is shown (Overview and Device
in safe mode): that banner says more. It is not shown while `fw.status.recovery` is set either: the `fw.recovery` banner says what is wrong. Banners sit above the page's own content, also above the no-keyboard empty state
(which then centres in the space left under the stack) and above the safe-mode banner; never above a service body
(no service, no problems: [App states](../../screens/desktop/states.md)).

Problem actions (`action`, lifecycle `ipc.md` §1), always a small secondary button with the service's `label`:
`open` opens the page `target` (an unknown page: Overview), and is not drawn on the page it would open (so
`fw.recovery` and `fw.unconfirmed` have no "Open Device" on Device); `call` sends `target` with `params` only when
the method is in the problem's own area, else the button is not shown; while it runs the button is disabled with its
label, then a toast says "Done" or "<label> failed: <reason>", where the reason is the contract's toast form of the
error (a lower-case fragment with no full stop, such as "the keyboard did not answer in time"), never a whole
sentence. The app shows that form as it comes and does not change its case: names (USB, MASS80) and paths stay as
written. Where only a sentence exists, the first letter is lowered when the first word is an ordinary word, one
final full stop is dropped, and nothing else changes; `app` runs `restart_service` or opens the logs (`reveal
{"what": "log"}`).

Notices (`ServiceLifecycle.notice`, `incident`; Overview only, while the service runs):

| Notice | Title | Detail | End slot |
|---|---|---|---|
| First run (`login_item_enabled`) | The MASS80 service now starts when you log in | So the keyboard keeps its clock, stats and Quick Actions even when this app is closed. You can change this under Start at login. | "Turn off" (small secondary: `set_login_item {"enabled": false}`, then `ack_notice`), "Keep it on" (small primary: `ack_notice`) |
| Repaired (`login_item_repaired`) | Start at login was updated | This app was moved, so Start at login now starts the service from its new place. | "Dismiss" (small secondary: `ack_notice`) |
| Incident (`incident`, while `running`) | The MASS80 service quit unexpectedly and was restarted | the incident's reason sentence ("The service crashed."); when `at_ms` is null: the sentence, then "It happened while this app was closed." | the local time of `at_ms` ("09:47"), "Show details" (small secondary: the [details dialog](dialog.md) for the incident), "Dismiss" (small quiet: `dismiss_incident`) |

The first-run notice's "Keep it on" is the page's one primary button while it shows (Overview has no other).

Problem wording (the service's `title` and `detail`, lifecycle `fixtures/problems_examples.json`; these strings
replace the proposals there and the link reporter's in `docs/contracts/lifecycle/README.md`; one sentence or two, what is wrong
and what to do):

| id | Title | Detail |
|---|---|---|
| `service.log_file` | The MASS80 service cannot write its log file | <path>: <OS message>. Nothing is logged until the file can be written. |
| `link.port_busy` | Another program is using the keyboard’s port | <port> is open in another program, such as a serial monitor or a flashing tool. Close that program and the keyboard connects by itself. |
| `link.port_denied`, on Linux | No permission to open the keyboard’s port | <port>: permission denied. On Linux, add your user to the dialout group and log in again. |
| `link.port_denied`, on macOS and Windows | No permission to open the keyboard’s port | <port>: permission denied. |
| `link.incompatible`, the keyboard's protocol is higher (firmware newer) | The keyboard’s firmware is newer than this app | The keyboard speaks protocol <n>; this app speaks protocol <m>. Update MASS80 Manager. |
| `link.incompatible`, the keyboard's protocol is lower (firmware older) | The keyboard’s firmware is older than this app | The keyboard speaks protocol <n>; this app speaks protocol <m>. Install newer firmware on the keyboard. |
| `link.incompatible`, any other reason (no protocol number in the refusal, such as a frame limit under 256) | The keyboard’s firmware cannot talk to this app | The connection could not be set up: <message>. Newer firmware on the keyboard may fix it. |
| `devices.safe_mode` | The keyboard is in safe mode or flash mode | Only its own USB port is present (303a:1001), not the normal one. Device shows the ways out. |
| `time.sync_refused` | The keyboard did not accept the time | The keyboard answered: <message>. |
| `files.no_card` | No SD card in the keyboard | Wallpapers, files and plugins need a card. Insert one; nothing else is needed. |
| `files.card_full` | The keyboard’s SD card is almost full | <free> free of <total>. Delete files you no longer need. |
| `profile.sync_failed` | The keyboard did not take this computer’s settings | the error's message, as the service has it |
| `stats.disabled` | Stats are turned off | [stats] enabled = false in <config path>, so the keyboard shows no live stats. |
| `fw.recovery` | The keyboard’s firmware needs to be written again | An update was interrupted while writing. The keyboard cannot start until the firmware is written again. Nothing else on it was changed. |
| `fw.unconfirmed`, after `unconfirmed` | The new firmware did not finish starting | m80fw 0.3.0 restarted by itself. You can put back m80fw 0.2.0 on the Device page. |
| `fw.unconfirmed`, after `unconfirmed_no_previous` | The new firmware did not finish starting | m80fw 0.3.0 restarted by itself. Unplug the keyboard and plug it in. If it keeps restarting, write the firmware again on the Device page. |
| `fw.unconfirmed`, after `not_started` | The new firmware did not finish starting | The keyboard did not start m80fw 0.3.0 after the update. Write it again or put back the previous firmware on the Device page. |

The `fw` problems (firmware update contract, README "Problems"; `fixtures/problem_cases.json`): `fw.recovery` is an
error, `fw.unconfirmed` a warning, and both carry "Open Device"; both show on Device too (area `fw`), where that
action is not drawn. In their details "m80fw 0.3.0" is the job's target and "m80fw 0.2.0" the previous firmware the
service keeps, both in Geist Mono. The flow they lead to: [Firmware update](../../screens/desktop/firmware-update.md).

Placeholders in the link problems (the service's link reporter fills them):

* <port> is the port's path ("/dev/cu.usbmodem1101", "COM5"), or "The keyboard’s port" when the service does not know
  it; the detail then starts with it: "The keyboard’s port is open in another program, …", "The keyboard’s port:
  permission denied."
* <n> is the keyboard's protocol and <m> this app's, from the link's refusal; <message> is the link's own reason
  ("device max_frame 64 is below the minimum of 256"), with no full stop of its own.
* The newer and older `link.incompatible` details share their first sentence, "The keyboard speaks protocol <n>; this
  app speaks protocol <m>." (this app, as in the titles), and the older and other cases name the same fix, newer
  firmware on the keyboard. The banner shows the title and the whole detail, two lines at most and then cut, with the
  full detail as its tooltip; a long <message> can push "Newer firmware on the keyboard may fix it." past the second
  line, and the tooltip still has it. A Recent row on Overview shows the same title and detail cut to one line.
* The older-firmware banner (`link.incompatible`, the keyboard's firmware older) has the action "Open Device" when
  the service offers firmware updates (`fw.status` answers and `bundled` is not null), and no action otherwise; the
  newer and other cases keep the service's "Open Device".

Action labels as the contract proposes: "Open Device", "Open Files", "Open Computers", "Try again".

Banner copy (settled: the app cannot restart the keyboard in safe mode, so both ways are done on the keyboard):

* Title: "The keyboard is in safe mode"
* Body: "<Reason> Quick Actions, stats, files and plugins are paused, and this app cannot change anything until the
  keyboard starts normally."
* Way 1, "Start normally": "Tap Start normally on the keyboard screen. If the next two starts also fail, safe mode
  comes back."
* Way 2, "Write other firmware": "Tap Flash mode on the keyboard, then use a flashing tool. See Restore the original
  firmware below." On Overview, which has no Restore panel, the last sentence is "See Restore the original firmware
  on the Device page."
* Firmware button, after the ways, only when the keyboard's flashing port is on the bus and this computer knows the
  keyboard (`fw.status.keyboard` `console` and `recorded` both true): secondary "Update the firmware…", which opens
  the review of the [firmware update](../../screens/desktop/firmware-update.md). It is the one thing in the banner the
  app does itself.
* Recovery is not safe mode: while `fw.status.recovery` is set the safe-mode banner is not shown, although the chip's
  own port is on the bus. The page takes its no-keyboard form under the `fw.recovery` banner
  ([App states](../../screens/desktop/states.md)).

| Trigger (safe-mode contract) | Reason sentence | Way 1 caption, if different |
|---|---|---|
| 3 failed starts | "The last 3 starts did not finish, so it started with only the basics." | |
| M-Panel removed | "The keyboard reported that its M-Panel was removed when it started. It started with only the basics." | "Tap Start normally on the keyboard screen." |
| Finger held | "A finger was on the screen when it started, so it started with only the basics." | "Take your finger off the screen, then tap Start normally on the keyboard screen." |
| Finger held on Home (the home hold) | "A finger was held on the home screen just after it started, so it restarted with only the basics." | "Tap Start normally on the keyboard screen." |
| Requested | "It was asked to start in safe mode, so it started with only the basics." | "Tap Start normally on the keyboard screen." |
| Unknown | "It started with only the basics." | "Tap Start normally on the keyboard screen." |

The banner shows the reason sentence for the cause when the service provides one, and the generic sentence (the
Unknown row) otherwise. The service does not report the reason yet: in safe mode the keyboard has no link, and the
reason is shown only on the keyboard's own screen. Detecting safe mode at all is an inference from `devices.list`
(the chip's own USB port, VID 303a and PID 1001, with no matching port), also without a contract.

Wording rules for causes: report the cause as the keyboard reported it and give the way out as the choice on the
keyboard screen. Never tell the user to remove, attach or check the M-Panel (the removable frame around the screen,
not the screen itself), and never present removing it as a way into safe mode: the panel check may not work on every
unit. The ways in that the app offers are Restart in safe mode (Device) and, without the app, "plug the keyboard
in, then hold a finger on the screen" (the Device page's Safe mode caption). A finger already resting on the screen
before the plug goes in is not seen, so no wording says to hold the screen while plugging in.

## Tokens used

`color.surface`, `color.surface-2`, `color.raise`, `color.line`, `color.text`, `color.text-2`, `color.muted`,
`color.warn`, `color.error`, `color.accent`, `color.on-accent`, `color.hue-neutral`, `color.hue-neutral-fill`,
`color.hue-neutral-edge`, `radius.desktop-panel`, `radius.desktop-control`, `size.desktop-control-s`,
`type.desktop-emphasis`, `type.desktop-body`, `type.desktop-caption`, `weight.semibold`, `space.1`, `space.2`,
`space.3`, `space.4`, `space.5`.

## States

| State | What changes | Tokens |
|---|---|---|
| Banner shown | the keyboard is detected in safe mode (and `fw.status.recovery` is not set); the Device page shows the banner in place of the Keyboard panel, and its Restart rows are disabled with "Not available in safe mode" | |
| Banner leaves | the link comes back after a normal start; the page returns to its normal layout in one step | |
| Reason known | the matching reason row | |
| Reason unknown | the Unknown row | |
| Problem set | its banner appears in its place in the stack, at once; the content under the stack moves down by its height + 8 | |
| Problem changed (same id, new severity, title, detail or action) | the banner changes in place; it moves when its severity changes | glyph per severity |
| Problem cleared | its banner leaves, at once; the content moves up. Problem banners have no dismiss button: a problem leaves when its condition passes | |
| Problem action running (`call`) | its button disabled with its label (`aria-busy`); then the toast "Done" or "<label> failed: <reason>" | |
| Notice answered | "Keep it on", "Turn off" or "Dismiss": the notice leaves; "Turn off" failing: toast "Could not change Start at login: <reason>" and the notice stays | |
| Incident dismissed | the banner leaves and does not come back for the same run of the service | |
| More than three on a page other than Overview | the first three by the stack's order, then the link "<n> more on Overview" | |
| Hover, focus-visible, pressed, disabled | none: banners, notes, warnings and ways are not controls; their buttons and links have their own states | |

## Behaviour

* Not focusable. A link inside a note (for example "Show") is focusable on its own ([Button](button.md), link). A
  problem banner whose detail is cut is focusable (one tab stop, before its buttons) so its tooltip can be read.
* The ways describe actions on the keyboard; they are not buttons, because the app cannot do them.
* The banner appears and leaves without animation; `prefers-reduced-motion` changes nothing.
* The problem list comes from `status.problems` and then the `problems` notification (each one the whole list); a
  page re-reads it when the service comes back. Problems change at most every 100 ms, so the stack does not flicker.

## Accessibility

* The banner is a `region` labelled by its title; when it appears its title is announced once in a polite live
  region. The ways are an ordered list (the circles are `aria-hidden`).
* The inline warning starts with visually hidden "Warning:", so the glyph is not the only signal; the note's glyph is
  decorative.
* The stack is a list (`role="list"`) named "Problems"; each banner a list item labelled by its title, described by
  its detail; a visually hidden severity word ("Error:", "Warning:") starts the title, so the glyph is not the only
  signal. A newly set error or warning is announced once in a polite live region ("Error: Another program is using
  the keyboard’s port"); infos and notices are not announced.
* `color.text-2` on `color.surface` and `color.surface-2` is not validated (open point in `foundations/colour.md`);
  titles use `color.text`.

## Variants by theme switch

| Switch | Effect |
|---|---|
| `radius` | banner, way and boxed note corners |
| `tile-style` | the banner's icon tile |
| `typeface` | words; the digit in a number circle stays mono |
| `bar-style` | none |

## Do / Don't

* Do give every way out as a step the user can do where they are.
* Do keep notes to one or two lines; put long help in the Restore page.
* Do keep the severity in the glyph and its colour only; the banner's fill and rim are the same for every severity.
* Don't show a button the app cannot honour (no Restart in safe mode).
* Don't use `color.error` for safe mode; it is a protective state, shown in `color.warn`.
* Don't give a problem banner a dismiss button; fix the condition or let it pass.

## Reference

`state-safe-mode` (banner, ways), `device` (inline warning under Flash mode), `stats` (boxed note), `quick-actions`
(trust line with `shield`), `appearance` and `computers` (inline notes), `state-no-keyboard` (number circles),
`overview-notices` (a warning with its action, the first-run notice, an info), `overview-incident` (the incident
banner with its time), `state-port-busy` (an error and an info above the no-keyboard empty state),
`device-service-notes` (an inline warning and an inline note under setting rows), `device-fw-recovery` (the
`fw.recovery` error above the panels, on Device so without "Open Device"). Not rendered: the repaired notice, "<n>
more on Overview", the `fw.unconfirmed` warning, the safe-mode banner's firmware button.
