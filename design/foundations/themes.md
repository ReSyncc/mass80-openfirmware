# Themes

A theme is data. It changes colours and four switches. It cannot change layout, spacing, type sizes, fonts
or images. One theme drives both the keyboard and the desktop app.

## What a theme can and cannot change

| Can change | Cannot change |
|---|---|
| 12 neutrals, accent, on-accent, 3 status colours, 8 hues | Layout, spacing, touch sizes |
| `tile-style`, `radius`, `bar-style`, `typeface` | Type sizes, weights, glyph sets |
| Suggest a `default-wallpaper` | Bring its own fonts, icons or images |
| Override any derived colour | Colours of safe mode, flash mode and the ambient clock (fixed), the on-image set |

## Source and resolved

A **theme source** is what a person or the app writes: `id`, `name`, `scheme`, `switches`, 12 `neutrals`,
`accent`, `on-accent`, `status` (ok, warn, error), 8 `hues`, optional `overrides`, optional `default-wallpaper`.
Hue index 0 is not stored.

A **resolved theme** is what both surfaces consume: 49 final colours plus `scheme` and the switches.
Resolution runs on the computer, never on the keyboard:

1. Derive per hue the fill (19 % into `color.surface`), the edge (36 %) and the on colour (darker or lighter
   candidate, whichever has more contrast). Mixing is linear interpolation of 8-bit sRGB channels.
2. Apply overrides.
3. Snap every colour to RGB565 and expand back to 8-bit, so the desktop shows exactly what the panel shows.
4. Validate. A theme that fails is not applied.

Hue 0 (neutral) is not part of the 49: it maps to `color.text-2`, `color.raise`, `color.line` and `color.bg`
through the aliases `color.hue-neutral`, `color.hue-neutral-fill`, `color.hue-neutral-edge` and
`color.hue-neutral-on`. The algorithm and fixtures are specified once, in `docs/contracts/theme/`.

## The four switches

| Switch | Values | Default | Effect |
|---|---|---|---|
| `tile-style` | `glyph`, `tinted` | `tinted` | How hues colour tiles, stats and icon tiles at rest. See `colour.md` |
| `radius` | `sharp`, `soft`, `round` | `soft` | Which radius set `radius.tile`, `radius.card`, `radius.frame`, `radius.control`, `radius.badge` resolve to |
| `bar-style` | `segmented`, `solid` | `segmented` | Segmented bar or one solid bar (`components/keyboard/bar.md`) |
| `typeface` | `geist`, `alexandria` | `geist` | Which compiled-in family the text and clock tokens use. Mono and numerals stay Geist Mono |

`typeface` chooses between two families that are both compiled into the firmware. A theme cannot bring a font.
More enum values may be added later without a format change. Components must read these switches and never
assume one value.

## Built-in themes

| Theme | Scheme | Character | Switches (tile, radius, bar, typeface) |
|---|---|---|---|
| Graphite (default) | dark | cool near-black, amber accent, vivid hues | `tinted`, `soft`, `segmented`, `geist` |
| Midnight | dark | navy neutrals, blue accent | `tinted`, `soft`, `segmented`, `geist` |
| Ember | dark | warm brown-black, coral accent, softer hues | `tinted`, `soft`, `segmented`, `geist` |
| Slate | dark | neutral grey and silver, pale low-colour hues | `glyph`, `round`, `solid`, `alexandria` |
| Paper | light | cool light neutrals, orange accent, deepened hues | `glyph`, `soft`, `segmented`, `geist` |

Graphite is compiled into the firmware. Slate comes from the owner's liking of one vendor theme, ported as a
palette plus switches; vendor artwork and fonts are not used.

## Validation rules

Checked on resolved, RGB565-snapped values. Thresholds live in `tokens/core.json`.

* `color.text` on `color.bg`, `color.surface`, `color.surface-2` and `color.raise`: contrast at least 7:1.
* `color.muted` on `color.bg`, `color.surface`, `color.surface-2`: at least 4.5:1.
* Each hue, hue 0 included, on `color.surface` and on its own `hue.fill`: at least 3:1.
* `color.on-accent` on `color.accent`, and `hue.on` on its hue: at least 4.5:1.
* `color.bg`, `color.surface`, `color.surface-2`, `color.raise`: four distinct values, each step at least a
  minimum lightness difference.
* `color.line` against `color.surface` and `color.bg`: at least a minimum lightness difference.
* `color.off` has no rule: it is never used for text the user must read.

The 15 % backlight case is covered by the 7:1 text rule. Reference screens are still rendered at 15 % for a
human check. Every theme must be legible there.

## Where themes live

* Built-in sources: `tokens/themes/*.json`.
* Keyboard: profile section `theme.cbor` (resolved theme, under 4 KB) under `/hosts/<host_id>/`, delivered by
  the profiles mechanism.
* Firmware: Graphite is compiled in for the neutral profile, a missing SD card and any theme load failure.
* Desktop: the resolved theme is applied as CSS variables at runtime. The `prefers-color-scheme` behaviour is
  removed. With the service not running, the app renders from the built-in default.
* Scope: theme choice can be "all computers" or "this computer", like wallpaper, brightness and sleep policy
  (`patterns/scope.md`). A theme picked on the keyboard applies at once and goes to the connected computer's
  active scope; the computer's MASS80 service stays the source of truth.
* Safe mode, flash mode and the ambient clock use `fixed.bg`, `fixed.text`, `fixed.muted`, `fixed.ambient-clock`.
* The pixel-shift margin uses `color.bg`.
* Wallpaper is not part of a theme. It is its own setting; a theme may only suggest one. Exporting a theme does
  not export images.

## User-created themes (later, designed now)

* **Simple**: pick dark or light, a background tint, an accent and a hue palette preset. The app derives the 12
  neutrals as fixed lightness steps and resolves the rest.
* **Advanced**: edit any source colour. Validation failures show inline, with a live 480 x 480 preview.
* Themes export and import as one JSON file (the theme source).
* The editor UI is designed here but built by a later lane.

## Fallbacks

A missing, unreadable or invalid theme falls back to compiled-in Graphite. An unknown key is ignored. An
unknown switch value falls back to that switch's default (`tinted`, `soft`, `segmented`, `geist`). The theme
never blocks a screen from appearing.

## Light themes

The firmware's LVGL default is dark. A light theme only works if every component is styled explicitly from
tokens. Every component spec lists every colour it uses; no component may rely on an inherited default.
