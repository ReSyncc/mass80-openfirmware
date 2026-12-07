# Layout

## Keyboard canvas

* 480 x 480 px, RGB565, software rendering. No GPU.
* **Screen margin 16 px** (`size.margin`) on all sides: 12 safe plus 4 bleed. Pixel shift (burn-in protection)
  moves the whole UI by up to 3 px; the strip revealed at the edge is drawn in `color.bg`. Nothing that matters
  sits inside the margin.
* Usable area: 448 x 448 px, from (16, 16) to (464, 464).
* Everything is a flat fill. No blur, gradient or shadow. Rounded clipping and alpha only on small areas, plus the
  on-image set on Home.
* Separation is by luminance step (`color.bg`, `color.surface`, `color.surface-2`, `color.raise`) and 1 px
  hairlines in `color.line`.

The physical size of the screen and what the bezel covers are **unknown**. All px sizes for type and touch are
provisional and live in tokens so one change regenerates everything.

## Fixed positions

| Element | Screen position |
|---|---|
| Header row (label left, chip right) | x 16 to 464, y 16 to 40 |
| Content under a header | from y 48, x 16 to 464 (448 wide; stats and settings rows use the full width) |
| Home chip (no widget) | centred, y 16 to 40 |
| Home large clock, date | y 140 to 276; y 288 to 308 |
| Home compact clock, date line | y 16 to 94; y 100 to 120 |
| Home widget area | from y 132, x 16 to 464, widgets 12 apart |
| Page indicator | 4 high at y 460 to 464, centred; 88 wide for five pages |
| Navigation strip | x 16 to 464, y 400 to 464 |
| Toast | x 16 to 464, y 408 to 464 |
| Quick Actions grid | the whole 448 x 448 area; no header |

Component specs in `components/keyboard/` give every inner position.

## Touch targets

| Size | Meaning |
|---|---|
| 72 px | Comfortable. Default for primary controls |
| 56 px | Floor (`size.touch-min`). No tappable element is smaller, in either dimension |
| 8 px | Minimum gap between targets |

A visual element smaller than 56 px (a 20 px arrow, a 40 px pill) still has a 56 px hit area. Transport buttons are
84 x 56 and 120 x 56. First touch on a dark screen only wakes it; see `patterns/navigation.md`.

## Spacing scale

Base 4 px. Steps:

| Token | px |
|---|---|
| `space.1` | 4 |
| `space.2` | 8 |
| `space.3` | 12 |
| `space.4` | 16 |
| `space.5` | 20 |
| `space.6` | 24 |
| `space.8` | 32 |

Screen margin is `space.4`. Tile gap is `size.tile-gap` (12 px) up to 4 per side and `space.2` above. Use no other
spacing.

## Radius sets

The theme switch `radius` picks one set. Keyboard values:

| Token | Used for | sharp | soft (default) | round |
|---|---|---|---|---|
| `radius.tile` | Quick Actions tiles, transport buttons, full-width buttons, hero tiles, theme cards | 4 | 18 | 28 |
| `radius.card` | Stat cards (`tinted`), the navigation strip | 4 | 16 | 24 |
| `radius.frame` | Home widget panels | 4 | 22 | 30 |
| `radius.control` | Pills, switch track, toast, row icon tiles, media cover, strip pill | 3 | 10 | 14 |
| `radius.badge` | Badges, theme-card check and swatches, slider thumb, solid bar ends, page marks | 2 | 6 | 8 |

Derived corners: the switch knob is `radius.control` minus 4 (never below 0); solid bars and page marks cap
`radius.badge` at half their height. Dots are circles; hue squares and segments are square. Safe mode is always
square.

Desktop radii are separate tokens: `radius.desktop-control` (3, 8, 12) and `radius.desktop-panel` (4, 12, 18) for
sharp, soft, round.

Selection is a 3 px ring (`size.ring`) in `color.text`, drawn 3 px (`size.ring-gap`) outside the element, so it
needs 6 px of clear space.

## Quick Actions grid

The grid owns the whole 448 x 448 area. No header and no reserved navigation height; the page indicator overlays
the bottom edge and hides with the chrome.

For n cells on an axis (1 to 6; columns and rows are computed separately when they differ):

* gap = 12 when n is 4 or fewer, 8 when n is above 4;
* cell = floor((448 - (n - 1) x gap) / n);
* spare = 448 - (n x cell + (n - 1) x gap); the grid starts at 16 + ceil(spare / 2), so an odd spare pixel goes to
  the top-left offset.

| n | Gap | Cell | Grid size | Starts at |
|---|---|---|---|---|
| 1 | 12 | 448 | 448 | 16 |
| 2 | 12 | 218 | 448 | 16 |
| 3 | 12 | 141 | 447 | 17 |
| 4 | 12 | 103 | 448 | 16 |
| 5 | 8 | 83 | 447 | 17 |
| 6 | 8 | 68 | 448 | 16 |

Cells under 80 px (6 per side) show no label. The smallest cell (68 px) is above the 56 px floor. Glyph, label and
span rules: `components/keyboard/tile.md`.

## Desktop shell

Decided from the approved desktop reference (`reference/desktop/`). Full rules: `components/desktop/app-shell.md`.

| Element | Size | Token |
|---|---|---|
| Reference window | 1200 x 760 | |
| Minimum window | 960 x 600 | |
| Sidebar | 236 wide, full height, 1 px right edge in `color.line` | `size.desktop-sidebar` |
| Content padding | 24 top and bottom, 32 left and right | `space.6`, `space.8` |
| Content width | window width - 236 - 64: 900 at 1200, 740 at 1040, 660 at 960 | |
| Page header | at least 56 high, then 24 to the body | `size.desktop-header`, `space.6` |
| Panel padding | 20 | `space.5` |
| Gap between panels and columns | 16 | `space.4` |
| Control height | 32; small controls 28 | `size.desktop-control`, `size.desktop-control-s` |
| Setting row | at least 48 high | `size.desktop-row` |
| Desktop bar segment gap | 3 | `size.desktop-segment-gap` |
| Focus ring | 2 wide, 2 outside the element | `size.desktop-focus-ring`, `size.desktop-focus-gap` |
| Corners | controls 3/8/12, panels 4/12/18 (sharp/soft/round) | `radius.desktop-control`, `radius.desktop-panel` |

* **Sidebar structure:** Overview; Screen (Appearance, Stats, Quick Actions, Plugins); Keyboard (Display & Sleep,
  Files, Computers, Device).
* **Resizing:** the sidebar is fixed; the content area is the only scroll container and scrolls vertically, never
  horizontally at or above the minimum width. Two-column pages stack to one column below a 1040 px window, left
  column first. Fixed-width columns (Overview 328, Appearance 312, theme editor 380, Stats 332, Quick Actions 450)
  become full width when stacked. Each page spec in `screens/desktop/` gives its regions at 1200 x 760 and how
  each behaves.
* **Hit areas:** at least 28 px for small controls and 32 px otherwise.
* **Focus ring:** 2 px (`size.desktop-focus-ring`) in `color.accent`, 2 px outside the element
  (`size.desktop-focus-gap`). It is not the selection ring: `size.ring` and `size.ring-gap` are the 3 px keyboard
  selection ring, also used for selected tiles, cards and thumbnails on the desktop.
* Desktop spacing uses the same scale as the keyboard (`space.1` to `space.8`).

## Do and don't

* Do snap every position and size to the spacing scale or the grid formulas.
* Don't place anything interactive within 16 px of an edge (hit areas may extend into the margin).
* Don't shrink a tile below 56 px to fit more; reduce the grid size instead.
* Don't invent a desktop dimension; take it from the reference CSS or the table above.

## Open points

* None for the desktop shell.
