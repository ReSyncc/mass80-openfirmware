# Empty state

## Purpose

What a page shows when the content it exists for comes from the computer and is not there: no computer and nothing
stored to show, or a computer that has nothing configured for the page yet. It says what is missing and where it
comes from, instead of leaving a blank page.

## Anatomy

Screen positions; the block is centred on x 240.

| Part | Position and size | Colour | Type |
|---|---|---|---|
| Hero tile | 204, 170, 72, 72; corners `radius.tile` | `color.surface`, 1 px rim `color.line` | |
| Hero glyph | 28 px, centred on the tile; per page (table below) | `color.text-2` | |
| Title | 16, 258, 448, 24, centred | `color.text` | `type.text-m` |
| Hint | 16, 290, 448, 20, centred | `color.muted` | `type.mono-s`, uppercase, tracking 1 |

| Page | When | Glyph | Title | Hint |
|---|---|---|---|---|
| Quick Actions | no layout and no computer | `monitor` | "No computer connected" | "QUICK ACTIONS COME FROM THE COMPUTER" |
| Quick Actions | computer attached, no Quick Actions | `grid` | "No Quick Actions yet" | "ADD BUTTONS IN THE APP" |
| Stats (header stays, chip "NO COMPUTER") | no computer | `monitor` | "No computer connected" | "STATS COME FROM THE COMPUTER" |
| Plugin page (header stays) | no computer | `monitor` | "No computer connected" | "THIS PAGE COMES FROM THE COMPUTER" |

With no computer but with this computer's layout, Quick Actions does not show an empty state: the grid stays with its
buttons Unavailable ([Tile](tile.md)).

The title and hint are one line each (the hint fits about 47 characters).

## Tokens used

`color.surface`, `color.line`, `color.text`, `color.text-2`, `color.muted`, `type.text-m`, `type.mono-s`,
`radius.tile`, `space.2`, `space.4`.

## States

| State | What changes | Tokens |
|---|---|---|
| Shown, no computer | as above, from the moment the link counts as lost (15 s of silence) or was never there | |
| Shown, nothing configured | as above, while the computer is attached and sends no content for the page | |
| Content arrives | the page's content replaces the empty state | |
| Dimmed | no change | |

## Behaviour

* No target: nothing on it can be pressed.
* It never shows an error colour: no computer, or nothing configured yet, is a state, not a failure.

## Variants by theme switch

`radius` changes the hero corners; `typeface` the title. `tile-style` and `bar-style` do not apply.

## Repaint cost

| Change | Area | How often |
|---|---|---|
| Enter or leave | the page's content area: 448 x 448 = 200,704 px (87.1 %) on Quick Actions, 448 x 416 = 186,368 px (80.9 %) under a header; one-off | on link loss or return, when content arrives or goes |
| While shown | nothing | |

## Do / Don't

* Do keep the page in the pager, so navigation does not change when the link drops.
* Don't show a spinner or an animation while waiting.

## Reference

`deck-none`, `deck-empty`.
