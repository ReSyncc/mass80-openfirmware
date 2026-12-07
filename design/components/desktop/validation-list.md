# Validation list

## Purpose

Shows why a theme cannot be saved: one row per problem, with the two colours that fail, the measured and needed
contrast, and a fix. Used in the theme editor and in the import failure dialog.

## Anatomy

In the theme editor's checks panel (panel padding 20, 380 wide column at the reference size).

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Header | 24 high, gap 8: 16 px glyph, count, summary | | |
| Header glyph | `x` with problems, `check` with none | `color.error` or `color.ok` | |
| Count | "1 problem", "3 problems", "All checks pass" | `color.text` | `type.desktop-emphasis`, `weight.semibold` |
| Summary | "· 43 of 46 checks pass" (see Total) | `color.muted` | `type.desktop-body` |
| Problem row | 12 under the previous part, full width, padding 12, columns auto and 1fr, gap 12, corners `radius.desktop-control` | `color.surface-2`, 1 px rim `color.line` | |
| Swatch pair | two 24 x 24 [colour swatches](hue-picker.md), the second overlapping the first by 6 (42 wide); foreground colour first | the two colours; rims `color.line` | |
| Title | column 2, wraps | `color.text` | `type.desktop-body`, `weight.medium` |
| Detail | under the title, wraps | `color.text-2` | `type.desktop-caption` |
| Fix button | column 2, 12 under the detail; small secondary ([Button](button.md)), for example "Brighten muted" | | |

Problems are grouped by the colour the user changes: every failed check whose first key is the same colour is one
row. The title names the worst check; the detail says where to change it and lists the others. Title templates (the
ratio is worked out by the app from the resolved colours `theme.validate` returns; `Problem.message` is not parsed):

| `Problem.rule` | Title |
|---|---|
| `text-contrast` | "Text on <Surface> is <r>:1; it needs 7:1." |
| `muted-contrast` | "Muted text on <Surface> is <r>:1; it needs 4.5:1." |
| `hue-contrast` | "<Red> on <Surface> is <r>:1; it needs 3:1." (on a tint: "on its tinted fill") |
| `on-contrast` | "Text on the accent is <r>:1; it needs 4.5:1." or "Text on solid <Red> ..." |
| `distinct-surfaces` | "<Surface> and <Surface 2> look the same on the keyboard." |
| `surface-step` | "<Surface 2> is too close to <Surface>." |
| `line-step` | "Hairlines do not show on <Surface>." |
| `source` | `Problem.message` as given (a structural problem in an imported file) |

Colour names: Background, Window, Sidebar, Surface, Surface 2, Raise, Line, Track, Text, Text 2, Muted, Off, Accent,
On accent, OK, Warning, Error, and the hue names. Detail examples: "Set in Advanced. Also too faint on Background and
Surface 2." (Simple mode derived the colour), "Change Muted below." (Advanced mode).

## Tokens used

`color.error`, `color.ok`, `color.text`, `color.text-2`, `color.muted`, `color.off`, `color.surface-2`, `color.line`,
`color.raise`, `color.accent`, `radius.desktop-control`, `type.desktop-emphasis`, `type.desktop-body`,
`type.desktop-caption`, `weight.medium`, `weight.semibold`, `space.2`, `space.3`.

## States

| State | What changes | Tokens |
|---|---|---|
| Problems | header glyph x, count, rows | `color.error` |
| All pass | header glyph check, "All checks pass", no rows | `color.ok` |
| Validating | the last result stays until the new one arrives; no spinner | |
| Fix running | the fix button is disabled until the next result | `color.off` |
| Fix not possible | no fix button (for example a `source` problem); the detail says what to change | |
| Hover, focus-visible, pressed | rows are not interactive; the fix button has its own states | |

## Behaviour

* **Keyboard.** Rows are not focusable; Tab reaches each fix button in row order.
* **Validation** runs through `theme.validate` 150 ms after the last edit; `valid` and `errors` replace the list.
* **Fix.** The app changes only the offending colour, in the smallest lightness step that passes every check for it,
  and validates again. In Simple mode the fix also switches the colour to an override, which the detail mentions
  after the fix: "Muted is now set by hand."
* **Total.** `theme.validate` returns failures only, one per failed check. The checks themselves are fixed by the
  theme contract ("Validation (normative)"): 4 text, 3 muted, 18 hue, 10 on, 6 distinct-surface pairs, 3 surface
  steps and 2 line steps, 46 in all. The summary reads "<46 minus findings> of 46 checks pass"; the one Muted problem
  in the reference is three findings, so "43 of 46". If the contract's table changes, this number changes with it.
* The count drives the editor's Save: disabled with the hint "Fix 1 problem to save" while there are problems.
* **Timing.** No animation; rows replace in one step.

## Accessibility

* The header is a polite live region; a change of count is announced ("1 problem", "All checks pass").
* Rows are a `list`; each `listitem` reads its title and detail. Swatches are decorative (`aria-hidden`); the title
  names both colours in words.
* The header glyph is decorative; the words carry the state.
* `color.text` and `color.text-2` sit on `color.surface-2`; `color.text` is validated at 7:1 there.

## Variants by theme switch

| Switch | Effect |
|---|---|
| `radius` | row and swatch corners |
| `tile-style`, `bar-style` | none |
| `typeface` | words only |

Swatches show the theme being edited; the list itself wears the active theme.

## Do / Don't

* Do give the measured and needed ratio in every contrast title.
* Do name colours in words, never by hex value.
* Don't block typing while a check runs.
* Don't show a problem row for a check that passes.

## Reference

`theme-editor` (one problem, grouped: Muted on Surface, Background and Surface 2, fix "Brighten muted").
