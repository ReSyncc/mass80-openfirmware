# Tile grid editor

## Purpose

Arranges the buttons of one Quick Actions page by selecting and dragging them on a live 408 px preview of the
keyboard grid. The preview is exactly the keyboard's look; the editor adds hit areas, rings and drag states on top.

## Anatomy

Inside the left panel of Quick Actions (panel padding 20). The preview is a [Device preview](device-preview.md) at 408
(scale 0.85); cell positions are the keyboard grid formula (`design/components/keyboard/tile.md`) times 0.85, so at
4 x 4 a cell is 87.55 px and cells start every 97.75 px from 13.6.

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Preview | 0, 0, 408, 408 in the panel's content box | keyboard tokens of the active theme | |
| Cell hit area | each cell's scaled rectangle; a spanning button covers its whole span | none | |
| Hover ring | `size.ring` x 0.85 (2.55) wide, `size.ring-gap` x 0.85 outside the tile, concentric corners | `color.muted` | |
| Selection ring | the keyboard selection ring at preview scale: 2.55 wide, 2.55 outside the tile | `color.text` | |
| Lifted tile | the dragged tile at preview scale under the pointer, corners `radius.tile` x 0.85 (3.4, 15.3, 23.8) | its own look, `shadow.desktop-float` | |
| Drop target | the cell under the pointer: 2 px dashed outline inset 2 px, corners `radius.tile` x 0.85 | `color.accent` | |
| Invalid drop target | as the drop target | `color.off` | |
| Empty cell, hover or focus | 1 px dashed outline inset 2, a 20 px `plus` glyph centred | outline `color.line`, glyph `color.muted` | |
| Caption | 12 under the preview: "Drag to rearrange. This is exactly what the keyboard shows." left; grid size right, "4 × 4"; a delivery caption replaces the left text while it applies ([Quick Actions](../../screens/desktop/quick-actions.md), States) | `color.muted`; the failed delivery caption `color.error` | `type.desktop-caption`; size in Geist Mono |
| Last-run bar | bottom of the panel (a spacer pushes it down), full width, 40 high, padding 0 12, gap 12, corners `radius.desktop-control`, no rim | `color.surface-2` | |
| Last-run glyph | 16 px `check`, `x` or `refused` | `color.ok`, `color.error` or `color.off` | |
| Last-run text | button name, then the outcome; "Activity" link at the right end | name `color.text`; outcome `color.text-2`; link per [Button](button.md) (link) | name `type.desktop-body` `weight.semibold`; outcome `weight.regular` |

The page tabs and the "Grid" select above the panel are [Tabs](tabs.md) and a 96 px wide select ([Field](field.md))
with a Geist Mono value.

## Tokens used

`color.text`, `color.text-2`, `color.muted`, `color.off`, `color.line`, `color.accent`, `color.ok`, `color.error`,
`color.surface-2`, `color.bg`, `radius.tile`, `radius.desktop-control`, `size.ring`, `size.ring-gap`,
`shadow.desktop-float`, `type.desktop-body`, `type.desktop-caption`, `weight.regular`, `weight.semibold`, `space.3`,
`space.5`, `motion.desktop-hover`, `motion.desktop-panel`, `motion.desktop-ease-enter`, `motion.desktop-ease-leave`, `size.desktop-focus-ring`, `size.desktop-focus-gap`.

## States

| State | What changes | Tokens |
|---|---|---|
| Default | tiles in their resting keyboard look; empty cells draw nothing (`color.bg` of the preview shows) | |
| Hover (a tile) | hover ring; cursor `grab` | `color.muted` |
| Hover (an empty cell) | dashed outline and plus glyph; cursor pointer | `color.line`, `color.muted` |
| Focus-visible | 2 px ring 2 px outside the tile, drawn at app scale; on a selected tile it sits 2 px outside the selection ring (7.1 px from the tile edge) | `color.accent`, `size.desktop-focus-ring`, `size.desktop-focus-gap` |
| Pressed | none: a press selects; it never runs the action (Test does) | |
| Selected | selection ring; the inspector shows the button | `color.text` |
| Lifted | lifted tile under the pointer; its source cell draws empty | `shadow.desktop-float` |
| Drop target | dashed outline on the cell under the pointer | `color.accent` |
| Invalid drop | dashed outline in off, cursor `not-allowed`; release returns the tile | `color.off` |
| Back tile (folder pages) | drawn as on the keyboard in the first cell; not selectable, not movable | |
| Loading | the preview placeholder until `deck.get` answers | `color.surface-2` |
| Last run: none yet | "No button has run on Studio Mac yet.", no glyph | `color.text-2` |
| Last run: finished | check glyph; "Mute" then "ran at 10:39, finished in 12 ms" | `color.ok` |
| Last run: failed | x glyph; "Deploy" then "failed at 10:31: exit code 1" | `color.error` |
| Last run: refused | refused glyph; "Capture" then "refused at 09:02: computer locked" | `color.off` |
| Activity panel open | the link is current: `color.text`, underline `color.text-2` | `color.text`, `color.text-2` |

## Behaviour

* **Pointer.** A press selects at once. Moving 4 px with the button held lifts the tile. Dropping on an empty cell
  moves it; dropping on an occupied cell swaps the two; a spanning button needs its whole footprint free (or freed by
  the swap), otherwise the target is invalid. Escape during a drag cancels. A click on an empty cell adds a button
  there, selects it and focuses the inspector's Label field. A double click on a folder opens its page.
* **Keyboard.** The grid is one Tab stop with roving focus: arrow keys move between cells (spans count once), Home and
  End go to the first and last cell. Selection follows focus onto a button; focus on an empty cell leaves the
  selection, and the inspector, where they were. Space lifts the focused button, arrows move the drop
  target, Space or Enter drops, Escape cancels. Enter on an empty cell adds a button. Delete removes the selected
  button (no confirmation: nothing is sent until Save).
* **Grid size.** The select lists 1 × 1 to 6 × 6. A size too small for the page's buttons is a disabled menu item with
  the caption "<n> buttons would not fit". A non-square page from an import shows its size ("5 × 3") as the value.
* **Saving.** Layout changes show in the preview at once and are held with the inspector's edits until Save
  (`deck.set`); the page header shows the "Not saved" pill meanwhile.
* **Last run** follows the `deck` notification `{"result"}` (a `LogEntry`) and starts from the newest `deck.log`
  entry: the name is the entry's `label` (for a `deck.test` without a button: "Test"), the time its `t_ms` in local
  time, and the outcome by `result`: `ok` "ran at <time>, finished in <n> ms" (`ms`), `failed` "failed at <time>:
  <detail>", `refused` "refused at <time>: <detail>". A run still going has no entry yet, so the bar keeps the
  previous one. After Clear log (`{"log_cleared": true}`) it reads "No button has run on Studio Mac yet." An outcome
  that does not fit is cut with an ellipsis; the full line is the bar's tooltip.
* **Timing.** Tiles settle into new cells over `motion.desktop-panel` with `motion.desktop-ease-enter`; a cancelled
  drag returns over `motion.desktop-panel` with `motion.desktop-ease-leave`. Rings use `motion.desktop-hover`.
  `prefers-reduced-motion: reduce`: no settling, the lifted tile jumps with the pointer.
* Hit areas are at least 57.8 px (a 6 x 6 cell, 68 x 0.85), above the 32 px minimum.

## Accessibility

* `role="grid"` named "Main page, 4 by 4"; each cell a `gridcell`: "Mute, push button, row 1, column 1, selected", or
  "Empty, row 4, column 3". The inspector is linked with `aria-controls`.
* Lift, move, drop and cancel are announced in a polite live region: "Mute lifted. Row 1, column 2. Swaps with Camera."
  An invalid target is announced: "Cannot drop here: Deploy needs 2 by 1 cells."
* The selection ring (`color.text`) is validated at 7:1 against `color.bg` of the previewed theme.

## Variants by theme switch

| Switch | Effect |
|---|---|
| `tile-style`, `bar-style`, `typeface` | inside the preview only, as on the keyboard |
| `radius` | tile corners in the preview, the drop outline and the lifted tile (`radius.tile` x 0.85); the last-run bar through `radius.desktop-control` |

## Do / Don't

* Do keep the preview identical to the keyboard; editor marks sit on top of it, never inside the tile look.
* Do offer every drag as a keyboard action.
* Don't run an action when a tile is clicked in the editor.
* Don't let a drop push buttons off the grid.

## Reference

`quick-actions` (selected Mute tile, caption, last-run bar), `quick-actions-log` (Activity link current),
`quick-actions-imported` (the delivery caption "Sending to the keyboard…"). Drag, drop, invalid drop, hover and
empty-cell states, and the failed and refused last-run bars, are not rendered.
