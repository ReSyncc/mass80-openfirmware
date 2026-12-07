# Icon picker

## Purpose

Chooses the glyph of a Quick Actions button: search the bundled icon library, pick a result, or drop an image.
Results are drawn as 40 px mini tiles in the button's own hue, so the choice is seen as it will look.

## Anatomy

In the button inspector, under the field label "Icon" ([Field](field.md) label: 12/16, `weight.medium`,
`color.muted`, 8 above the field).

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Search field | full width, 32 high ([Field](field.md), search form): 16 px `search` glyph, placeholder "Search <total> icons or drop an image" (`deck.icons.search` `total`, "2,356" in the reference, the whole Lucide set; "Search icons or drop an image" before the first answer) | placeholder `color.muted` | `type.desktop-body` |
| Results row | 8 under the field, wraps, gap 8 | | |
| Result | 40 x 40 [mini tile](icon-tile.md) in the button's hue, glyph 20 | per mini tile | |
| Current icon | the result in use, with the selection ring: `size.ring` wide, `size.ring-gap` outside | `color.text` | |
| Show all link | after the last result, 8 after it, centred on the 40 px row ([Button](button.md), link, at caption size, as the theme card's Edit link); at the reference width it fills the last 56 px slot of the row (48 wide in Geist, 51 in Alexandria) | `color.text-2`, underline `color.line` | `type.desktop-caption`, `weight.medium` |
| Image result | a dropped or chosen image, cropped square, full colour, in a 40 px tile with the mini tile corners | the image's own colours | |
| No-results line | in place of the row, 40 high | `color.muted` | `type.desktop-body` |

Before a query the row shows the current icon first, then six suggestions from the answer to an empty query (seven
in all, one row), then "Show all". With a query it shows up to 15 results (two rows of 8 and 7 at the reference
width), then "Show all" in the last slot. The Quick Actions page asks for the same 15 (`limit` 15): the two specs
agree.

## Tokens used

`color.text`, `color.muted`, `color.line`, `color.surface`, `color.surface-2`, `color.raise`, `color.error`,
`color.accent`, `hue`, `hue.fill`, `hue.edge`, `radius.tile`, `radius.desktop-control`, `size.ring`, `size.ring-gap`,
`type.desktop-body`, `type.desktop-caption`, `weight.medium`, `space.2`, `motion.desktop-hover`,
`motion.desktop-ease-enter`, `motion.desktop-ease-leave`, `size.desktop-focus-ring`, `size.desktop-focus-gap`.

## States

| State | What changes | Tokens |
|---|---|---|
| Default | as above | |
| Hover (result) | the hover ring: `size.ring` wide, `size.ring-gap` outside | `color.muted` |
| Hover (Show all) | label `color.text`, underline `color.text-2` | `color.text`, `color.text-2` |
| Focus-visible | 2 px ring, 2 px gap; on the current icon 2 px outside the selection ring (8 px from the tile) | `color.accent`, `size.desktop-focus-ring`, `size.desktop-focus-gap` |
| Pressed | the tile body takes the pressed fill, glyph in text, while held | `color.raise`, `color.text` |
| Selected | the selection ring moves to the picked result at once | `color.text` |
| Searching | results stay until the new ones arrive; no spinner | |
| No results | "No icon matches “<query>”." | `color.muted` |
| Drag over (an image file) | the search field rim turns accent and its placeholder reads "Drop the image to use it" | `color.accent` |
| Image refused | the field rim turns error and a hint under the row says why: "Use a PNG, JPEG or SVG file." for another kind of file, "That file is not an image this app can read." for one that cannot be read | `color.error` |
| No keyboard | no change: the library and search live in the service on this computer | |

## Behaviour

* **Keyboard.** Tab reaches the field, then the results row as one stop (roving focus: Left and Right move, Up and
  Down move by row, Home and End), then Show all. Enter or Space picks the focused result. Typing in the field searches
  after 150 ms without a key; Down from the field moves into the results.
* **Pointer.** A click picks a result at once (the inspector edit is held until Save). Show all opens the library in
  a [Dialog](dialog.md) with the same field (and the current query) and a scrolling grid of results (same tiles, 8
  per row), from `deck.icons.search` with `limit` 200 (the contract's largest); when `matches` is above 200 a caption
  under the grid reads "Showing 200 of <matches>. Type to narrow the search."
* **Images.** Dropping an image file on the field, or choosing one in the Show all dialog with "Choose an image",
  uses it as a full-colour icon (`icon_src` in `deck.set`); a picked library icon replaces the image.
* **Data.** Search calls `deck.icons.search` with `limit` 15 (the placeholder's count is its `total`); each result is
  drawn from `deck.icons.preview` (`{"src": "lib:<id>", "size": 40}`, 80 at 2x) and tinted by the button's hue in
  the app (the service returns PNGs; tinting by hue happens on the keyboard for the real tile). Changing the button's
  colour recolours every result at once.
* **Timing.** Rings fade in over `motion.desktop-hover`; `prefers-reduced-motion: reduce` makes them instant.
* Each tile is a 40 px hit area.

## Accessibility

* The results row is `role="listbox"` named "Icons", each tile an `option` named by the icon name ("mic off"),
  `aria-selected` on the current one. The count is announced after a search: "15 icons".
* Show all is a link named "Show all icons".
* Glyph colour is the button's hue on its fill, validated at 3:1 for large shapes.

## Variants by theme switch

| Switch | Effect |
|---|---|
| `tile-style` | result tiles: `tinted` `hue.fill` with `hue.edge` rim; `glyph` `color.surface` with `color.line` rim |
| `radius` | tile corners `radius.tile` x 0.4 (1.6, 7.2, 11.2) |
| `bar-style`, `typeface` | none |

## Do / Don't

* Do show results in the button's own hue and tile style.
* Do keep a user's image full colour; never tint it.
* Don't show icon names under the tiles; the tooltip and the accessible name carry them.

## Reference

`quick-actions` (inspector: Icon field with the count, seven results before a query, current icon ringed, Show all).
The two-row state with a query is not rendered.
