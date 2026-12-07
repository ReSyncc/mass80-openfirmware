# Wording

Plain words, short sentences, no jargon. The keyboard shows few words, so each one counts.

## Names the user sees

| Say | Not | Notes |
|---|---|---|
| Quick Actions | Deck | Code and contracts keep `deck`. The word never appears on screen |
| computer | host, PC, machine | "Studio Mac" is the computer's name |
| keyboard | device, MASS80 unit | "Restart keyboard" |
| the MASS80 service | daemon, helper, agent, m80d | The desktop background program: "the MASS80 service" at first mention, "the service" after |
| theme | skin, colour scheme | |
| button | tile, key | In Quick Actions, a "button". "Tile" is a design word only |
| folder | page, group | |
| plugin | extension, addon | |
| sleep | standby | |
| safe mode | recovery mode | |
| link | connection, session | Use only if needed |

On the keyboard, refer to the computer rather than the program ("Quick Actions come from the computer"). When the
program must be named, say "the MASS80 service".

## Case

* Words are sentence case: "Keep awake", "Restart in safe mode".
* Labels are uppercase mono (`type.mono-s`): "CPU", "FOR 1 HOUR", "TAKES 2 SECONDS". Uppercase labels are short
  descriptors, units or names; never a sentence longer than one line, except the two-line consequence on a
  confirmation page.
* The computer name is shown uppercase in the chip, which is a mono label ("STUDIO MAC"), and as written where it
  is a value in a row (About: "Studio Mac").
* Buttons are sentence case, verb first: "Restart", "Cancel", "Run", "Sleep". Not "OK" unless nothing better
  exists.
* Units are standard: "%", "GB", "KB/s", "MB/s". In an uppercase label they are uppercase with it ("OF 32 GB",
  "3.20 GHZ").

## Honest labels

A label says what is measured and nothing else.

* "GPU active", not "GPU", when the number is activity, not load or memory.
* "Storage 12.4 of 29.7 GB", not "Storage 41 %" alone.
* "Network" shows the real up and down rates.
* Do not round to look better. Do not show a value you do not have.

## Absent data and errors

* Absent: show the long dash glyph (U+2014) and keep the label; the note says "NOT AVAILABLE".
* Stale: keep the last value; the note says "NO DATA 12 S".
* No computer: the chip says "NO COMPUTER". An empty page says "No computer connected", then one uppercase line
  saying where the content comes from: "QUICK ACTIONS COME FROM THE COMPUTER".
* Quick Actions with the computer away but its buttons known: the grid stays and a tap on a sleeping button says
  "<button> needs the computer" (information toast). With a computer attached and no buttons: "No Quick Actions
  yet", then "ADD BUTTONS IN THE APP".
* Service not running (desktop): a title that names the state, such as "The MASS80 service is stopped." or "The
  MASS80 service did not start.", the reason in one sentence, then a button: "Start the service" or "Try again".
  Every state's strings are in `screens/desktop/states.md`.
* No keyboard (desktop): "No keyboard found", then the numbered checks and "Check USB ports".
* Safe mode (desktop): "The keyboard is in safe mode", a reason sentence, then the two ways out as steps done on the
  keyboard ("Start normally", "Write other firmware"). Controls the app cannot use say "Not available in safe mode".
* Could not load (desktop panel): "Could not load <what>: <reason>." with "Try again".
* Failed action (toast): "<button> failed: <reason>", for example "Mute failed: no reply" (no answer within
  5 s) or "Mute failed: computer locked". The reasons: "Toast reasons (keyboard)" below.
* Finished action (toast): "<what> finished" ("Deploy finished"), only for a run that took longer than 2 s; or a
  past participle ("Saved").
* Say what happened, then what to do. One sentence each.
* No blame. Not "You entered a bad path". Use "That path does not exist."
* No codes or stack traces on the keyboard. The desktop may show a detail line in mono, folded by default.
* No exclamation marks. No "Oops", "Sorry", "Whoops".
* Do not say "error occurred". Say what failed.

## Toast reasons (keyboard)

The reason in "<Label> failed: <reason>" is a fragment the computer sends and the keyboard draws as given. Rules:

* Lower case, no full stop, no code, no signal name. It completes the sentence "<Label> failed: ".
* It says what is wrong, in the fewest plain words. The app's activity list holds the detail (the code, the step,
  the system's own message).
* A reason of ours is at most 190 px in `type.text-m` (about 18 characters), so the label always keeps at least
  126 px. How the line shares its 384 px: [Toast](../components/keyboard/toast.md), "Room".
* Latin-1 only; any other character is drawn as "?".

Settings (the labels "Theme", "Keep awake", "Sleep now"):

| Reason | When |
|---|---|
| "not accepted" | the computer or the keyboard turned the change down and gave no cause; also the fallback for any cause without wording |
| "no reply" | no answer within 5 s, or the link was lost |
| "unknown theme" | the theme is not one the computer has, or the id is not a theme's |
| "theme needs fixing" | the theme has an error the app must fix first |
| "could not save" | the computer could not store the change |
| "not supported" | the computer does not know this change (an older or newer app). A change it knows, with a value it turns down, is "not accepted" |

Sound (the labels "Volume", "Mute", "Unmute", "Mic mute", "Mic unmute"):

| Reason | When |
|---|---|
| "no volume control" | the computer cannot set this output's level |
| "no mute control" | the computer cannot mute this output, or this microphone |
| "no microphone" | the computer has no microphone |
| "no output" | the computer has no sound output |
| "turned off in app" | sound controls are switched off for this computer in the app. Not "sound is off", which reads as muted |
| "not supported" | this computer cannot do it |
| "not accepted" | the computer turned the change down and gave no cause |
| "no reply" | no answer within 1 s |

Quick Actions (the label is the button's, or "Button"):

| Reason | When |
|---|---|
| "not configured" | the button has no action set up |
| "no action" | the button's action is empty |
| "not tested here" | the action has not been tested on this computer yet |
| "computer locked" | the computer is locked |
| "still running" | the last run of this button has not finished |
| "not available" | the action cannot be used right now |
| "program error" | the program ran and reported an error (its code is in the app) |
| "was stopped" | the program was ended from outside |
| "program not found" | the program does not exist |
| "program cannot run" | the program exists and cannot be started |
| "unsafe argument" | an argument cannot be passed to the program safely |
| "needs permission" | the computer has not allowed the app to do this (macOS Accessibility) |
| "not supported here" | this computer cannot do this kind of action |
| "no keyboard" | the action needs the keyboard and it was not there |
| "cannot open <target>" | the file, folder or address did not open; the target is the person's own text |

A failure in one step of a longer action uses the step's own reason, without the step number. A reason that is not
ours (the system's message when a program cannot start, a plugin's own detail) is sent as it is and cut by the
room rule. A failure with no reason at all reads "<Label> failed".

## Confirmations

Keyboard: full page, one question in `type.text-m`, up to two lines of consequence in uppercase mono, a primary verb
button, an optional secondary button, then "Cancel". Example: "Restart keyboard?" / "THE SCREEN GOES DARK FOR A FEW
SECONDS." "YOUR SETTINGS ARE KEPT." / "Restart" / "Restart in safe mode" / "Cancel". The button repeats the verb
in the question.

Desktop: a dialog, only for actions that destroy data and for writing the keyboard's firmware
([Trust](../patterns/trust.md), Confirmations); nothing else is confirmed. Title: the question naming the object,
"Delete “lanterns.jpg”?". Body: what happens, then "This cannot be undone." when true. Buttons: "Cancel", then the
action's own verb ("Delete", "Forget", "Uninstall", "Replace", "Restart in flash mode"; for the firmware "Update",
"Install", "Put it back", "Write it again"), never "OK" or "Yes". Names of files and themes go in curly quotes;
plugin and computer names do not.

## Desktop words

| Say | Where |
|---|---|
| "All computers", "<Computer name> only" ("Studio Mac only") | the scope pill and its menu |
| "STUDIO MAC DIFFERS" (uppercase status pill) and "Show" | a shared view where this computer has its own value; it names the computer, never counts computers |
| "Overrides all computers", "Use all computers", "Same as all computers" | the "<Computer name> only" view |
| "Saving…", "Saved", "Could not save" | the page save pill for changes that save by themselves |
| "Not saved" | pages with a Save button (theme editor, Quick Actions) while there are unsaved changes |
| "Loading…" | a panel still waiting after 300 ms |
| "Connecting to the MASS80 service" | before the app reaches the service |
| "Show in Finder" (macOS), "Show in Explorer" (Windows) | toast action after an export or download |
| "Not available yet" | tooltip on a control whose service method does not exist yet |
| "This keyboard" (status pill), tooltip "Kept on the keyboard, the same with every computer." | a setting kept on the keyboard itself (12 or 24 hour time, screen off without a computer), never a scope word |
| "Synced 10:12", "Synced 12 Nov", "Kept by the keyboard since its restart", "Not set" | the keyboard's clock on Device |

* The desktop uses sentence case for titles, labels, buttons and pills, and uppercase mono only for labels such as
  "STORAGE", table headers and the DIFFERS pill.
* A desktop toast that is one short sentence has no full stop ("Deleted lanterns.jpg", "Could not delete
  lanterns.jpg: the keyboard is not connected"); a toast of two sentences keeps both full stops.
* Keyboard shortcuts on macOS use the symbols in the system's order, Control, Option, Shift, Command: "⇧⌘M". On
  Windows: "Ctrl+Shift+M".
* No contractions, here or on the keyboard: "cannot", "is not", "does not", "did not", "was not". On the desktop an
  apostrophe is ’ (U+2019): "keyboard’s"; a button's name quoted in a sentence takes “ ”: use “Write it again”.
* No dash used as punctuation: write two sentences instead. A title that names a process ends with "…" (U+2026):
  "Writing the firmware…".

## Numbers and time

* Time on the keyboard follows the keyboard's own 12 or 24 hour setting, the same with every computer: "09:41"
  (24 hour), "9:41" (12 hour, no AM or PM on the clock).
* Dates: "THU 12 NOV" (compact) and "THURSDAY 12 NOVEMBER" (Home with no widget). The ambient clock shows no date.
* Durations: "1:42" for playback, "FOR 1 HOUR" for settings, "NO DATA 12 S" for staleness. A measured drift on the
  desktop: "Drifted 1.8 s in 3 days" (seconds to one decimal, whole days, "1 day").
* Elapsed time on the desktop (running for, uptime, "<time> ago"): the two largest units, a space between number
  and unit and between the parts: "45 s", "12 min", "3 h 12 min", "2 d 3 h". Never "3h 12m". A zero second part is
  left out ("3 h").
* A length of time in a setting on the desktop (a value, a step, a range) uses the same units but stops at hours:
  "5 min", "1 h", "1 h 30 min", "24 h". Never days: "Use 1 min to 24 h.", not "to 1 d".
* No space between a number and "%" or "°" ("70%", "45°"); one space before other units ("7.9 GB" in prose,
  "12.4 OF 29.7 GB").
* Sizes, on the keyboard and in the app. Storage and files (the SD card, a file, a transfer, the firmware image)
  are decimal: 1 KB is 1,000 bytes, 1 GB is 10^9, as the card's label and the computer's file manager count them.
  Memory (the computer's RAM and GPU memory, the keyboard's free memory) is binary: 1 GB is 2^30 bytes, as memory
  is sold. Both are written "KB", "MB", "GB"; never "KiB", "MiB" or "GiB". One decimal for MB and GB.

## Do and don't

* Do prefer the user's own words ("quick action buttons").
* Do keep a toast to one line: 384 px of `type.text-m`, about 35 characters; a long button label is cut before
  the reason is.
* Don't use "device", "host", "daemon" or "service" on the keyboard. On the desktop, "the MASS80 service" names
  the background program.
* Don't use "please". Don't use "successfully". Say "Saved".

## Open points

* Language beyond English is out of scope; Latin-1 is assumed for words.
