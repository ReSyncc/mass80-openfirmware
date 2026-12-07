# Type

Families: **Geist** for words, **Geist Mono** for numerals, units and uppercase labels. Both are SIL OFL.
Alexandria (OFL) is the second word family, reachable only through the theme switch `typeface`.

## Keyboard type scale

Fonts are pre-rendered bitmaps (4 bits per pixel), one per size and weight. A size that is not in this table
does not exist. Line and tracking are part of each token (px; tracking may be negative).

| Token | Face | Weight | Size | Line | Tracking | Glyph set | Use |
|---|---|---|---|---|---|---|---|
| `type.text-s` | Geist | 500 | 14 | 20 | 0 | Latin-1 | Artist, safe mode reason |
| `type.text-m` | Geist | 500 | 20 | 24 | 0 | Latin-1 | Titles, row titles, buttons, toasts, messages |
| `type.mono-s` | Geist Mono | 500 | 14 | 20 | 1 | ASCII plus | Uppercase labels, notes, tile labels, chip, dates, row values |
| `type.mono-m` | Geist Mono | 500 | 20 | 24 | 0 | ASCII plus | Units beside large values |
| `type.num-m` | Geist Mono | 500 | 28 | 36 | -1 | numeric | Stats strip values, theme-card sample |
| `type.num-l` | Geist Mono | 500 | 44 | 44 | -2 | numeric | Stat values |
| `type.clock-l` | Geist | 600 | 136 | 136 | -6 | clock | Home clock, no widget |
| `type.clock-s` | Geist | 600 | 78 | 78 | -3 | clock | Home clock with widgets, ambient clock |

Glyph sets (`tokens/core.json`):

* Latin-1: U+0020 to U+007E and U+00A0 to U+00FF (191 glyphs).
* ASCII plus: U+0020 to U+007E plus the degree sign, the middle dot and the em dash (98 glyphs), so labels such as
  "3.20 GHZ · 45°C" and "TEMP —" can be drawn.
* Numeric: digits, `. , : % / - + °`, space and the em dash (20 glyphs).
* Clock: digits, the colon and the hyphen (12 glyphs), the hyphen for "--:--" while the time is unknown.

With `typeface` set to `alexandria`, `type.text-s`, `type.text-m`, `type.clock-l` and `type.clock-s` use
Alexandria at the same sizes, weight 500 for text and 600 for the clock (Alexandria is a variable family; both
weights exist). Mono and numeral tokens never change. Safe mode, flash mode and the ambient clock always use Geist.

Some places use a taller line box than the token's line to centre text in a fixed row: the header row and chip
(24), slider title and readout (40), theme-card number (32). The component specs say where.

## Rules

* 14 px is the floor. No text is smaller.
* Anything read at a glance is 20 px or larger.
* All changing values use mono with tabular digits (`type.num-m`, `type.num-l`, `type.mono-m`). Digits set in
  `type.text-s` and `type.text-m` are tabular too. The clock is the one exception: proportional figures.
* Uppercase labels use `type.mono-s` with its 1 px tracking. Words are sentence case in `type.text-s` or
  `type.text-m` (see `wording.md`).
* No other sizes on the keyboard. A glyph outside a font's set (for example a letter in `type.num-l`) cannot be
  drawn: choose a token whose set covers the text.
* Text cut to fit ends with "..." (three full stops): no keyboard set has the ellipsis character.
* Never fake bold or italic. Never scale a font.
* Text colour comes from the colour tokens (`color.text`, `color.text-2`, `color.muted`) or, over an image, from
  `image.text`, `image.text-2`, `image.muted`.

## Desktop scale

Geist and Geist Mono are bundled with the app, not the system font, so macOS and Windows match.

A desktop type token carries size, line and tracking; the weight is a separate token, chosen by role. Fonts are
real font files, so every weight in the table exists (unlike the keyboard's bitmap sets).

| Token | Size | Line | Tracking |
|---|---|---|---|
| `type.desktop-caption` | 12 | 16 | 0 |
| `type.desktop-body` | 13.5 | 20 | 0 |
| `type.desktop-emphasis` | 16 | 24 | 0 |
| `type.desktop-title` | 25 | 32 | -0.5 |

| Weight token | Value | Used for |
|---|---|---|
| `weight.regular` | 400 | body text, descriptions, captions, values in prose |
| `weight.medium` | 500 | labels, navigation items, field labels, list and row titles, tabs, segments, pills, uppercase mono labels |
| `weight.semibold` | 600 | buttons, panel and dialog titles, emphasis (the state line on Overview, a button name in the last-run bar) |
| `weight.bold` | 700 | page titles only |

Roles (full table in `components/desktop/app-shell.md`):

* Page title: `type.desktop-title`, `weight.bold`, Geist.
* Panel and dialog titles: `type.desktop-emphasis`, `weight.semibold`.
* Body and buttons: `type.desktop-body` (`weight.regular` for text, `weight.semibold` for buttons).
* Captions, hints and sub-labels: `type.desktop-caption`, `weight.regular`.
* Uppercase labels: `type.desktop-caption` in Geist Mono, `weight.medium`, uppercase, tracking 1 (the tracking of
  `type.mono-s`), as on the keyboard.
* Mono (Geist Mono) for values, key caps, ids, paths, times and versions, at the role's size and
  weight.
* Every numeral in the app window uses tabular figures, whatever the face.
* The desktop stat value is the one size outside the four roles' line boxes: 25 px Geist Mono (the size of
  `type.desktop-title`) on a 28 px line with tracking -0.5 (`components/desktop/stat-card.md`).
* `typeface` `alexandria` replaces Geist with Alexandria on the desktop too; Geist Mono never changes.
* No desktop text is smaller than 12 px.

## Flash budget: measured

Budget for built-in fonts (`font-budget` in `tokens/core.json`): **400 KB target (409,600 bytes), 600 KB ceiling
(614,400 bytes)**. The two typefaces are the only compiled-in families. Sizes are measured from the vendored fonts
(`assets/fonts/`) by `python tools/gen_tokens.py --font-budget`, which exits 1 over the ceiling; the committed
result is `assets/fonts/measured.json`, and the design tests fail when a font, size, weight or glyph set change
moves an asset by more than 2 %. 1 KB is 1024 bytes.

| Asset | Face | Weight | Size | Glyph set | Glyphs | Bytes |
|---|---|---|---|---|---|---|
| `type.text-s` | Geist | 500 | 14 | Latin-1 | 191 | 8,525 |
| `type.text-m` | Geist | 500 | 20 | Latin-1 | 191 | 14,628 |
| `type.mono-s` | Geist Mono | 500 | 14 | ASCII plus | 98 | 4,225 |
| `type.mono-m` | Geist Mono | 500 | 20 | ASCII plus | 98 | 6,764 |
| `type.num-m` | Geist Mono | 500 | 28 | numeric | 20 | 2,244 |
| `type.num-l` | Geist Mono | 500 | 44 | numeric | 20 | 5,220 |
| `type.clock-l` | Geist | 600 | 136 | clock | 12 | 37,215 |
| `type.clock-s` | Geist | 600 | 78 | clock | 12 | 12,553 |
| **Geist and Geist Mono, 8 assets** | | | | | | **91,374** |
| `type.text-s` | Alexandria | 500 | 14 | Latin-1 | 191 | 9,014 |
| `type.text-m` | Alexandria | 500 | 20 | Latin-1 | 191 | 15,859 |
| `type.clock-l` | Alexandria | 600 | 136 | clock | 12 | 36,611 |
| `type.clock-s` | Alexandria | 600 | 78 | clock | 12 | 12,225 |
| **Alexandria, 4 assets** | | | | | | **73,709** |
| **Total, 12 assets** | | | | | | **165,083 (161.2 KB)** |

Result: 161.2 KB, which is 238.8 KB under the 400 KB target and 438.8 KB under the 600 KB ceiling. The four clock
assets are 60 % of it; the hyphen adds 920 bytes across the four. If the set ever outgrows the target, reduce the
clock glyph set first (digits only, colon and hyphen drawn as shapes) before touching text sets.

Method: each glyph is rasterised with Pillow (FreeType) at the token's size and weight, cropped to its ink box and
costed as LVGL 9.2 `lv_font_fmt_txt` data: ceil(w x h x 4 / 8) bitmap bytes plus an 8-byte descriptor per glyph,
plus 64 bytes of header and 24 bytes per cmap entry per font (`tools/m80design/fontsize.py`). Limits: uncompressed
4 bpp (LVGL's optional compression would make it smaller); kerning tables excluded (none are generated); the
firmware's generator may crop or hint a pixel differently, so expect a few per cent either way.

Facts the font generator must honour (details in `assets/fonts/README.md`):

* Geist and Alexandria have proportional digits by default. The clock fonts (`type.clock-l`, `type.clock-s`)
  are generated WITHOUT `tnum`: the owner approved the clock with proportional figures, the clock sits centred
  in a fixed 448 px box, and the firmware repaints that whole box once a minute. "10:41" at `type.clock-l` is
  about 301 px in Geist and 287 px in Alexandria.
* The text fonts (`type.text-s`, `type.text-m`) are generated WITH the OpenType `tnum` feature, so digits in
  running text that changes in place (times, counts) keep one advance. Geist Mono's digits are equal without it.
* Geist has no soft hyphen (U+00AD), the one gap in any face's sets; it is generated as an empty glyph with zero
  advance. Every other code point of every set is present in its face.

## Do and don't

* Do use `type.num-l` for the one value a stat exists to show.
* Do keep numerals in mono so a changing digit never moves its neighbours.
* Don't use `type.mono-s` below the 14 px floor by tracking tricks, or sentence case in mono labels.
* Don't add a size for one screen. Change the layout.

## Open points

* Computer names are shown uppercase in `type.mono-s` (the chip), but ASCII plus has no accented letters, so a
  name such as "Bérénice's Mac" cannot be drawn there as written. Folding to ASCII or widening the set is not
  decided.
* Quick Actions tile labels are `type.mono-s` upper case too (the layout's label or a live one), so the same ASCII
  plus question covers them. Current rule until it is decided: the computer replaces each character outside the set
  with "?" before it sends a label; the keyboard never replaces, folds or drops a character itself.
