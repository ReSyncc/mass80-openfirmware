# Hue picker

## Purpose

Chooses one of the nine hue indices (0 neutral, then red to pink) for a button, a stat or a theme's accent, by name
and never by value. Also defines the tint variant, the plain colour swatch and the palette strip.

## Anatomy

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Row | swatches in index order, gap 8; 280 wide for nine | | |
| Swatch | 24 x 24; corners `radius.desktop-control` minus 2 (1, 6, 10) | solid `hue`; index 0 `color.hue-neutral` | |
| Selection ring | 2 px wide, 2 px outside the selected swatch | `color.text` | |
| Name | 16 after the last swatch (8 gap plus 8 margin), the selected hue's name | `color.text-2` | `type.desktop-body`, `weight.regular` |
| **Tint variant** (Background tint) | same geometry; each swatch shows the hue's edge colour | `hue.edge`; index 0 `color.raise` | |
| **Colour swatch** (one source colour in Advanced mode, validation rows) | 24 x 24, corners as the swatch, 1 px rim | the colour shown; rim `color.line` | |
| **Palette strip** (end of the "Hue palette" select) | eight 8 x 8 squares, gap 3, the eight hues in order | `hue` of each | |

Names: Neutral, Red, Orange, Yellow, Green, Teal, Blue, Purple, Pink (index 0 to 8).

## Tokens used

`hue`, `hue.edge`, `color.hue-neutral`, `color.raise`, `color.text`, `color.text-2`, `color.muted`, `color.line`,
`color.accent`, `color.off`, `radius.desktop-control`, `type.desktop-body`, `weight.regular`, `space.2`,
`motion.desktop-hover`, `motion.desktop-ease-enter`, `motion.desktop-ease-leave`, `size.desktop-focus-ring`, `size.desktop-focus-gap`.

## States

| State | What changes | Tokens |
|---|---|---|
| Default | as above | |
| Hover (an unselected swatch) | a 2 px ring 2 px outside | `color.muted` |
| Focus-visible | 2 px ring with a 2 px gap; on the selected swatch it sits outside the selection ring, 6 px from the swatch edge | `color.accent`, `size.desktop-focus-ring`, `size.desktop-focus-gap` |
| Pressed | none: the swatch is a solid colour; selection happens on press | |
| Selected | selection ring; the name updates | `color.text` |
| Own colours (a button with explicit `bg` and `fg`) | no ring; the name reads "Own colours" and a link "Use theme colours" follows it; picking a swatch removes `bg` and `fg` | `color.text-2` |
| Disabled | swatches keep their fill (a colour is information); no ring, no hover; the name in muted | `color.muted` |

## Behaviour

* **Keyboard.** One Tab stop, entering on the selected swatch. Left and Right (Up and Down too) move the selection and
  wrap; Home and End go to Neutral and Pink. The choice applies as the selection moves, like any radio group.
* **Pointer.** A click selects at once. The edit is held with the rest of the form until Save where the page has one
  (Quick Actions, theme editor).
* **Where it writes.** Quick Actions: the button's `hue` 0 to 8 in `deck.set` (an amendment accepted in the theme
  contract). Theme editor Accent: the source's accent is set to the chosen hue's colour and on-colour (Simple mode).
  Theme editor Background tint: the tint the Simple mode derives the neutrals from (the derivation is not part of a
  contract; open point in the theme contract).
* **Timing.** The hover ring uses `motion.desktop-hover`; `prefers-reduced-motion: reduce` makes it instant.
* Hit area: each swatch has a 32 x 32 transparent hit area centred on it (the gaps are 8, so neighbouring hit areas
  meet but do not overlap).

## Accessibility

* `role="radiogroup"` named by its field label ("Colour", "Accent", "Background tint"); each swatch `role="radio"`
  named by the hue name, `aria-checked` on the selected one. A screen reader hears "Colour, radio group, Red, selected,
  2 of 9".
* The visible name next to the row repeats the choice in words, so the hue never depends on colour alone.
* Swatches are large shapes; each hue passes 3:1 on `color.surface` by theme validation.

## Variants by theme switch

| Switch | Effect |
|---|---|
| `radius` | swatch corners (1, 6, 10) |
| `tile-style` | none: swatches are always solid (the tint variant always shows `hue.edge`) |
| `bar-style`, `typeface` | none (the name follows `typeface` like all words) |

## Do / Don't

* Do store and show the hue index; let the theme supply the colour.
* Do keep Neutral first.
* Don't offer a free colour picker here; full-colour art goes through the icon picker as an image.
* Don't use the accent ring for selection.

## Reference

`quick-actions` (Colour, Red selected), `theme-editor` (Background tint variant, Accent, palette strip in the Hue
palette select; colour swatches in the validation row).
