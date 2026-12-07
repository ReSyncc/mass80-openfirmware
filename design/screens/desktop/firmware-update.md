# Firmware update

## Purpose

The flow that writes new firmware to the keyboard from the app: a review that asks for the confirmation, then the job
the MASS80 service runs, stage by stage, in the same dialog, to its result. The same flow installs a file, puts back
the previous firmware and writes the firmware again after an interrupted update. The service runs the job; the app
shows its state (topic `fw`) and asks the person only to confirm, to unplug and plug in when the catch needs it, and
to choose what to do after a failure. It starts on [Device](device.md) (the Keyboard panel head and its More menu),
from the problem banners `fw.recovery` and `fw.unconfirmed` ([Banner](../../components/desktop/banner.md)), and from
the no-keyboard body and the safe-mode banner ([App states](states.md)).

## Layout

One [dialog](../../components/desktop/dialog.md), kind Flow, not a page: the review is a confirmation, and the same
box then carries the job, so the person never loses their place. It opens over whatever page is showing, with the
scrim of every dialog.

Box: 520 wide, padding 24, so the content is 472 wide (the box's 1 px rim is inside the padding). Height from content
with a minimum of 264; at most the window height - 96, then the body scrolls, as in every dialog. The box is anchored
by its top edge, not centred: in every state the top sits where a 348 high box would be centred (y 206 in a 760 high
window), and the box grows or shrinks downward, so the head and title never move when the state changes. A box taller
than 348 (a review with many notes) is centred as other dialogs are. The height changes over `motion.desktop-panel`;
at once with reduced motion. Left-aligned like every dialog.

Reference window 1200 x 760; window coordinates. The box's top is at y 206 in every state up to 348 high.

| Region | x | y | w | h | When the window is resized |
|---|---|---|---|---|---|
| Flow box (top edge) | 340 | 206 | 520 | from content, at least 264 | the top where a 348 high box would be centred; the width never changes |
| Flow box: the review (bundled, `fw-review`) | 340 | 206 | 520 | 304 | as above |
| Flow box: unplug (`fw-unplug`) | 340 | 206 | 520 | 316 | as above |
| Flow box: plug in (`fw-plug-in`) | 340 | 206 | 520 | 336 | as above |
| Flow box: writing (`fw-writing`) and the short result states (`fw-done`) | 340 | 206 | 520 | 264 | as above (the minimum) |
| Flow box: the review of an older file (`fw-review-older`) | 340 | 188 | 520 | 384 | taller than 348, so centred |
| Content | 364 to 836 | | 472 | | |
| Head: icon tile | 364 | 230 | 40 | 40 | |
| Head: title, one line | 416 | 238 | up to 420 (the content edge, 836) | 24 | |
| Body | 364 | 286 | 472 | | |
| Facts (review) | 364 | 286 | 472 | 56 | items at x 364, 485, 606 |
| Notes (review, bundled) | 364 | 362 | 472 | auto | |
| Picture (catch) | 364 | 286 | 472 | 120 | the paragraph at y 422 |
| Progress line (writing) | 364 | 412 | 472 | 20 | the amount at the left, the percentage at the right |
| Progress bar (writing) | 364 | 440 | 472 | 6 | ends 24 above the box bottom (470), where the buttons would be |
| Buttons | right-aligned, the primary ending at 836 | they end 24 above the box bottom | auto | 32 | 12 apart |

Parts, relative to the box:

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Head | 24, 24: a 40 px [icon tile](../../components/desktop/icon-tile.md) in the neutral hue (its fill is `color.raise` in Graphite) with a 20 px glyph, 12 gap, then the title vertically centred on the tile; a two-line title aligns to the tile's top | glyph per state ("Head glyphs" below); title `color.text` | title `type.desktop-emphasis`, `weight.semibold` |
| Body | 16 under the head, 472 wide | `color.text-2`; versions, builds and paths in Geist Mono `color.text` | `type.desktop-body` |
| Picture (the catch only) | the first thing in the body, 472 x 120, then 16, then the paragraph | "The two pictures" below | |
| Facts (review only) | the first thing in the body: three items in a row, 32 apart, an uppercase mono label over a value, 4 between (the Details dialog's facts). The second label is "NEW" when the check's `verdict` is `update` or `same_version`, and "TO INSTALL" for an older version, a put back, a recovery and a `reinstall` | label `color.muted`; value `color.text`; the build under the value `color.muted` | label: uppercase mono label; value Geist Mono `type.desktop-body`; build Geist Mono `type.desktop-caption` |
| The file's name (review of a file) | 8 under the facts ("m80fw.bin") | `color.muted` | Geist Mono `type.desktop-caption` |
| Notes (review only) | 20 under the facts; each a line: 16 px glyph, 8 gap, text; lines 8 apart; a long note wraps under its own text | plain note: glyph and text `color.text-2`; caution note: `warn` glyph in `color.warn`, text `color.text` | as the body |
| Progress (when the job reports `progress`) | pinned to the bottom of the box: in a state with no buttons the bar ends 24 above the box bottom (where the buttons would be); in a state with buttons the bar ends 24 above the buttons. A line with the amount at the left and the percentage at the right, 8 under it the bar, 472 x 6 ([Progress bar](../../components/desktop/progress-bar.md)) | amount `color.muted`; percentage `color.text` | amount Geist Mono `type.desktop-caption` ("1.1 of 2.6 MB"); percentage Geist Mono `type.desktop-body` ("43%") |
| Actions | pinned to the box bottom (24 padding), 32 high: the "Copy details" link at the left when the state has a reason with a detail; buttons right-aligned, 12 apart, the primary last (rightmost) | [Button](../../components/desktop/button.md) | |

Versions ("m80fw 0.3.0", "0.3.0") and builds ("1a2b3c4d-hw") are Geist Mono in the body, the facts, the notes and
captions. In a title ("Starting m80fw 0.3.0…") and in a button's label ("Put back m80fw 0.2.0", "Keep 0.3.0") they
stay in the title's or the label's own face (Geist).

**The two pictures** (`fw-unplug`, `fw-plug-in`). Line drawings in the icon set's manner (2 px strokes, round caps
and joins, no fill but the keyboard's body), one for unplugging and one for plugging in.

| Part | Position and size (px) | Colour |
|---|---|---|
| Panel | the 472 x 120 canvas; corners `radius.desktop-control` | `color.surface-2`, 1 px rim `color.line` |
| Keyboard | at the left: the right-hand end of the keyboard's back edge, a rounded rectangle running off the canvas's left side, with a USB-C port (a small stadium-shaped slot) on its right face | fill `color.raise`; 2 px outline `color.text-2` |
| Plug | at the right: a USB-C plug (a stadium-shaped tip, a rounded body, a cable line running off the canvas's right side) | 2 px `color.text-2` |
| Unplug | the plug about 56 clear of the port; between them an arrow pointing right, away from the keyboard | arrow `color.accent` |
| Plug in | the plug about 20 from the port; an arrow pointing left, into the port | arrow `color.accent` |

The pictures are assets, `design/assets/illustrations/usb-unplug.svg` and `usb-plug-in.svg`, drawn with three classes
(`.ill-body` fill, `.ill-line` stroke, `.ill-accent` stroke) so the app colours them from the tokens above; no colour
is written into the files. They are `aria-hidden`: the title and the paragraph say everything.

## Components used

[Dialog](../../components/desktop/dialog.md) (Flow), [Icon tile](../../components/desktop/icon-tile.md),
[Button](../../components/desktop/button.md) (primary, secondary, link),
[Progress bar](../../components/desktop/progress-bar.md), [Toast](../../components/desktop/toast.md); the problem
banners `fw.recovery` and `fw.unconfirmed` ([Banner](../../components/desktop/banner.md)); the two pictures
(`design/assets/illustrations/`).

## Data and actions

Contract: `docs/contracts/fw-update/` (README "The job", "Outcomes", "Cancel", "What the person sees", "Problems";
`ipc.md` §1 and §3). The app calls the service through the bridge's `fw_*` commands (`fw_status`, `fw_check`,
`fw_start`, `fw_cancel`, `fw_retry`, `fw_dismiss`) and follows the event `m80:fw`, which carries each `fw`
notification's `FwStatus`.

| Shown or done | Service method or notification | Notes |
|---|---|---|
| Whether the flow exists | `fw.status` | `-32601` (an older service without `fw.*`): no flow; Device keeps the caption "Updates from the app are not available yet." (`ipc.md` "Compatibility") |
| Where it starts | `FwStatus.offer`, `bundled`, `previous`, `recovery`, `job`, `keyboard` (`console`, `recorded`) | [Device](device.md) (the Keyboard panel head, the More menu), [App states](states.md) (the no-keyboard body while `recovery` is set, the safe-mode banner in safe mode) |
| Opening a review | `fw.check {"source"}` → `FwCheck` | the `Source` by the control (table below); the dialog opens when `fw.check` answers; until then the control that opened it is disabled (`aria-busy`) |
| Which review | `FwCheck.source`, `verdict` | "Which review" below |
| INSTALLED | `FwCheck.keyboard.fw`, `fw_ver`; `build` under it | "m80fw 0.2.0" / "e82efec3-hw"; left out in the recovery review; "—" in `color.muted` when the installed version is unknown (`verdict` `reinstall`) |
| NEW, or TO INSTALL | `FwCheck.image.project`, `version`; `build` under it | "m80fw 0.3.0" / "1a2b3c4d-hw"; the label by `FwCheck.verdict` and `source`: "NEW" for `update` and `same_version`, "TO INSTALL" for an older version, a put back, a recovery and a `reinstall` |
| KEYBOARD | the product name and `FwCheck.keyboard.device_id` | "MASS 80 · E5F6": the last four hex digits, upper case, as Device's Name and ID |
| The file's name (review of a file) | `FwCheck.image.path` | its last part ("m80fw.bin"), 8 under the facts |
| Notes | `FwCheck.route`, `FwCheck.notes`; the `transfers` topic (`files.transfers`) | "Review notes" below; the app shows them in that table's order, not in the order of `notes` |
| Refusals | `FwCheck.refusals` (`verdict` `refused`); `fw.start`'s `-32010` `refused` with `data.refusals` | each `Reason.text`, then `next` |
| The review's primary (Update, Install, Install the older version, Put it back, Write it again) | `fw.start {"source", "confirm": {"sha256", "device_id", "allow_older"}}` → `{"job_id"}` | `sha256` is `FwCheck.image.sha256`, `device_id` is `FwCheck.keyboard.device_id`, `allow_older` is true when `verdict` is `older`. Both buttons ignore input until it answers; then the dialog follows the job. Errors (`-32010` `data.kind`): `busy` opens the running job's flow; `locked` closes the dialog with the toast; `refused` shows the refused review with `data.refusals` |
| The stage and what the person must do | topic `fw`: `FwJob.stage`, `waiting_for`, `retry_reason`, `cancellable`, `route` | the states table below |
| Progress | `FwJob.progress` (`done`, `total` in bytes) | during `checking` (the installed firmware read back), `writing`, `verifying`; null otherwise ([Progress bar](../../components/desktop/progress-bar.md)) |
| The result | `FwJob.result`: `outcome`, `reason` (`kind`, `text`, `next`, `detail`), `refusals` | the state by `outcome` and `reason.kind`; the words in "Reason kinds: final wording" |
| Versions and builds in titles and bodies | `FwJob.target.version`, `target.build`; `FwJob.from.fw_ver`; `FwStatus.previous.version`; `FwStatus.keyboard.build` | "Starting m80fw 0.3.0…", "Put back m80fw 0.2.0", "Expected 1a2b3c4d-hw. The keyboard reports 9f8e7d6c-hw." |
| Cancel | `fw.cancel {"job_id"}` | shown only while `cancellable`; what follows by stage in "Cancel, by stage". An error: the failed toast "Could not cancel the update: <reason>" and the dialog stays in its state |
| Try again (the catch) | `fw.retry {"job_id"}` | the job leaves `waiting_for` `retry` and runs the catch again (`attempt` + 1). An error: the failed toast "Could not try again: <reason>" |
| Try again (`not_flashed`) | `fw.check` for the job's own source (`FwJob.source`; a file's path is `target.path`), then the review | a new job needs a new confirmation; a new `fw.start` replaces the finished job |
| Write it again (`write_interrupted`) | `fw.check {"source": {"kind": "recovery"}}`, then the recovery review | `FwStatus.recovery` names the keyboard and the image |
| Put back m80fw 0.2.0 (the `stopped` results) | `fw.check {"source": {"kind": "previous"}}`, then its review | shown only while `FwStatus.previous` is not null |
| Done, Close or Keep 0.3.0 on a result | `fw.dismiss {"job_id"}` | the dialog closes; a pending recovery stays (and its banner); after Keep 0.3.0 the `fw.unconfirmed` banner stays until the keyboard confirms a start. An error shows nothing |
| A finished job not dismissed (found at app start, or finished after its flow was closed) | `FwStatus.job` with a `result` | the flow does not open by itself. A result that needs attention shows in [Device](device.md)'s Keyboard panel head as its title with a small secondary "Show", which opens the flow at that result; a result `updated`, `rehearsed` or `cancelled` is dismissed by the app (`fw.dismiss`), when the app showed that job in its flow or found it finished at its own start, without showing anything |
| Close in `restarting` and `confirming` | none | closes the view only; the job finishes by itself |
| Copy details | the shown reason's `detail` (`retry_reason` or `result.reason`) | shown when the detail is not null; a plain report with the reason's `kind`, `text` and `detail` under the rules of [App states](states.md) Copy details (ASCII, one "Label: value" line per fact); toast "Details copied" above the scrim, or the failed toast "Could not copy the details: <message>"; the dialog stays |
| Problems | `status.problems`, topic `problems`: `fw.recovery`, `fw.unconfirmed` | [Banner](../../components/desktop/banner.md) "Problem wording" |

The `Source` each way in sends:

| Control | Where | `Source` |
|---|---|---|
| "Update…" | Device's Keyboard panel head (`offer` `update` or `same_version`) | `{"kind": "bundled"}` |
| "Install from a file…" | Device's More menu | `{"kind": "file", "path"}`: the path the system's open dialog returns; closing that dialog does nothing |
| "Put back m80fw 0.2.0" | Device's More menu; the `stopped` results | `{"kind": "previous"}` |
| "Write it again" | Device's Keyboard panel head while `recovery` is set; `write_interrupted` | `{"kind": "recovery"}` |
| "Update the firmware…" | the safe-mode banner, in safe mode | `{"kind": "bundled"}` |
| "Write the firmware again…" | the no-keyboard body, while `recovery` is set | `{"kind": "recovery"}` |

## States

Buttons are listed left to right; the last is the primary unless marked. "(S)" secondary, "(P)" primary. Examples:
the keyboard MASS 80 · E5F6 runs m80fw 0.2.0 (e82efec3-hw); the app carries m80fw 0.3.0 (1a2b3c4d-hw).

### Head glyphs

| Glyph | Colour | States |
|---|---|---|
| `download` | `color.text-2` | the review (every form but the refused one) and every working state up to verifying: `preparing`, `entering`, `connecting`, `checking`, cancelling, `writing`, `verifying` |
| `usb` | `color.text-2` | the catch (`unplug`, `plug_in`, `retry`) and the replug |
| `restart` | `color.text-2` | `restarting` |
| `timer` | `color.text-2` | `confirming` |
| `check` | `color.ok` | `updated`, `rehearsed` |
| `refused` | `color.off` | "Nothing was changed" (`refused`) and "The firmware was not updated" (`not_flashed`) |
| `alert` | `color.error` | "The firmware was not fully written" (`write_interrupted`) and "This firmware cannot be installed" |
| `warn` | `color.warn` | the `stopped` outcomes |

### States and copy

| State | Title | Body | Buttons |
|---|---|---|---|
| Review, bundled (`fw-review`, route `command`) | "Update the keyboard’s firmware?" | the facts INSTALLED "m80fw 0.2.0" / "e82efec3-hw", NEW "m80fw 0.3.0" / "1a2b3c4d-hw", KEYBOARD "MASS 80 · E5F6"; then the notes | "Cancel" (S), "Update" (P) |
| Review, a file | "Install this firmware file?" | as above; the file's name in Geist Mono caption under the facts | "Cancel" (S), "Install" (P) |
| Review, an older file (`fw-review-older`) | "Install an older firmware?" | as above, the second fact "TO INSTALL" | "Cancel" (S), "Install the older version" (P) |
| Review, put back (always, for the previous firmware) | "Put back m80fw 0.2.0?" | as above, the second fact "TO INSTALL"; the older caution note when it is older | "Cancel" (S), "Put it back" (P) |
| Review, recovery | "Write the firmware again?" | the facts TO INSTALL and KEYBOARD only (nothing is installed) | "Cancel" (S), "Write it again" (P) |
| Review, refused by `fw.check` | "This firmware cannot be installed" | the reason's text, then its next step, as two paragraphs 8 apart; several refusals: a list, one per line | "Close" (S) |
| `preparing` | "Getting ready…" | none | "Cancel" (S) |
| `entering`, route `command` | "Putting the keyboard in flash mode…" | "The keyboard’s screen shows FLASH MODE." | "Cancel" (S) |
| `entering`, route `console` (the keyboard is already in safe mode or flash mode, so its screen may say either) | "Getting ready…" | none | "Cancel" (S) |
| `catch` / `unplug` (`fw-unplug`) | "Unplug the keyboard" | the unplug picture; "Pull the USB cable out of the keyboard and leave it out until this changes." | "Cancel" (S) |
| `catch` / `plug_in` (`fw-plug-in`) | "Plug the keyboard in" | the plug-in picture; "Plug the cable back in now. The app takes over the moment the keyboard appears." | "Cancel" (S) |
| `catch` / `retry`, `catch_lost_race` (`fw-lost-race`) | "The keyboard started too quickly" | "Nothing was changed. Try again. A cable straight into the computer, without a hub or dock, helps." | "Cancel" (S), "Try again" (P) |
| `catch` / `retry`, `catch_never_appeared` | "The keyboard did not appear" | "Check that the cable is plugged into the keyboard and straight into the computer." | "Cancel" (S), "Try again" (P) |
| `catch` / `retry`, `catch_sync_failed` | "The keyboard did not answer" | "Nothing was written. Try again, and unplug and plug in when this asks." | "Cancel" (S), "Try again" (P) |
| `catch` / `retry`, `catch_still_plugged` | "The keyboard is still plugged in" | "Unplug the cable when this asks, then plug it back in." | "Cancel" (S), "Try again" (P) |
| `connecting`, `checking` | "Checking the keyboard…" | none; with `progress` (reading the installed firmware) the progress line and bar | "Cancel" (S) |
| Cancelling (after Cancel in `connecting` or `checking`) | unchanged | "The keyboard restarts with its current firmware." | "Cancelling…", disabled |
| `writing` (`fw-writing`: 43%, "1.1 of 2.6 MB") | "Writing the firmware…" | "Keep the keyboard plugged in and the computer awake. The update goes on if you close the app."; the progress | none |
| `verifying` | "Checking what was written…" | the same paragraph; the progress | none |
| `restarting` | "Restarting the keyboard…" | none | "Close" (S) |
| `restarting` / `replug` | "Unplug the keyboard and plug it in again" | "The firmware is written. The keyboard needs a fresh start." | "Close" (S) |
| `confirming` | "Starting m80fw 0.3.0…" | "The keyboard confirms the new firmware after about 30 seconds." | "Close" (S) |
| `updated` (`fw-done`) | "Updated to m80fw 0.3.0" | "The keyboard is running the new firmware." | "Done" (P) |
| `rehearsed` | "The update route works" | "Nothing was written. The keyboard restarted with m80fw 0.2.0." | "Done" (P) |
| `refused` | "Nothing was changed" | the reason's text and next step; then one line the app adds by the kind: after a refusal found once the port was open (every `refused` kind but `two_consoles` and `console_other`) "The keyboard is restarting with its current firmware."; after `two_consoles` or `console_other` on the route `command`, where no reset was sent and the keyboard waits in flash mode, "To leave flash mode, unplug the keyboard and plug it in again."; otherwise nothing | "Close" (S) |
| `not_flashed` | "The firmware was not updated" | the reason's text and next step | "Close" (S), "Try again" (P). "Try again" sends the job's own source. A file job found at app start has lost its path: the primary then reads "Install from a file…" and opens the file chooser, then the review |
| `not_flashed`, `cancelled` | no dialog: Cancel closes the flow, and a plain toast reads "Update cancelled. Nothing was written." | | |
| `not_flashed`, `cancelled_in_flash_mode` | the dialog stays: "The firmware was not updated" | the reason's next step, since the person must act ("Nothing was written. To leave flash mode, unplug the keyboard and plug it in again.") | as `not_flashed` |
| `write_interrupted` (`fw-interrupted`) | "The firmware was not fully written" | "The keyboard cannot start until it is written again. Nothing else on it was changed, and writing it again always works." | "Close" (S), "Write it again" (P) |
| `stopped` / `not_started` | "The keyboard did not start the new firmware" | "Unplug it and plug it in. If it still does not start, write the firmware again or put back the previous one." | "Close" (S), "Put back m80fw 0.2.0" (S, when one is kept), "Write it again" (P) |
| `stopped` / `unconfirmed` (`fw-unconfirmed`) | "The new firmware restarted by itself" | "m80fw 0.3.0 did not finish starting. You can put back m80fw 0.2.0." | "Keep 0.3.0" (S), "Put back m80fw 0.2.0" (P) |
| `stopped` / `unconfirmed_no_previous` | "The new firmware restarted by itself" | "m80fw 0.3.0 did not finish starting. Unplug the keyboard and plug it in. If it keeps restarting, write the firmware again." | "Close" (S), "Write it again" (P) |
| `stopped` / `other_build` | "The keyboard runs a different build" | "Expected 1a2b3c4d-hw. The keyboard reports 9f8e7d6c-hw." | "Close" (S) |
| `stopped` / `not_confirmed_after_restart` | "The update did not see the firmware start" | "The firmware was written. Connect the keyboard and the app checks it then." | "Close" (S) |
| Start refused, `locked` | no dialog: a plain toast "Unlock the computer to update the firmware" | | |
| Start refused, `busy` | the running job's flow opens | | |

A plain toast is the [toast](../../components/desktop/toast.md)'s information form (`about` glyph, 5 s, no action).

### Which review

The review takes its form from `FwCheck`, the first row that applies:

| `FwCheck` | Review |
|---|---|
| `verdict` `refused` | refused: "This firmware cannot be installed" |
| `source` `recovery` | recovery |
| `source` `previous` | put back, whatever the version: when it is older (`verdict` `older`) the older caution note shows and the confirmation sends `allow_older` |
| `source` `file`, `verdict` `older` | older: "Install an older firmware?" is for a file only (a `bundled` image that is older is refused `bundled_older`) |
| `source` `file` | a file |
| `source` `bundled`, `verdict` `reinstall` (no link and the keyboard already runs this build: from the safe-mode banner) | recovery's form with the INSTALLED fact from the keyboard's record: "Write the firmware again?", "Write it again", and the plain note (`info`) "The keyboard already runs this build. Writing it again replaces it with the same firmware." |
| `source` `bundled` | bundled |

### Review notes

In this order, each shown only when it applies:

| Note | Glyph | Kind | Shown when |
|---|---|---|---|
| "Takes about a minute. The keyboard does nothing else meanwhile, and its screen may go dark." | `clock` | plain | `FwCheck.route` is `command` or `console` |
| "You will unplug the keyboard and plug it back in once, when this asks." | `usb` | plain | `notes` has `catch_route` |
| "Keep the keyboard plugged in until this says Done." | `plug` | plain | always |
| "The keyboard already runs 0.3.0. This is another build of it." | `info` | plain | `notes` has `same_version` |
| "This file did not come with the app." | `warn` | caution | `notes` has `file_source` |
| "m80fw 0.2.0 is older than the installed 0.3.0. The keyboard’s settings may return to their defaults." | `warn` | caution | `notes` has `older` and `settings_may_reset` (they come together) |
| "A file transfer to the keyboard will stop." | `warn` | caution | a transfer is running (`files.transfers`, topic `transfers`) |

`fw-review` shows the route-`command` notes; `fw-review-older` shows both caution notes and the catch note.

### Cancel, by stage

From the contract (README "Cancel"):

| Stage | Cancel | What follows |
|---|---|---|
| `preparing`, `catch` (any `waiting_for`) | allowed; nothing is written | `not_flashed` `cancelled`: the dialog closes and the toast "Update cancelled. Nothing was written." shows |
| `entering` | allowed; nothing is written. The keyboard is not reset: it waits in flash mode (or the safe mode it was in) | `not_flashed` `cancelled_in_flash_mode`: the dialog stays with "The firmware was not updated" and the way out of flash mode |
| `connecting`, `checking` | allowed; the service resets the keyboard, so its installed firmware starts again | the cancelling state until the result, then `cancelled` as above |
| `writing`, `verifying` | refused (`not_cancellable`): no Cancel button. Closing the window or quitting the app does not stop the job | |
| `restarting`, `confirming` | nothing to cancel: "Close" closes the view and the job finishes by itself | |
| `finished` | no Cancel (`bad_state`) | |

Until `fw.cancel` answers, the dialog's buttons ignore input.

### What closes the dialog

* Its buttons: Cancel in the review (nothing is sent); Cancel during the job (`fw.cancel`; the dialog closes with the
  cancelled result, except after `entering`); Close, Done and Keep 0.3.0 on a result (`fw.dismiss`); Close in
  `restarting` and `confirming` (the view only).
* A click on the scrim and Escape close it only in states that have a Close, Cancel or Done button, and act as that
  button. In a state without one (the unconfirmed result: "Keep 0.3.0", "Put back m80fw 0.2.0") they do nothing.
* In writing and verifying nothing closes it, and neither while cancelling.
* The service stops: the dialog closes, as every dialog does ([App states](states.md)).

### Reason kinds: final wording

Every row of `ipc.md` "Reason kinds", with the wording rules applied: no contractions, ’ (U+2019) for every
apostrophe, “ ” around a button's name, no dash used as punctuation. These strings replace the proposals in the
service's table (`features/fw/texts.rs`). The service fills the `{placeholders}` (`fixtures/reason_kinds.json`).
Versions, builds, paths and commands in them (`docs/FIRST-FLASH.md`, `tools/hw`, `firmware/build.sh hw`,
`tools/hw/preflight.sh --manifest`) are drawn in Geist Mono. The flow shows `text`, then `next`.

| kind | text | next |
|---|---|---|
| `no_bundled_image` | This copy of the app carries no firmware. | Install from a file, or use an app that carries firmware. |
| `no_recovery` | There is no interrupted update to finish. | Nothing to do. |
| `no_previous` | No previous firmware is kept for this keyboard. | Nothing to put back. |
| `image_unreadable` | The firmware file cannot be read. | Check the file and choose it again. |
| `image_too_large` | This firmware is larger than the keyboard’s space for it ({max_mb} MB). | Use an m80fw image built for this keyboard. |
| `image_invalid` | This is not a valid firmware image. | Use an m80fw image built with firmware/build.sh hw. |
| `image_chip` | This firmware is for another chip. | Use an m80fw image built for this keyboard. |
| `image_flash_header` | This firmware is set up for another flash chip. | Use an m80fw image built with firmware/build.sh hw. |
| `image_project` | This firmware is not m80fw. | Only m80fw can be installed from the app. The original firmware comes back with the guide (docs/FIRST-FLASH.md). |
| `image_version` | This firmware’s version cannot be read. | Use an m80fw release build. |
| `image_test_build` | This is a test build that crashes on purpose. | Never install it on the keyboard. Build with firmware/build.sh hw. |
| `image_profile` | This firmware is not built for the keyboard (hw profile). | Build with firmware/build.sh hw. |
| `manifest_missing` | The firmware’s manifest ({name}.json) is missing. | Make it with tools/hw/preflight.sh --manifest and keep it next to the image. |
| `manifest_mismatch` | The manifest does not belong to this image ({fields}). | Make the manifest again with tools/hw/preflight.sh --manifest. |
| `image_proto` | This firmware speaks app protocol {image_proto}; this app speaks {proto}. | Use firmware that matches this app. |
| `image_revision` | This firmware does not support the keyboard’s chip (revision {revision}). | Use an m80fw image built for this keyboard. |
| `same_build` | The keyboard already runs this build. | Nothing to do. |
| `older` | This firmware ({version}) is older than the installed one ({installed}). | Confirm the older version to install it. |
| `bundled_older` | This app’s firmware ({version}) is older than the installed one ({installed}). | Nothing to do. The keyboard runs newer firmware. |
| `confirm_mismatch` | The firmware or the keyboard changed since you confirmed. | Review the update again. |
| `stock_firmware` | This keyboard runs its original firmware. | Installing m80fw the first time is done with the step-by-step guide (docs/FIRST-FLASH.md). |
| `two_keyboards` | Two keyboards are connected. | Unplug the other keyboard, then update. |
| `two_consoles` | Another Espressif device is connected. | Unplug it, then update. |
| `no_keyboard` | No keyboard is connected. | Connect the keyboard. |
| `unknown_keyboard` | The app cannot tell which keyboard this is. | Connect it while m80fw runs on it, or use the tools in tools/hw. |
| `console_other` | The flashing port belongs to another device. | Unplug other Espressif devices, then try again. |
| `device_chip` | This is not the keyboard’s chip. | Nothing was written. Unplug other Espressif devices, then try again. |
| `device_mac` | This is not the keyboard you confirmed. | Nothing was written. Connect only that keyboard and review the update again. |
| `device_revision` | The keyboard’s chip revision cannot be used ({revision}). | Nothing was written. Use the tools in tools/hw. |
| `device_flash_size` | The keyboard’s flash is not 8 MB. | Nothing was written. Use the tools in tools/hw. |
| `device_security` | Secure boot or flash encryption is on. | Nothing was written. The app cannot update this keyboard. |
| `boot_region` | The keyboard’s bootloader or partition table is not the one the app knows. | Nothing was written. Use the tools in tools/hw with your backup. |
| `partition_table` | The keyboard’s firmware space is not where the app expects it. | Nothing was written. Use the tools in tools/hw with your backup. |
| `installed_stock` | The keyboard has its original firmware installed. | Nothing was written. Installing m80fw the first time is done with the guide (docs/FIRST-FLASH.md). |
| `installed_unknown` | The keyboard’s installed firmware cannot be read. | Nothing was written. If an update was interrupted, use “Write it again”. Otherwise use the tools in tools/hw. |
| `catch_lost_race` | The keyboard started too quickly. | Nothing was changed. Try again. A cable straight into the computer, without a hub or dock, helps. |
| `catch_never_appeared` | The keyboard did not appear. | Check that the cable is plugged into the keyboard and straight into the computer. |
| `catch_sync_failed` | The keyboard did not answer. | Nothing was written. Try again, and unplug and plug in when this asks. |
| `catch_still_plugged` | The keyboard is still plugged in. | Unplug the cable when this asks, then plug it back in. |
| `cancelled` | You cancelled the update. | Nothing was written. |
| `cancelled_in_flash_mode` | You cancelled the update. | Nothing was written. To leave flash mode, unplug the keyboard and plug it in again. |
| `timed_out` | The update waited 10 minutes for you to try again. | Nothing was written. Unplug the keyboard and plug it in; then try again. |
| `port_busy` | Another program is using the keyboard’s flashing port. | Nothing was written. Close flashing tools (esptool, tools/hw), then try again. |
| `sync_failed` | The keyboard did not answer in download mode. | Nothing was written. Unplug the keyboard and plug it in, then try again. |
| `watchdog` | The keyboard restarted before the update could start. | Nothing was written. Try again. If it happens again, copy the details and report it. |
| `lost` | The connection to the keyboard was lost before anything was written. | Nothing was written. Unplug the keyboard and plug it in, then try again. |
| `ended_before_write` | The update stopped before anything was written (the service ended). | Nothing was written. Unplug the keyboard and plug it in. |
| `write_lost` | The connection was lost while writing. | Write it again. The keyboard cannot start until then, and writing it again always works. |
| `verify_failed` | What was written does not match the firmware. | Write it again, with another cable or port if you can. |
| `ended_while_writing` | The service stopped while writing. | Write it again. The keyboard cannot start until then. |
| `not_started` | The keyboard did not start the new firmware. | Unplug it and plug it in. If it still does not start, write the firmware again or put back the previous one. |
| `other_build` | The keyboard runs build {build}, not {expected}. | Copy the details and report it. |
| `unconfirmed` | The new firmware restarted by itself. | You can put back m80fw {previous}. |
| `unconfirmed_no_previous` | The new firmware restarted by itself. | Unplug it and plug it in. If it keeps restarting, write the firmware again. |
| `not_confirmed_after_restart` | The firmware was written, but the update did not see it start. | Connect the keyboard and the app checks it then. |
| `updated` | Updated to m80fw {version}. | (empty) |
| `rehearsed` | The update route works; nothing was written. | (empty) |

The service's `-32010` messages (`ipc.md` "Errors": `busy`, `locked`, `unavailable`, `not_cancellable`, `bad_state`,
`no_job`) follow the same wording rules as every other string; this spec does not reword them. Where the flow shows
one, it is the <reason> of a failed toast: "Could not cancel the update: <reason>" (`fw.cancel`), "Could not try
again: <reason>" (`fw.retry`). A failed `fw.dismiss` shows nothing. The reason is the error's message as a
fragment (first letter lowered, full stop dropped): `busy` "An update is already running."; `locked` "The computer is
locked."; `unavailable` "This copy of the service cannot update firmware."; `not_cancellable` "It can no longer be
cancelled."; `bad_state` "The update is not waiting for an answer."; `no_job` "There is no such update."; `refused`
the first refusal's text.

## Further states not rendered in the reference

* **The other reviews**: a file (its name under the facts), put back, recovery (no INSTALLED fact), and refused by
  `fw.check` (one refusal: two paragraphs; several: a list). A bundled review of a keyboard whose installed version is
  unknown (`verdict` `reinstall`) shows INSTALLED "—" in `color.muted`, as any absent value, and the second label "TO
  INSTALL".
* **The working states** `preparing`, `entering`, `connecting` and `checking` (with the progress while the installed
  firmware is read back), cancelling, `verifying`, `restarting`, the replug and `confirming`: as the table.
* **The other catch retries** (never appeared, no answer, still plugged in): the lost race's layout with their own
  words.
* **A rehearsal** (`rehearsed`) is started only with `m80ctl fw rehearse`: the app never sends `dry_run`, but it shows
  a running job whoever started it, and so a rehearsal's states too.
* **The other results**: refused, not flashed, cancelled in flash mode, not started, restarted by itself with no
  previous firmware, another build, not confirmed after a restart: as the table.
* **Cancelled**: the dialog closes; the plain toast "Update cancelled. Nothing was written."
* **Locked**: no dialog; the plain toast "Unlock the computer to update the firmware".
* **Busy** (a job runs already, started elsewhere): the running job's flow opens in its state.
* **Copy details**: the toast "Details copied" above the scrim; the dialog stays.
* **Closed while restarting or confirming**: the job finishes by itself; Device's Keyboard panel head shows "Updating
  the firmware…" with "Show progress" until it ends. Then a result that needs attention shows in the head with
  "Show", and a failure that leaves a problem also shows its banner (`fw.unconfirmed`); `updated` is dismissed by the
  app without showing anything.
* **A finished job found at app start**: the flow does not open by itself; the head shows the result's title with
  "Show", or the app dismisses an `updated`, `rehearsed` or `cancelled` result without showing anything (only a job it
  showed or found at its own start: a rehearsal run from the command line while the app is open is left for the
  command line to read).
* **A failed call**: `fw.cancel` shows the failed toast "Could not cancel the update: <reason>", `fw.retry` "Could
  not try again: <reason>"; the dialog keeps its state. A failed `fw.dismiss` shows nothing.
* **The service stops during a job**: the dialog closes as every dialog does ([App states](states.md)), and the job
  ends with the service. When the service is back, `fw.status` carries the result it found in its journal:
  `ended_before_write` (`not_flashed`), `ended_while_writing` (`write_interrupted`, with `fw.recovery` set) or
  `not_confirmed_after_restart` (`stopped`).

## Copy

"Update the keyboard’s firmware?"; "Install this firmware file?"; "Install an older firmware?"; "Put back m80fw
<version>?"; "Write the firmware again?"; "This firmware cannot be installed"; "INSTALLED", "NEW", "TO INSTALL",
"KEYBOARD"; "MASS 80 · <ID>"; "<file name>"; "Takes about a minute. The keyboard does nothing else meanwhile, and
its screen may go dark."; "You will unplug the keyboard and plug it back in once, when this asks."; "Keep the
keyboard plugged in until this says Done."; "The keyboard already runs <version>. This is another build of it.";
"This file did not come with the app."; "m80fw <version> is older than the installed <version>. The keyboard’s
settings may return to their defaults."; "A file transfer to the keyboard will stop."; "Cancel"; "Update";
"Install"; "Install the older version"; "Put it back"; "Write it again"; "Close"; "Getting ready…"; "Putting the
keyboard in flash mode…"; "The keyboard’s screen shows FLASH MODE."; "Unplug the keyboard"; "Pull the USB cable out
of the keyboard and leave it out until this changes."; "Plug the keyboard in"; "Plug the cable back in now. The app
takes over the moment the keyboard appears."; "The keyboard started too quickly"; "Nothing was changed. Try again. A
cable straight into the computer, without a hub or dock, helps."; "The keyboard did not appear"; "Check that the
cable is plugged into the keyboard and straight into the computer."; "The keyboard did not answer"; "Nothing was
written. Try again, and unplug and plug in when this asks."; "The keyboard is still plugged in"; "Unplug the cable
when this asks, then plug it back in."; "Try again"; "Checking the keyboard…"; "The keyboard restarts with its
current firmware."; "Cancelling…"; "Writing the firmware…"; "Keep the keyboard plugged in and the computer awake.
The update goes on if you close the app."; "Checking what was written…"; "<done> of <total> MB" ("1.1 of 2.6 MB");
"<n>%" ("43%"); "Restarting the keyboard…"; "Unplug the keyboard and plug it in again"; "The firmware is written.
The keyboard needs a fresh start."; "Starting m80fw <version>…"; "The keyboard confirms the new firmware after about
30 seconds."; "Updated to m80fw <version>"; "The keyboard is running the new firmware."; "Done"; "The update route
works"; "Nothing was written. The keyboard restarted with m80fw <version>."; "Nothing was changed"; "The keyboard is
restarting with its current firmware."; "The firmware was not updated"; "Update cancelled. Nothing was written.";
"The firmware was not fully written"; "The keyboard cannot start until it is written again. Nothing else on it was
changed, and writing it again always works."; "The keyboard did not start the new firmware"; "Unplug it and plug it
in. If it still does not start, write the firmware again or put back the previous one."; "Put back m80fw <version>";
"The new firmware restarted by itself"; "m80fw <version> did not finish starting. You can put back m80fw
<version>."; "Keep <version>"; "m80fw <version> did not finish starting. Unplug the keyboard and plug it in. If it
keeps restarting, write the firmware again."; "The keyboard runs a different build"; "Expected <build>. The keyboard
reports <build>."; "The update did not see the firmware start"; "The firmware was written. Connect the keyboard and
the app checks it then."; "Unlock the computer to update the firmware"; "Copy details"; "Details copied"; "Could not
copy the details: <message>"; "Could not cancel the update: <reason>"; "Could not try again: <reason>"; "Show"; the
texts and next steps in "Reason kinds: final wording" above.

## Open points

* None. The contract check of 2026-11-15 settled the sources: "Write it again" sends `{"kind": "recovery"}` after
  every result, a `stopped` one included (the service keeps the job's image until the keyboard confirms a start);
  "Try again" after `not_flashed` sends the job's own source.
