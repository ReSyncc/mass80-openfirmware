# Quick Actions

## Purpose

The user's buttons for the computer ("Deck" in code and contracts), in a grid that owns the whole area inside the
margins. The third page of the pager. Folders open as sub-pages.

## Layout

No header and no reserved navigation height.

| Region | x | y | w | h |
|---|---|---|---|---|
| Grid, 1, 2, 4 or 6 per side | 16 | 16 | 448 | 448 |
| Grid, 3 or 5 per side (odd spare pixel to the top-left) | 17 | 17 | 447 | 447 |
| Cells | grid formula in [Tile](../../components/keyboard/tile.md) | | | |
| Page indicator (when visible, over the bottom row's edge) | 196 | 460 | 88 | 4 |
| Toast (when shown, over the bottom row) | 16 | 408 | 448 | 56 |
| Empty state (no layout and no computer; computer attached and no Quick Actions) | 16 | 170 | 448 | 140 |

At 4 x 4 cells start at x and y 16, 131, 246 and 361 (103 px cells, 12 px gaps); at 3 x 3 at 17, 170 and 323
(141 px); at 6 x 6 at 16, 92, 168, 244, 320 and 396 (68 px, 8 px gaps).

## Components used

* [Tile](../../components/keyboard/tile.md), [Badge](../../components/keyboard/badge.md)
* [Toast](../../components/keyboard/toast.md)
* [Empty state](../../components/keyboard/empty-state.md)
* [Page indicator](../../components/keyboard/page-indicator.md),
  [Navigation strip](../../components/keyboard/navigation-strip.md)

## Data shown and its source

All from the deck contract (`docs/contracts/deck/`).

| Data | Source |
|---|---|
| Pages, grid size (cols and rows 1 to 6), buttons, positions, spans | the profile section `deck` of the active computer's profile; a new layout shows when its sync commits, icons included |
| Label, icon (alpha-only, tinted by hue), kind, folder target, hue, explicit `bg` and `fg` | the section's buttons |
| On or off, label and icon changes, badge text, progress 0 to 100 | STATE_SET |
| Acknowledged ok or failed | ACK, with a short reason when it failed; for a run longer than 2 s the ACK first says `running`, then the final ACK follows when the run ends |
| Presses sent | INPUT `down`, `up`, `long` (at 500 ms), `cancel`, each with the press's id |
| Page shown | PAGE to the computer on every change of page |

The first page of the layout is the Quick Actions page. Every other page is a folder page: Back is its first tile.
A folder page is opened by a folder button, or by a `page` action run on the computer, which opens that page as a
folder page with Back (the first page closes every folder). A `page` action never switches the pager to Quick
Actions and never wakes the display.

## States

| State | What shows | Reference |
|---|---|---|
| 4 x 4 grid with idle, on, off, badge, progress and folder tiles | samples: Lights on (`bulb`), Focus off (`moon`), Deploy with progress (`deploy`), Mail with a badge (`mail`), More, a folder (`folder`) | `deck` |
| 3 x 3 grid: 141 px cells, 48 px glyphs, labels | | `deck-3x3` |
| 6 x 6 grid: 68 px cells, 24 px glyphs, no labels | | `deck-6x6` |
| Folder page: first tile Back, the rest of the folder, empty cells blank; no indicator; a swipe does nothing. A page opened by a `page` action looks the same | | `deck-folder` |
| Tile pressed, long press | per `tile.md` | not rendered |
| Acknowledged ok or failed | 300 ms flash on the tile; a failure also raises the failed toast | not rendered |
| Run longer than 2 s | acknowledged twice: a flash when the computer takes it, and at its end the flash with "<Label> finished" or the failed toast | `toast-ok` |
| Toast after an action | over the bottom row: finished, "<Label> finished", only for a run that took longer than 2 s (a shorter run just flashes), held 3 s; failed, "<Label> failed: <reason>" or "<Label> failed", held 5 s | `toast-ok`, `toast-error` |
| No reply | no acknowledgement 5 s after the press: the failed flash and "<Label> failed: no reply"; a later acknowledgement of that press is ignored | `toast-error` |
| Computer locked | the computer refuses the press: the failed flash and "<Label> failed: computer locked" | |
| No computer, with this computer's layout (15 s of silence) | the grid stays where it is; push and toggle tiles take the Unavailable look (no hue, badge, progress, on or off); a tap on one gives no pressed look and raises the information toast "<Label> needs the computer"; folder and Back tiles keep their look and work | `deck-away`, `toast-info` |
| No layout and no computer | the empty state replaces the grid: "No computer connected" / "QUICK ACTIONS COME FROM THE COMPUTER" | `deck-none` |
| Computer attached, no Quick Actions | the empty state with the `grid` glyph: "No Quick Actions yet" / "ADD BUTTONS IN THE APP" | `deck-empty` |
| Link silent, 3 to 15 s | the grid stays; presses are sent, and a press with no acknowledgement after 5 s reads "no reply" | |
| Layout arriving (syncing) | the previous layout stays until the profile sync commits the new one | |
| Dimmed | unchanged at 15 % backlight; the first touch only wakes and never presses a tile | `deck-dim` |

"No layout" means the keyboard has no usable `deck` section for this computer: the neutral profile is active (no
handshake yet, this computer's profile not yet on the keyboard, no SD card) or the section is absent or unusable.
`<Label>` is the label as shown, or "Button" when the tile has none.

**No confirmation on the keyboard.** A press runs the button at once, whatever its action, with no "are you sure"
page. The user configured the button and saw and tested its exact command in the desktop editor; confirmations for
destructive things live in the desktop app ([Trust around Quick Actions](../../patterns/trust.md)).

## Repaint budget

| What changes | How often | Area px | % of 230,400 |
|---|---|---|---|
| Tile press and release, 4 x 4 | on touch, twice per press | 10,609 per change | 4.6 |
| Tile press and release, 3 x 3 / 6 x 6 | on touch | 19,881 / 4,624 | 8.6 / 2.0 |
| Acknowledgement flash | twice in 300 ms per ACK (a run longer than 2 s: two ACKs) | one cell | as above |
| On or off change | on STATE_SET | one cell | as above |
| Badge change | on STATE_SET | up to 816 | 0.35 |
| Progress change, 4 x 4 | on STATE_SET | 208 | 0.09 |
| Toast slide in | about 6 frames per toast | 32,256 per frame | 14.0 |
| Toast leave | per toast | 25,088 | 10.9 |
| Folder open or close, a `page` action | on tap, on PAGE | 230,400 | 100, one-off full repaint |
| New layout | when a profile sync commits a different section | 230,400 | 100, one-off full repaint |
| View change: grid, Unavailable grid, empty state | on link change, when a layout arrives or goes | 200,704 | 87.1, one-off |
| Pixel-shift step | every 60 s | 230,400 | 100, one-off full repaint (`system.md`) |

A typical press costs two cell repaints plus two for the flash: about 42,000 px (18 %) spread over 0.5 s. A tap on an
Unavailable tile repaints nothing on the grid; only the toast changes.

## Open points

* Pressed, long-press and acknowledged tile looks are specified but not rendered in the reference.
* Toast hold times (3 s and 5 s) are proposals.
