# Screen scaffold

## Purpose

The frame every pager page and sub-page is built in: background, 16 px margins, header row and content area.
Home, Quick Actions and the confirmation page use it without the header row.

## Anatomy

The scaffold is the whole canvas, so positions are screen px (x, y, w, h).

| Part | Position and size | Colour | Type |
|---|---|---|---|
| Background | 0, 0, 480, 480 | `color.bg` | |
| Margin | 16 px on every side; nothing that matters is drawn there | `color.bg` | |
| Header row | 16, 16, 448, 24 | transparent | |
| Header label | left of the header row, line box 24, vertically centred | `color.muted` | `type.mono-s`, uppercase, tracking 1 |
| Back control (sub-pages, replaces the label) | 20 px `back` glyph at x 16, 8 px gap, then the page name; line box 24 | `color.text-2` (glyph and name) | `type.mono-s`, uppercase, tracking 1 |
| Back hit area (not drawn) | 0, 0, max(56, name right edge + 8), 56 | | |
| Chip | right edge at x 464, in the header row | see `chip.md` | `type.mono-s` |
| Content area | 16, 48, 448, 416 (8 px under the header row) | per component | |
| Page indicator (overlay) | centred, y 460, 4 high | see `page-indicator.md` | |

The header line box is 24 (the row height), not the 20 px line of `type.mono-s`.

## Tokens used

`color.bg`, `color.muted`, `color.text-2`, `color.text`, `type.mono-s`, `space.2`, `space.4`, `size.margin`,
`size.touch-min`.

## States

| State | What changes | Tokens |
|---|---|---|
| Pager page | header label shows the page name ("SYSTEM", "SETTINGS"; a plugin page shows the plugin name) | `color.muted` |
| Sub-page | back control replaces the label; page indicator hidden | `color.text-2` |
| Back pressed | glyph and name change colour while held; no fill | `color.text` |
| No header | Home, Quick Actions and the confirmation page draw no header row; their content owns the area | |
| No computer | only the chip changes (`chip.md`); the content shows its own no-computer state | |
| Dimmed | nothing changes | |

## Behaviour

* Page change is a cut: the new page is drawn in one frame. Nothing slides.
* Back acts on release inside its hit area and returns to the parent page. A swipe on a sub-page does nothing.
* Pixel shift moves the whole scaffold by up to 3 px; the strip revealed at the edge is `color.bg`.
* The first touch on a dark or dimmed screen only wakes it and is not delivered.

## Variants by theme switch

None. The header is mono in every `typeface`; `radius`, `tile-style` and `bar-style` do not apply.

## Repaint cost

| Change | Area | How often |
|---|---|---|
| Page change, sub-page open or close | 480 x 480 = 230,400 px (100 %), one-off full repaint | on a swipe, a strip tap, Back |
| Back pressed and released | glyph and name box, about 120 x 24 = 2,880 px (1.3 %) | on touch |
| Header label text change | label box, at most 200 x 24 = 4,800 px (2.1 %) | rare |

## Do / Don't

* Do keep the header at y 16 to 40 on every page that has one, so the chip never moves.
* Do start content at y 48.
* Don't put a second control in the header row.
* Don't draw anything that matters inside the 16 px margin.

## Reference

`stats`, `stats-absent`, `stats-more`, `nav-strip`, `settings`, `settings-theme`, `settings-about` (header); `deck`,
`deck-away`, `deck-none`, `deck-empty`, `restart` (no header).
