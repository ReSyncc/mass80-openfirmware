# Trust around actions

A Quick Actions button runs a program or an action on the computer **with the user's permissions**. The design
must make that visible and controllable. The user should never wonder what a button will do or what it did. The same
care applies to the few app actions that destroy data and to writing the keyboard's firmware: they are confirmed, and
nothing else is.

## The editor shows exactly what a button runs

On the desktop Quick Actions editor ([Quick Actions](../screens/desktop/quick-actions.md)), selecting a button shows
in its inspector, in this order:

1. **Name and icon.** What appears on the keyboard (inspector head, Label, Icon, Colour).
2. **Kind and action type.** Push, toggle or folder, then one of the types from `deck.actions`: run a command, open a
   file, app or link, press a hotkey, press a media key, type text, go to a page, several steps, or a type from a
   plugin (named "From <plugin>").
3. **The exact command**, in Geist Mono, unwrapped or wrapped without changes: the program path, every argument, and
   the working folder. No summary, no friendly name instead of the path.
4. **What it can touch**, in the trust note under the action (a `shield` glyph): for a command "Runs as you. It can
   do anything you can do on this computer."; for a hotkey "Presses ⇧⌘M on Studio Mac, as you. The keyboard stores
   only the label and icon; nothing about the action."
5. **Which computer** it runs on: the trust note names it, and the page header's fixed pill says "Studio Mac only".
   Quick Actions are always per computer.

An action is marked **"Not tested"** (a status pill with a `color.warn` dot in the inspector head) until Test has run
once for the action as it is now; changing the action marks it again. The app keeps this mark (no contract stores
it).

## Test control

* A **Test** button in the inspector head runs the action now, on this computer, with `deck.test`, and shows the
  result under the trust note: finished or failed, the first lines of `log` in Geist Mono, and the time the call took
  as the app measured it. The first run clears "Not tested".
* Test uses the same path as a real press. It is not a simulation.
* A destructive-looking command is not blocked, but the editor shows it as typed. Nothing is hidden.

## Activity log

* The desktop shows every run from `deck.log` and the `deck` notification: time, button (mini tile and name), the
  exact action line, and the result, newest first ([List and table](../components/desktop/list-and-table.md), log
  row). The log is per computer, so it does not repeat the computer on each row; the panel says "Every run on
  Studio Mac, newest first."
* It shows the most recent **200 entries** (`deck.log` `{"limit": 200}`).
* It opens in place of the inspector (the "Activity" link under the grid), and the newest runs appear on Overview
  under Recent.
* Result words: "Finished in <n> ms", "Failed: <detail>", "Refused: <reason>" (`deck.log` `ms` and `result`;
  refused presses are listed).
* "Clear log" is a quiet small button with **no confirmation** (it is not on the destructive list below); it calls
  `deck.log_clear`.

## Confirmations

A confirmation dialog ([Dialog](../components/desktop/dialog.md)) is for actions that destroy data the user cannot
get back and for writing the keyboard's firmware, nothing else:

| Action | Page | Confirm button |
|---|---|---|
| Delete a file or folder on the SD card | Files | "Delete" |
| Forget a computer's profile on the keyboard | Computers | "Forget" |
| Uninstall a plugin | Plugins | "Uninstall" |
| Delete a user theme | Theme editor | "Delete" |
| Restart in flash mode | Device | "Restart in flash mode" |
| Replace on import (a user theme with the same id; this computer's profile) | Appearance, Computers | "Replace" |
| Write the keyboard's firmware: an update, a file, a put back, writing it again | Device and the other ways into the [firmware update](../screens/desktop/firmware-update.md) | "Update", "Install", "Install the older version", "Put it back", "Write it again" |

The dialog's title is the question naming the object ("Delete “lanterns.jpg”?"), its body says what happens and
whether it can be undone, and its buttons are Cancel (secondary) then the confirm button, which names the action and
uses the danger style (`color.error` fill, `color.on-error` label). Focus starts on Cancel. The firmware update's
review is the one confirmation whose confirm button is the primary, not danger solid, and the same dialog then
carries the job.

Nothing else asks "are you sure": not Restart, Restart in safe mode, Clear log, Clear finished, removing a Quick
Actions button or page (nothing is sent until Save), saving an edited theme, or a press on the keyboard. A Quick
Actions press never asks for confirmation; the editor is where the user sees and tests what it runs.

## On the keyboard

* The keyboard shows only the icon and, when cells are 80 px or more, the label. It never shows the command.
* A press shows acknowledged ok or failed: for 300 ms a check glyph in `color.ok` or a cross glyph in
  `color.error`. Failure also raises a toast naming the button: "Lock failed: no reply".
* A press while the computer is locked is refused ("<Label> failed: computer locked").
* With no computer the buttons stay in place but take no press; a tap says "<Label> needs the computer".
* A long press never runs a different action than the editor shows.

## What is and is not stored on the keyboard

| Stored on the keyboard | Not stored on the keyboard |
|---|---|
| Button names, icons, hue, layout, folder structure | Commands, arguments, file paths, URLs |
| Button ids | Passwords, tokens, secrets of any kind |
| Last known on or off state | Output of a run, log entries |
| Resolved theme, wallpaper images | The user's files beyond configured images |

A press sends the button id to the computer; the computer looks up and runs the command. A lost or stolen
keyboard therefore reveals no commands.

## Do and don't

* Do show the full command in the editor, always.
* Do confirm exactly the actions in the table above, and name the action on the confirm button.
* Don't add a confirmation to anything else; make it reversible or held until Save instead.
* Don't label a button with a different name than its action, such as "Update" for a delete command, without
  the editor showing the real command next to it.
* Don't run anything from the keyboard when the computer cannot be identified.
* Don't store or display secrets in logs. Mask values the user marks as secret.

## Open points

* Marking a value as secret (for "Type text" or an environment variable) has no field in the deck contract.
* Settled by the Deck contract (`docs/contracts/deck/`), no longer open: imported buttons (marked imported, refused
  "not tested here" until tested, or saved from the editor, on this computer; the editor's "Imported" state is in
  [Quick Actions](../screens/desktop/quick-actions.md)), the run's duration and the refused state (`deck.log` `ms`
  and `result`), and clearing the log (`deck.log_clear`).
