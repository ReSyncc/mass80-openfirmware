# Theme card

## Purpose

One theme stored on the keyboard, drawn in its own colours and switches, so the user sees the theme before picking
it. Six slots on the Theme sub-page; with more than six themes the page shows five cards and a More tile.

## Anatomy

Grid: two columns of 218, rows of 124, gap 12, from screen (16, 56); the grid box is x 16 to 464, y 56 to 452
(448 x 396). Slots at x 16 and 246, y 56, 192 and 328; slot 6 is x 246 to 464, y 328 to 452.

**Theme card**, relative to the card. "Own" means the token resolved from the card's theme, not the active theme.
Built-in and user themes are drawn the same way.

| Part | Position and size | Colour | Type |
|---|---|---|---|
| Body | 0, 0, 218, 124; corners own `radius.tile` | own `color.bg`, 1 px rim own `color.line` | |
| Number sample "12" | 16, 16, 72, 32 (line box 32) | own `color.text` | `type.num-m` (tracking -1) |
| Bar sample | 16, 56, 72, 6; 4 segments, half lit, own `bar-style` | lit own `color.accent`, track own `color.track` | |
| Swatches | four 24 x 24, gap 4, right edge at 202, y 16; corners own `radius.badge` | own `tile-style`: `tinted` own `hue.fill`, rim own `hue.edge`; `glyph` own `color.surface`, rim own `color.line` | |
| Swatch mark | 8 x 8, centred in each swatch | own `hue`: red, yellow, green, blue | |
| Name | 16, 92, up to 154 (label area x 16 to 170, clear of the check), 20 | own `color.text` | `type.mono-s`, uppercase, tracking 1 |
| Check (current theme only) | 178, 88, 28, 28; corners own `radius.badge` | own `color.accent`; `check` glyph 20 px in own `color.on-accent` | |
| Selection ring (current theme only) | 3 px wide, 3 px outside the body (-6, -6, 230, 136); corners concentric with the card's own `radius.tile` | the screen's `color.text` | |

The name is the theme's name in uppercase; a name wider than the label area (about 16 characters) is cut and ends
with "...".

**Hint card** (up to five themes only): the slot after the last card shows the active theme's `color.bg` with a 1 px
`color.line` rim and two centred lines, "ADD MORE THEMES" and "IN THE APP", in `type.mono-s` uppercase,
`color.muted`. It is not a target.

**More tile** (more than six themes only), slot 6, relative to the tile:

| Part | Position and size | Colour | Type |
|---|---|---|---|
| Body | 0, 0, 218, 124; corners `radius.tile` | `color.surface`, 1 px rim `color.line` (solid) | |
| Glyph | `chevr`, 28 px, centred, y 26 to 54 (screen x 341 to 369, y 354 to 382) | `color.text-2` | |
| Label "MORE" | centred, y 58 to 78 | `color.text` | `type.mono-s`, uppercase, tracking 1 |
| Position "<page> OF <pages>" | centred, y 78 to 98, for example "2 OF 3" | `color.muted` | `type.mono-s`, uppercase, tracking 1 |

It is a control in the screen's own theme and never shows a theme preview, so it cannot be mistaken for a theme.

**The page wears the active theme.** Like every other page, the Theme page (background, header, ring colour, More
tile, hint card, radius set) is drawn in the active theme's colours and switches, a user theme included. Only the
cards differ: each previews its own theme.

## Which card is ringed

1. The card whose theme id equals the active theme's id.
2. Only when the active id matches no card (for example an older profile): the first card whose colours and
   switches equal the active resolved table.
3. If neither matches, no card is ringed.

Matching by id comes first because two themes can look identical, and a user who picks one must see that one
ringed.

## Which slots show what

Order: the built-in themes in their fixed order (Graphite, Slate, Midnight, Ember, Paper), then user themes in the
order the computer sends them. At most 13 themes: five built-ins and eight user themes.

| Themes stored | Slots 1 to 5 | Slot 6 | Pages |
|---|---|---|---|
| Up to 5 | the themes, then the hint card in the next free slot; any later slots empty | the hint card when 5 themes are stored (the usual case: the five built-ins); otherwise empty | 1 |
| Exactly 6 | six theme cards, no hint card | the sixth theme | 1 |
| 7 to 13 | five theme cards per page (the last page may have fewer; its unused slots stay empty) | the More tile | ceil(themes / 5), so 2 or 3 |

The page that contains the current theme opens first. No scrolling anywhere on this page: a scrolling grid would
repaint most of the screen each frame.

## Tokens used

From each card's own theme: `color.bg`, `color.line`, `color.text`, `color.accent`, `color.on-accent`,
`color.track`, `color.surface`, `hue`, `hue.fill`, `hue.edge`, `radius.tile`, `radius.badge`. From the active theme:
`color.text` (ring, More label), `color.text-2` (More glyph), `color.muted` (hint card, More position, pressed
ring), `color.bg` and `color.line` (hint card), `color.surface` and `color.line` (More tile), `color.raise`
(More pressed), `radius.tile` (More tile). Also `type.num-m`, `type.mono-s`, `size.ring`, `size.ring-gap`,
`space.1`, `space.2`, `space.3`, `space.4`.

## States

| State | What changes | Tokens |
|---|---|---|
| Idle | as above | |
| Current (the card matched by "Which card is ringed") | ring (the card's own corner set, the screen's text colour) and check | `color.text`, own `color.accent` |
| No match | no card ringed, no check | |
| User theme active | the page around the cards is drawn in the user theme; the cards unchanged | active theme tokens |
| Pressed (theme card) | a 3 px ring in the active muted colour while held | `color.muted` |
| Applied | on release the theme applies: the whole screen redraws in it; ring and check move to the card | |
| Refused | the theme fails to load or validate: a toast "Theme failed: <reason>", the ring stays | |
| More pressed | fill raise, rim removed, glyph, label and position in text, while held | `color.raise`, `color.text` |
| Next page | on release of More: the next page's five cards (wrapping from the last page to the first) and the new position | |
| Dimmed | no change | |

## Behaviour

* Targets: each theme card and the More tile, the whole 218 x 124 each. The hint card is not a target.
* A theme card applies on release: the keyboard applies the theme at once and reports it to the computer, which
  stores it in the connected computer's active scope (`patterns/scope.md`). The computer's service is the source of
  truth: if it answers with a different theme, the keyboard follows it.
* More shows the next page as a cut, one repaint of the grid area. From the last page it wraps to the first.

## Variants by theme switch

Each card shows its own theme's `tile-style` (swatches), `bar-style` (bar sample) and `radius` (corners and ring
corners); a round-cornered user theme gets a round ring. The name and number are mono, so `typeface` does not show.
The page, the ring colour, the hint card and the More tile follow the active theme, built-in or user.

## Repaint cost

| Change | Area | How often |
|---|---|---|
| Press ring on or off | ring area, about 230 x 136 - 218 x 124 = 4,248 px (1.8 %) | on touch |
| More pressed or released | 218 x 124 = 27,032 px (11.7 %) | on touch |
| Next page | the grid box with the 6 px ring margin, x 10 to 470, y 50 to 458: 460 x 408 = 187,680 px (81.5 %), one cut | on release of More |
| Apply | 230,400 px (100 %), one-off full repaint | on release of a card |

## Firmware notes

From the firmware lane that built the picker:

* LVGL's partial repaint areas come out 1 px larger on the right and bottom, so the page change flushes 461 x 409
  rather than 460 x 408, and a press ring about 6.5 k px rather than about 4.2 k. The repaint figures in these specs
  are the design areas; a 1 px overshoot is expected.
* Geist Mono's bitmap advances make mono text a few px narrower than the browser renders it (for example "ADD MORE
  THEMES" is 131 px against 138). Centre text by its real width; do not rely on the reference's pixel positions for
  text ink.
* Until the firmware has the icon bitmaps, the check and the chevron may be drawn as 2 px strokes approximating the
  Lucide shapes.
* The swatch row's right edge is x 202 of the card. (The reference CSS overflowed to 204; it is being fixed to
  match.)

## Do / Don't

* Do draw every card, built-in or user, from its own resolved theme, and the page around them in the active theme.
* Do ring by id first, so a user sees the theme they picked even when two look the same.
* Don't let a card's colours leak into the ring or the page around it.
* Don't scroll the grid or animate a page change.

## Reference

`settings-theme` (Graphite active: five built-ins and the hint card), `settings-theme-more` (Tide, a user theme,
active: the page in Tide's colours and switches; page 2 of 3 with five user themes, Tide ringed with its own round
corners, and the More tile).
