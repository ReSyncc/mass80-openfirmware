# Colour

A resolved theme has **49 colour tokens**: 12 neutrals, 2 accent, 3 status and 8 hues x 4 variants. All values
come from the active theme. A component never contains a colour of its own. Exact values per theme are in
`tokens/themes/` and `docs/contracts/theme/fixtures/`.

## Neutrals (12)

Roles as used by the reference screens (`reference/keyboard/kb.css`).

| Token | Used for |
|---|---|
| `color.bg` | Keyboard screen background; the body of a theme card; the ring around the slider thumb. Also the pixel-shift margin revealed at the screen edges |
| `color.bg-app` | Desktop window background. Desktop only |
| `color.bg-side` | Desktop sidebar background. Desktop only |
| `color.surface` | First step above the background: `glyph` tiles, off and unavailable tiles, widget panels with no image, hero tiles, `glyph` row icon tiles and swatches |
| `color.surface-2` | Second step: the toast, the navigation strip, pills, the off switch track, secondary buttons, the Back tile, transport buttons with no image, the cover placeholder, the acknowledged tile |
| `color.raise` | Third step: every pressed fill, the current page pill in the strip, the neutral hue's fill |
| `color.line` | 1 px hairlines between rows, rims of tiles, panels, pills, toasts and the strip; the neutral hue's edge |
| `color.track` | Empty part of a bar, other page-indicator marks, the tile progress track |
| `color.text` | Primary text, large numerals, the clock, pressed content, the selection ring, the slider thumb |
| `color.text-2` | Secondary text: dates, tile labels, back control, chip on Home, inactive strip glyphs. Also hue index 0 |
| `color.muted` | Uppercase labels, notes, units, the header chip, stale and absent values, hints |
| `color.off` | Off and disabled marks only: the glyph of an off toggle, the off switch knob, the no-computer dot, unavailable and disabled content. No contrast rule; never used for text the user must read |

Elevation is only by luminance step: `color.bg`, `color.surface`, `color.surface-2`, `color.raise`. Validation
keeps these four distinct after RGB565 snapping, and checks `color.text` at 7:1 on all four, so text may sit on
`color.raise` (pressed and selected states).

## Accent and status

| Token | Used for |
|---|---|
| `color.accent` | The primary action or the current selection: play or pause, the primary button, the current page mark, the switch when on, media and sync progress, badges, the theme check |
| `color.on-accent` | Text and glyphs on a solid `color.accent` block |
| `color.ok` | Linked (chip dot), acknowledged ok (check glyph), finished toast glyph |
| `color.warn` | The stale dot beside "NO DATA <n> S" |
| `color.error` | Acknowledged failed (cross glyph), failed toast glyph |

One solid accent block per screen (a progress fill or a page mark is not a block). Status colours carry state
only; never use them as decoration or as a hue.

## Hues: fill, edge, on

Eight hues in fixed order: red, orange, yellow, green, teal, blue, purple, pink. Each has four tokens, for
example for red: `color.hue-red`, `color.hue-red-fill`, `color.hue-red-edge`, `color.hue-red-on`.

| Variant | Meaning | Derived as |
|---|---|---|
| `hue` | The pure colour: a glyph, a bar fill, a hue square, a solid block | the theme's own value |
| `hue.fill` | Deep tint for a `tinted` tile, stat card or icon tile | 19 % of the hue mixed into `color.surface` |
| `hue.edge` | Rim of a `tinted` tile; bar track in a stat card | 36 % of the hue mixed into `color.surface` |
| `hue.on` | Content on a solid block of the hue (a toggle that is on) | darker or lighter of two candidates, whichever contrasts more |

In specs, `hue`, `hue.fill`, `hue.edge` and `hue.on` mean "this element's own hue". The `on` colour is per hue.
Never use `color.on-accent` on a hue block, and never use `color.text` on a solid hue.

**Hue 0, neutral**, maps to existing tokens, available under alias names: `color.hue-neutral` (`color.text-2`),
`color.hue-neutral-fill` (`color.raise`), `color.hue-neutral-edge` (`color.line`), `color.hue-neutral-on`
(`color.bg`). Validation checks hue 0 like the others.

## Colour by name

Tiles, stat rows and sidebar items store a **hue index 0 to 8**, not a colour. 0 is neutral, 1 to 8 follow the
order above. Changing theme recolours everything the user made. An item may carry explicit `bg` and `fg` values;
these win when present (for user-supplied full-colour art). Library icons are stored alpha-only and tinted by hue
at draw time.

Default hues on Stats: CPU blue, GPU purple, memory green, network up orange, network down teal, temperature
red. These belong to the Stats screen, not to the theme.

## Tile style

The theme switch `tile-style` decides how a hue is applied at rest. The component reads the switch; it does not
choose.

| Style | Tile body | Rim | Glyph | Stat | On state |
|---|---|---|---|---|---|
| `tinted` (Graphite default) | `hue.fill` | `hue.edge`, 1 px | `hue` | card in `hue.fill`, label in `hue`, track `hue.edge` | solid `hue` block, content `hue.on` |
| `glyph` | `color.surface` | `color.line`, 1 px | `hue` | row between hairlines, 8 px hue square, track `color.track` | solid `hue` block, content `hue.on` |

Off, Back, pressed, acknowledged and unavailable tiles look the same in both styles (`components/keyboard/tile.md`).

## On-image and fixed sets

These do not change with the theme.

* **On-image** (over a wallpaper or artwork on Home): `image.text`, `image.text-2`, `image.muted`, `image.panel`,
  `image.control`, `image.line`, `image.track`, and eight fixed hues `image.hue-red`, `image.hue-orange`,
  `image.hue-yellow`, `image.hue-green`, `image.hue-teal`, `image.hue-blue`, `image.hue-purple`, `image.hue-pink`
  for hue squares and hue-coloured glyphs. The image decides the background, so theme neutrals and theme hues are
  not used there. The theme still supplies `color.accent`, `color.on-accent` and the bar style. A neutral mark on
  an image uses `image.text-2`.
* **Fixed** (safe mode, flash mode and the ambient clock, which never read a theme): `fixed.bg`, `fixed.text`,
  `fixed.muted`, `fixed.ambient-clock`.

## Do and don't

* Do use `color.text` for anything read at a glance and `color.muted` only for labels, notes and units.
* Do pair every solid fill with its own on-colour (`color.on-accent`, `hue.on`).
* Do keep stale values in `color.muted`, not in a status colour.
* Don't write a hex value in a component or screen. Don't blend colours at runtime on the keyboard, except the
  on-image set's fixed opacities.
* Don't use a hue to mean a state (red for an error on a blue-hue tile). Use `color.error`.
* Don't use more than one solid accent block, or more than two hues in one row, unless each hue means a different
  stat.
* Don't rely on colour alone: pair state colour with a glyph or word (see `states.md`).

## Open points

* Text on a hue tint is not validated: the label of a `tinted` stat card is `hue` on `hue.fill` (checked only at
  the 3:1 hue rule), and its note is `color.muted` on `hue.fill` (not checked); `tinted` tile labels are
  `color.text-2` on `hue.fill` (not checked). All five themes look legible in the reference renders.
* Status colours have no contrast rule, though `color.ok` and `color.error` glyphs sit on `color.surface-2` (toast,
  acknowledged tile).
