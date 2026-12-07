# List and table

## Purpose

The row forms that fill panels: setting row, list row, table, ordered list, history row, log row, key-value grid,
plugin row, info row, and the Appearance and app-state rows (strip row, now-playing row, capability row, port row).
All separate by 1 px hairlines, never by fills or shadows.

## Anatomy

Every row except the first in its panel (and the first under a panel head or description) has a 1 px top hairline in
`color.line`. Positions are relative to the row; rows span the panel's content width.

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| **Setting row** | min height 48 (`size.desktop-row`), padding 8 top and bottom, gap 16; 49 with one line, 53 with a caption | | |
| Label | left, one line | `color.text` | `type.desktop-body`, `weight.medium` |
| Caption (optional) | under the label | `color.muted` | `type.desktop-caption`, `weight.regular` |
| Control slot | right edge, vertically centred, gap 8 | plain value `color.text-2`; mono value `color.text` | `type.desktop-body`; mono values in Geist Mono |
| Compact setting row | min height 40, no padding; label and value only | as above | as above |
| Panel-head note | right end of the panel head: "Same as all computers", "Not available in safe mode" | `color.muted` | `type.desktop-caption` |
| **List row** | min height 56; 12 between the tile and the text (`space.3`), 8 between the text and the end slot (`space.2`) | | |
| Leading icon tile | 0, 12, 32, 32 ([Icon tile](icon-tile.md)) | per icon tile | |
| Title, sub-line | 44, 10, auto, 20; 44, 30, auto, 16; cut with an ellipsis | `color.text`; `color.muted` | `type.desktop-body` `weight.medium`; `type.desktop-caption` |
| End slot | right edge, centred, 8 after the text, items 8 apart: time, pill or small button | time `color.muted` | time: Geist Mono `type.desktop-caption` |
| **Table header row** | 36 high, padding 0 20 (`space.5`), gap 16, bottom hairline, no top hairline | `color.muted`; sorted column `color.text-2` with "↑" or "↓" after the name | Geist Mono `type.desktop-caption` `weight.medium`, uppercase, tracking 1 (the tracking of `type.mono-s`) |
| **Table row** | 40 high, padding 0 20, gap 16, columns set by the page (Files: 1fr, 80, 160, 196) | selected and hovered `color.surface-2` | |
| Name cell | 16 px glyph, gap 12, name | glyph `color.muted` (folder `color.hue-teal`); name `color.text` | `type.desktop-body` |
| Value cells | numbers right-aligned | `color.text-2` | Geist Mono `type.desktop-body` |
| Row actions | right-aligned in the last column, gap 8, small buttons (28 high) | [Button](button.md) | |
| Computers table | rows 52 high, columns 1fr and auto, header with a top hairline too; spans the panel edge to edge (margin -20) | first cell `color.text` `weight.medium`; "Always per computer" with a 14 px lock glyph, gap 8, 32 high, `color.muted` | `type.desktop-body` |
| **Ordered list row** | 40 high, gap 12 | | |
| Position number | 0, 12, 16, 16, right-aligned; empty when not shown | `color.muted` | Geist Mono `type.desktop-caption` `weight.medium` |
| Drag handle | 28, 12, 16, 16, `grip` glyph | `color.off` | |
| Hue square | 56, 16, 8, 8 ([Icon tile](icon-tile.md)) | `hue` | |
| Name | 76, centred, fills | shown `color.text`; not shown `color.text-2` | `type.desktop-body` `weight.medium` |
| End | right edge: [Switch](switch.md), or "Not available" | `color.muted` | `type.desktop-caption` |
| Separator row | 32 high, top hairline, label "NOT SHOWN" | `color.muted` | uppercase mono label |
| **History row** | 32 high, grid 52, 64, 1fr: time, state, reason (ellipsis) | `color.muted`; `color.text`; `color.text-2` | Geist Mono `type.desktop-body`; `type.desktop-body` `weight.medium`; `type.desktop-body` |
| History heading | margin 20 top, padding 16 top and 4 bottom, top hairline: "Why did it sleep?" | `color.text` | `type.desktop-body`, `weight.semibold` |
| **Log row** | 56 high, gap 12 | | |
| Mini tile | 0, 14, 28, 28 ([Icon tile](icon-tile.md)) | per mini tile | |
| Name, action line | 40, 10, auto, 20; 40, 30, auto, 16; ellipsis | `color.text`; `color.text-2` | `type.desktop-body` `weight.medium`; Geist Mono `type.desktop-caption` |
| Result, time | right column, right-aligned, 2 apart: 14 px glyph, gap 8, text; time below | text `color.text-2`; glyph `check` in `color.ok`, `x` in `color.error`, `refused` in `color.off`; time `color.muted` | `type.desktop-caption`; time Geist Mono |
| Log row forms (from `deck.log` `result`) | `ok`: `check`, "Finished in <n> ms" (`ms`, whole milliseconds, a thousands separator from 1,000); `failed`: `x`, "Failed: <detail>"; `refused`: `refused`, "Refused: <detail>" (a refusal never started, so it has no duration) | as above | as above |
| **Key-value grid** | 3 equal columns (Device: 1, 1.3, 1), gaps 16 rows and 24 columns; each item 40 high | | |
| Key, value | key 16 high; value 4 below, 20 high, ellipsis | `color.muted`; `color.text` | uppercase mono label; `type.desktop-body` (Geist Mono for ids, versions, sizes) |
| **Plugin row** | padding 16 top and bottom (none above the first, none below the last), gap 16, top-aligned | | |
| Icon tile | 0, 0, 40, 40, 20 px glyph | per icon tile | |
| Name line | 56, 0, baseline row, gap 8: name, version, id | `color.text`; `color.text-2`; `color.muted` | `weight.semibold` `type.desktop-body`; Geist Mono `type.desktop-body`; Geist Mono `type.desktop-caption` |
| Hint line (computer part not installed here) | 2 below the name line, 16 high, gap 4: 14 px `about` glyph, "Needs its computer part on <computer>" | glyph and text `color.muted` | `type.desktop-caption` |
| Description | 2 below the name line (or the hint line), one line | `color.text-2` | `type.desktop-body` |
| Part pills | 12 below, gap 8 ([Status pill](status-pill.md)) | | |
| End slot | right, 40 high, gap 12: switch, "Install computer part" (small secondary, only in the row state below), Settings (small secondary), Uninstall (small quiet danger) | | |
| **Info row** | two equal columns, gap 24, padding 4 20; each a 32 px neutral icon tile, gap 12, title, caption 2 below | `color.text`; `color.text-2` | `type.desktop-body` `weight.semibold`; `type.desktop-caption` |
| **Strip row** (Appearance, Home screen) | 32 high, rows 8 apart, no hairline between strips | | |
| Three selects | [Field](field.md) selects in three columns, 8 apart; each column as wide as its widest value, aligned across the rows; when the row is too narrow the columns share it equally and a value is cut with an ellipsis (the full name is the tooltip) | per field | `type.desktop-body` |
| Row buttons | right edge: Move up (`arrup`), Move down (`arrdn`), Remove (`x`), quiet icon-only small buttons 28 x 28, 14 px glyphs, 4 apart; Move up disabled on the first row, Move down on the last | `color.text-2`; disabled `color.off` | |
| **Now-playing row** (Appearance, Media) | 42 high, gap 12, under a 1 px hairline with 16 above and below | | |
| Cover | 0, 0, 42, 42, corners `radius.desktop-control`, 1 px `color.line` outline; or the placeholder: `color.surface-2` fill, 1 px `color.line` rim, 20 px `note` glyph | picture; glyph `color.muted` | |
| Title, artist | 54, 3, auto, 20; 54, 23, auto, 16; ellipsis; one line "Nothing is playing" in `color.muted` when nothing plays | `color.text`; `color.muted` | `type.desktop-body` `weight.medium`; `type.desktop-caption` |
| Transport | right edge: Previous (`prev`), Play or Pause (`play` / `pause`), Next (`next`), secondary icon-only buttons 32 x 32, 8 apart | per [Button](button.md) | |
| **Capability row** (Appearance, Sound) | a setting row whose control slot is read-only: 16 px glyphs 8 apart, then the words; no hover, not focusable | glyphs and words `color.text-2` | `type.desktop-body` |
| **Port row** (no-keyboard state, USB port list) | 56 high, gap 12; path line then a status line; end slot for keyboard rows only | | |
| Path | line 1, ellipsis | `color.text` | Geist Mono `type.desktop-body` |
| Status line | line 2: 8 px dot, gap 8, the port's kind, " · ", its detail; ellipsis | dot per kind; kind `color.text-2`; detail `color.muted` | `type.desktop-caption` |
| End slot | "In use" (plain [status pill](status-pill.md)) or "Use this one" (small secondary button) | | |

## Tokens used

`color.line`, `color.text`, `color.text-2`, `color.muted`, `color.off`, `color.surface`, `color.surface-2`,
`color.raise`, `color.accent`, `color.ok`, `color.warn`, `color.error`, `color.hue-teal`, `hue`, `type.desktop-body`,
`type.desktop-caption`, `type.mono-s` (tracking only), `weight.regular`, `weight.medium`, `weight.semibold`,
`size.desktop-row`, `size.desktop-control`, `size.desktop-control-s`, `space.1`, `space.2`, `space.3`, `space.4`,
`space.5`, `space.6`, `radius.desktop-control`, `shadow.desktop-float`, `motion.desktop-hover`,
`motion.desktop-ease-enter`, `motion.desktop-ease-leave`, `size.desktop-focus-ring`, `size.desktop-focus-gap`.

## States

| State | What changes | Tokens |
|---|---|---|
| Default | as in the anatomy | |
| Hover (table row, ordered row, log row) | fill one step above the panel; label `color.text`; table rows also show their row actions; a hovered selected row does not change | `color.surface-2`, `color.text` |
| Focus-visible | 2 px ring inside the row edge (rows touch the panel edge, so the ring is inset 2 px, corners `radius.desktop-control`) | `color.accent`, `size.desktop-focus-ring`, `size.desktop-focus-gap` |
| Pressed | fill raise, content text | `color.raise`, `color.text` |
| Selected (table row) | fill surface-2, row actions shown | `color.surface-2` |
| Disabled setting row | label in muted (it stays readable and says what is unavailable); the control follows its own disabled state; the panel head says why | `color.muted`, `color.off` |
| Dragging (ordered row) | the row lifts: fill surface-2, `shadow.desktop-float`, cursor grabbing; a 2 px insertion line in accent marks the drop place | `color.surface-2`, `shadow.desktop-float`, `color.accent` |
| Refused drop | no insertion line; on release the row returns to its place | |
| Loading (first load of a table) | one 40 px row, "Loading" in muted; a refresh keeps the rows and sets `aria-busy` | `color.muted` |
| Empty table or list | the empty list form of [Empty state](empty-state.md) replaces the rows | |
| Truncated listing | a caption row under the last row: "Showing the first <n> items. This folder has more than can be listed at once." | `color.muted` |
| Absent value | the long dash (U+2014) in muted; never 0 | `color.muted` |
| Stale value (rows that show live data) | value in muted with the warn dot and "NO DATA <n> S" as in `foundations/states.md` | `color.muted`, `color.warn` |
| No keyboard | rows that need the keyboard show "—" or their panel shows the page's read-only state | `color.muted` |

## Behaviour

* **Keyboard.** A table, an ordered list and a log are each one Tab stop with a roving focus: Up and Down move,
  Home and End jump, Tab moves into the focused row's controls, Shift+Tab back. Table: Enter opens a folder, Delete
  opens the delete confirmation for the selected file ([Dialog](dialog.md)). Setting rows put focus on their control
  only. Static rows (history, key-value, info) are not focusable.
* **Sorting.** A header cell is a button; a click sorts ascending, a second click descending; only one column sorts.
* **Selection.** A click selects one table row; a double click on a folder opens it. Arrow keys move the selection.
* **Ordered list drag.** Press on the row (the handle is the affordance; the whole row is the hit area), move 4 px to
  lift. The page sets the capacity (Stats: four shown); a drop into a full section is refused. Keyboard: focus the
  handle (a button named "Move <name>"), Space lifts, Up and Down move, Space drops, Escape cancels. A switch toggles
  membership without dragging.
* **Log row.** The action line is cut with an ellipsis; the focused or hovered row shows the full action and detail in
  a [Tooltip](tooltip.md) after 500 ms.
* **Plugin row.** The switch turns the plugin on or off for this computer (today `plugins.enable` or `plugins.disable`,
  which act on the keyboard for every computer; see the Plugins page spec) and is disabled while the call runs; Uninstall
  opens the confirmation "Uninstall <name>?" with the confirm button "Uninstall" ([Dialog](dialog.md)).
* **Part pills** (from `plugins.list`). Keyboard part, when `has_device`: `running` gives an ok dot and "Keyboard part
  running"; enabled but not running a warn dot and "Keyboard part stopped"; disabled an off dot and "Keyboard part
  stopped". Computer part, when `has_host`: `host_loaded` ok, "Computer part running"; enabled but not loaded warn,
  "Computer part stopped", with the tooltip "The service does not run computer parts yet. The keyboard part works on
  its own; its page shows no data from <computer>." (the tooltip sits beside its pill, 8 to the right, top 12 above
  the pill, clear of the next row); disabled off, "Computer part stopped". No pill for a plugin without a computer
  part.
* **Computer part not installed here.** A plugin whose package has a computer part that this computer lacks: second
  pill "Computer part not installed" with an off dot (neutral, not a warning), the hint line under the name, the switch
  off and disabled (it cannot be turned on here), and the small secondary button "Install computer part" before
  Settings. No contract reports that a package has a computer part this service lacks (`has_host` says only that this
  service holds one); see the Plugins page spec.
* **Contract notes.** Log rows come from `deck.log` (`result`, `ms`, `detail`) and the `deck` notification
  `{"result"}`; refused presses are listed; "Clear log" calls `deck.log_clear` and the list empties on
  `{"log_cleared": true}`. `PluginEntry.description` is null for a plugin installed from another computer: the
  description line is then omitted (the row is 22 px shorter). `PluginEntry` has no per-part error text, so a stopped
  part has no reason. Per-plugin settings have no contract: the Settings button is not shown until one exists. The
  Sound panel's capability row needs a capability report (volume control present, mute supported, microphone
  present, a reason in words when none is available), with the per-computer enabled and level-bar flags beside it; no
  contract provides them yet ([Appearance](../../screens/desktop/appearance.md)).
* **Strip row.** Each change sends the whole strip list (`home.set {"widgets"}`); Move up and Move down swap with the
  neighbour; Remove takes the strip out at once (no confirmation; the change is easy to redo).
* **Timing.** Hover and press fills use `motion.desktop-hover` (`motion.desktop-ease-enter` in,
  `motion.desktop-ease-leave` out). `prefers-reduced-motion: reduce` removes them; a dragged row follows the pointer
  with no easing.
* Hit areas: rows are at least 40 high; small row buttons keep 28 (`size.desktop-control-s`).
* **Narrow panels.** When a setting row's label and control do not fit side by side (panels about 360 wide, at
  window widths from 1040 to 1199), the control moves under the label, left-aligned, 8 below (`space.2`); the row
  grows and keeps its padding. The Computers table does the same with its scope control. Labels never wrap.

## Accessibility

* Table: `role="grid"` with `aria-rowcount`, header cells `role="columnheader"` with `aria-sort`; the selected row has
  `aria-selected="true"`. A row reads "lanterns.jpg, 1.2 MB, modified 12 Nov 2026, 09:58".
* Ordered list: `role="listbox"` in order; each option reads "CPU, shown, position 1 of 4". Moves are announced in a
  polite live region: "CPU moved to position 2".
* Log: `role="list"`; a row reads "Mute, hotkey Command Shift M, finished in 12 milliseconds, 10:39". The result glyph
  is decorative; the word carries the state.
* Strip row: a `group` named "Strip 1"; the selects are named "Strip 1, left", "middle", "right"; the buttons "Move
  strip 1 up", "Move strip 1 down", "Remove strip 1".
* Port row: reads "/dev/cu.usbmodem2101, MASS80 keyboard, ID 2C91"; the button "Use this one" is named "Use the
  keyboard with ID 2C91".
* Plugin pills read as "Keyboard part running"; the dot is decorative.
* `color.text` and `color.muted` meet 7:1 and 4.5:1 on `color.surface` by validation; `color.text-2` on
  `color.surface-2` is not validated (open point).

## Variants by theme switch

| Switch | Effect |
|---|---|
| `tile-style` | icon tiles and mini tiles only ([Icon tile](icon-tile.md)) |
| `radius` | the inset focus ring corners through `radius.desktop-control` |
| `typeface` | Geist words become Alexandria; mono parts do not change |
| `bar-style` | none |

## Do / Don't

* Do keep a row's height in every state; an absent value is a dash, not a missing row.
* Do show the exact command in log rows, as typed ([Trust](../../patterns/trust.md)).
* Don't put two primary controls in one setting row.
* Don't colour a whole row for an error; use the result glyph and word.

## Reference

`overview` (key-value grid, compact rows, list rows), `stats` (ordered list), `display-sleep` (setting rows, history),
`files` (table, selected row), `computers` (list rows, Computers table), `quick-actions-log` (log rows: finished,
failed, refused), `plugins` (plugin rows, info row), `device`, `state-safe-mode` (disabled setting rows),
`appearance-home` (strip rows, now-playing row), `appearance-sound` (capability row), `state-two-keyboards` (port
rows).
