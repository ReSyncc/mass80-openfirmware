# Dialog

## Purpose

A modal question over a dimmed window: the confirmation before a destructive action, and the few import steps that
need an answer. Only destructive actions and the firmware update get a confirmation; nothing else asks "are you
sure". One dialog only explains instead of asking: Details ("What happened"), the full account of why the MASS80
service is not running. One carries a process: the Flow, the firmware update, whose review is its confirmation and
whose box then shows the job to its result ([Firmware update](../../screens/desktop/firmware-update.md)).

## Anatomy

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Scrim | the whole window (0, 0, window width, height), above sidebar and content | `desktop.scrim` (`color.bg` at 72 %) | |
| Box | 420 wide (520 for a list of problems and for a flow, 640 for Details); height from content, at most window height - 96, then the body scrolls; centred in the window (a flow is anchored by its top edge, below); padding 24 (`space.6`); corners `radius.desktop-panel` | `color.surface`, 1 px rim `color.line`, `shadow.desktop-float` | |
| Head | optional 40 px [icon tile](icon-tile.md) then the title, gap 12 | | |
| Title | the question, one or two lines | `color.text` | `type.desktop-emphasis`, `weight.semibold` |
| Body | 12 under the title (`space.3`) | `color.text-2` | `type.desktop-body` |
| Hint or error line | 8 under the body (`space.2`) | hint `color.muted`; error `color.error` with a 16 px `alert` | `type.desktop-caption` |
| Actions | 24 under the body (`space.6`); right-aligned, 12 apart (`space.3`), 32 high | | |

Reference: "Delete “lanterns.jpg”?" is 420 x 182 at 390, 289 in a 1200 x 760 window; actions at y 414: Cancel
(secondary, 79 wide), Delete (danger solid, 77 wide).

Kinds:

| Kind | Buttons (left to right) | Role |
|---|---|---|
| Confirmation (destructive) | Cancel (secondary), then the action (danger solid: `color.error` fill, `color.on-error` label) | `alertdialog` |
| Problems (import refused) | Close (secondary) only | `alertdialog` |
| Form (rare; when a choice is needed) | Cancel (secondary), then the verb (primary) | `dialog` |
| Details ("What happened") | Copy details, Open logs (secondary) at the left; Close (secondary) at the right | `dialog` |
| Flow (the firmware update) | 520 wide, at least 264 high, anchored by its top edge (below). Per state: Cancel, Close or Done, and the state's own action (primary, last), right-aligned and pinned to the box bottom; the "Copy details" link at the left when the state's reason has a detail; none while writing and verifying. A click on the scrim and Escape act as the state's Close, Cancel or Done button and do nothing in a state without one; nothing closes it while writing and verifying | `dialog` |

**Details** (`state-service-details`): opened by "Show details" in a service body
([App states](../../screens/desktop/states.md)) and on the incident banner ([Banner](banner.md)). 640 wide, 652 high in
the reference (280, 54 in a 1200 x 760 window). Parts, top to bottom:

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Title | "What happened" | `color.text` | `type.desktop-emphasis`, `weight.semibold` |
| Reason | 12 under the title: the reason sentence (`reason.text`) | `color.text-2` | `type.desktop-body` |
| Facts | 16 under the reason, items 32 apart (`space.8`): an uppercase label over a value, 4 between | label `color.muted`; value `color.text` | label: uppercase mono label; value Geist Mono `type.desktop-body` |
| Section label | 20 above, 8 below (`space.5`, `space.2`); a value may sit at its right end (the log's path) | label `color.muted`; path `color.muted` | uppercase mono label; path Geist Mono `type.desktop-caption` |
| Service message | full width; padding 12 16; corners `radius.desktop-control`; line breaks kept, long lines wrap; up to 12 lines, then it scrolls inside | `color.surface-2`, 1 px rim `color.line`; text `color.text-2` | Geist Mono `type.desktop-caption` |
| Log box | full width, 224 high (14 lines); padding 8 12; same look; scrolls inside, newest line last, opened scrolled to the end; a log shorter than the box starts at the top of it | as the service message | Geist Mono `type.desktop-caption` |
| Actions | 24 under the log box: Copy details and Open logs (`file` glyph) at the left, 12 apart; Close at the right | [Button](button.md), secondary | |

| Shown | From (lifecycle `ipc.md` §3) | Wording |
|---|---|---|
| Reason | `reason.text`, or the incident's | the reason sentences of [App states](../../screens/desktop/states.md) |
| WHEN | `since_ms` (the incident's `at_ms`), local time | "10:12" today, "13 Nov, 10:12" before; `at_ms` null: "While this app was closed" |
| EXIT | `reason.exit` | "code 4"; "signal 11 (SIGSEGV)"; Windows: "code 0xC0000005 (access violation)"; the item is left out when there is no exit |
| PROTOCOL (`wrong_api` only) | `service.api_major`, `app.api_major` | "service 2 · this app 1" |
| SERVICE MESSAGE | `reason.detail` | the section is left out when the detail is null |
| LAST LINES OF THE LOG | `service_log {"lines": 50}` → `lines`, `path` (the path with the home folder as "~") | no log file (`exists` false): one line in the box, "The service writes no log file.", in `color.muted`, and Open logs is not shown |

The dialog never grows past the window height - 96: the log box shrinks first (to 112 at least), then the service
message box. No part of it asks for confirmation; nothing here destroys data.

**Flow** (`fw-review`, `fw-writing`, `fw-unplug`, `fw-interrupted` and the other `fw-*` pages): the firmware update.
It opens over whatever page is showing; its review asks for the confirmation, and the same box then follows the job
the MASS80 service runs. Unlike the other kinds it is not centred: its top edge sits where a 348 high box would be
centred (y 206 in a 760 high window) in every state, and the box grows or shrinks downward from there, so the head
and title never move when the state changes. A flow box taller than 348 is centred as other dialogs are. The height
changes over `motion.desktop-panel`, at once with reduced motion. Its head (a 40 px icon tile and the title), body,
pictures, facts, notes, progress line and every state's copy are in
[Firmware update](../../screens/desktop/firmware-update.md).

Standard confirmations (pages quote these; page specs may refine the names):

| Action | Title | Body | Confirm |
|---|---|---|---|
| Delete file | Delete “<name>”? | The file “<name>” will be deleted from the keyboard’s SD card. This cannot be undone. | Delete |
| Delete folder with content | Delete “<name>”? | The folder “<name>” is not empty. Deleting it also deletes everything inside it. This cannot be undone. | Delete |
| Forget profile | Forget “<computer>”? | The keyboard deletes the profile it keeps for <computer>. It comes back the next time that computer connects. | Forget |
| Uninstall plugin | Uninstall <plugin>? | This removes <plugin id> and its files from the keyboard. | Uninstall |
| Delete theme | Delete “<theme>”? | The theme is deleted from this computer and the keyboard. This cannot be undone. If it is in use, Graphite takes its place. | Delete |
| Restart in flash mode | Restart in flash mode? | In flash mode the keyboard does nothing else until you leave it on its screen, write new firmware or unplug it. | Restart in flash mode |
| Replace a theme on import | Replace “<theme>”? | A theme with the same id is already stored. Importing replaces it. This cannot be undone. | Replace |
| Replace this computer’s profile on import | Replace the <computer> profile? | Its Quick Actions and settings are replaced by the ones in “<file>”. This cannot be undone. | Replace |

An empty folder uses the same dialog with the body "The empty folder “<name>” will be deleted from the SD card."
(the wording the Files screen uses today). Every delete confirms.

## Tokens used

`desktop.scrim`, `color.bg`, `color.surface`, `color.surface-2`, `color.raise`, `color.line`, `color.text`,
`color.text-2`, `color.muted`, `color.error`, `color.on-error`, `color.accent`, `color.on-accent`, `color.off`,
`color.ok`, `color.warn`, `color.hue-neutral-fill`, `shadow.desktop-float`, `radius.desktop-panel`,
`radius.desktop-control`, `space.1`, `space.2`, `space.3`, `space.4`,
`space.5`, `space.6`, `space.8`, `type.desktop-emphasis`, `type.desktop-body`, `type.desktop-caption`, `type.mono-s`,
`weight.medium`, `weight.semibold`, `motion.desktop-panel`,
`motion.desktop-ease-enter`, `motion.desktop-ease-leave`.

## States

| State | What changes | Tokens |
|---|---|---|
| Opening | scrim and box fade in over `motion.desktop-panel` with `motion.desktop-ease-enter` | |
| Open | the page under the scrim is inert (no pointer, no focus, hidden from assistive technology) | `desktop.scrim` |
| Busy (the action is running) | confirm label becomes the -ing form ("Deleting…", "Uninstalling…"); both buttons ignore input; Escape and scrim clicks are ignored | |
| Error | the dialog stays open; the error line names what failed ("Could not delete lanterns.jpg: the keyboard is not connected."); buttons return to default | `color.error` |
| Done | the dialog closes; the result shows in the page and, where useful, a toast | |
| Flow: the state changes | the content changes in place; the top edge stays and the height changes downward over `motion.desktop-panel` | `motion.desktop-panel` |
| Closing | fades out over `motion.desktop-panel` with `motion.desktop-ease-leave` | |
| Reduced motion | appears and disappears at once; a flow's height changes at once | |

Buttons inside use their own states ([Button](button.md)); danger solid does not change on hover and presses to
`color.raise` with a `color.error` label.

## Behaviour

* Focus: on open, focus goes to Cancel in a confirmation (never to the destructive button), to the first field in a
  form, to Close in Details, to Cancel in a flow's review. Tab and Shift+Tab are trapped in the dialog. On close,
  focus returns to the control that opened it.
* Flow: the box stays open from the review to the result and changes its content in place with the job's state;
  Escape and a scrim click follow the Kinds table, in place of the Keys and Pointer rules below.
* Details: Copy details puts `service_details` on the clipboard and shows the toast "Details copied" above the
  scrim; the dialog stays open. Open logs shows the log file in Finder or Explorer; the dialog stays open. The log box
  and a long service message scroll with the wheel and, when focused (each is one tab stop), with the arrow keys. While
  the dialog is open the state may change (the service comes back): the dialog stays until it is closed; its content
  does not change.
* Keys: Escape cancels; Enter activates the focused button only (no global Enter-to-confirm for a destructive
  action); in a form, Enter in a field activates the primary.
* Pointer: a click on the scrim cancels, except while busy.
* One dialog at a time; a dialog never opens another dialog. Toasts may still appear above the scrim.
* Non-destructive actions (Restart, Restart in safe mode, Clear log, Clear finished, Remove a Quick Actions button,
  Delete page before Save, Stop and Restart the MASS80 service, turning Start at login off) do not open a dialog.

## Accessibility

* `role="alertdialog"` (confirmation, problems) or `role="dialog"`, `aria-modal="true"`, labelled by the title,
  described by the body. Heard on open: "Delete “lanterns.jpg”?, alert dialog, The file “lanterns.jpg” will be
  deleted from the keyboard’s SD card. This cannot be undone. Cancel, button".
* The error line is a polite live region.
* Flow: `role="dialog"`, labelled by the title; when the job moves to another state its new title is announced once
  in a polite live region. The progress bar is a `progressbar` ([Progress bar](progress-bar.md)).
* Details: the log box is a `log` region named "Last lines of the log"; the service message a region named "Service
  message". Heard on open: "What happened, dialog, The service’s configuration file has a mistake on line 3. Close,
  button".
* Contrast: title `color.text` and body `color.text-2` on `color.surface`; `color.on-error` on `color.error` is not
  validated (open point).

## Variants by theme switch

| Switch | Effect |
|---|---|
| `radius` | box corners 4/12/18; buttons 3/8/12 |
| `typeface` | title and body in Geist or Alexandria |
| `tile-style` | the optional head icon tile only |
| `bar-style` | the flow's progress bar only ([Progress bar](progress-bar.md)) |

## Do / Don't

* Do name the object in the title and the action on the confirm button.
* Do say in the body whether it can be undone.
* Don't use a dialog to report success or for anything that is not destructive. The exceptions are Details, which
  the user opens to read more, and the Flow, which carries the firmware update to its result.
* Don't put the destructive button where focus starts.

## Reference

`files-delete` (scrim, confirmation, danger solid), `state-service-details` (Details: a configuration error, the
service message, the log box scrolled to its end), the Flow's `fw-review`, `fw-review-older`, `fw-writing`,
`fw-unplug`, `fw-plug-in`, `fw-lost-race`, `fw-interrupted`, `fw-unconfirmed` and `fw-done`. The other dialogs are
not rendered.
