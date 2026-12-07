# Stepper

## Purpose

A duration or count chosen in steps: Dim after, Turn off after, Stay awake after a touch, Static content limit.
Minus and plus step through a ladder of sensible values; the value itself can also be typed.

## Anatomy

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Box | 138 x 32 (`size.desktop-control`); corners `radius.desktop-control` | `color.surface-2`, 1 px rim `color.line` | |
| Minus part | 0, 0, 30 x 30 inside the rim; `minus` glyph 14, centred | glyph `color.text-2` | |
| Value | 76 wide (at least), 30 high, between two 1 px dividers; centred | value `color.text`, dividers `color.line` | `type.desktop-body`, Geist Mono |
| Plus part | the last 30 x 30; `plus` glyph 14 | glyph `color.text-2` | |

Values are written as in the power feature's `formatDuration`: "30 s", "2 min", "1 h 30 min".

Ladder for durations, clamped to the setting's range from the contract: 5 s, 10 s, 15 s, 30 s, 45 s, 1 min,
2 min, 3 min, 5 min, 10 min, 15 min, 20 min, 30 min, 45 min, 1 h, 2 h, 3 h, 6 h, 12 h, 24 h. Ranges: Dim after
5 s to 24 h; Turn off after at least Dim after, at most 24 h; Stay awake after a touch 5 s to 1 h; Static content
limit 1 min to 24 h. A typed value between two rungs is kept; minus and plus then move to the next rung.

## Tokens used

`color.surface`, `color.surface-2`, `color.raise`, `color.line`, `color.text`, `color.text-2`, `color.muted`,
`color.off`, `color.accent`, `color.error`, `radius.desktop-control`, `size.desktop-control`,
`type.desktop-body`, `type.desktop-caption`, `motion.desktop-hover`, `motion.desktop-ease-enter`,
`motion.desktop-ease-leave`.

## States

| State | What changes | Tokens |
|---|---|---|
| Default | as above | |
| Hover, minus or plus | that part's fill raise; glyph text | `color.raise`, `color.text` |
| Hover, value | rim text-2 (it is a text field) | `color.text-2` |
| Focus-visible | 2 px accent ring, 2 px gap, around the whole box; corners `radius.desktop-control` + 2 | `color.accent` |
| Editing (value typed) | the value becomes a text field: rim accent, caret, left-aligned | `color.accent` |
| Pressed, minus or plus | fill raise, glyph text | `color.raise`, `color.text` |
| At a limit | that part's glyph off; it ignores input | `color.off` |
| Disabled | fill surface, rim line, glyphs and value off | `color.surface`, `color.line`, `color.off` |
| Error | rim error; the row's caption is replaced by the message in error ("Must be 5 s to 24 h.", "Must not be shorter than Dim after.") | `color.error` |

## Behaviour

* Keyboard: one tab stop (the value). Up and Down step to the next and previous rung; Page Up and Page Down move
  three rungs; Home and End go to the range limits. Typing a digit starts editing: the user types "7 min", "90 s",
  "1 h 30 min" or a bare number of the current unit; Enter commits, Escape cancels.
* Pointer: minus and plus step on each click; holding repeats after 400 ms, then every 100 ms. They are not tab
  stops (the keys do the same). A double click on the value starts editing.
* Linked limits: Turn off after cannot go below Dim after; raising Dim after above Turn off after raises Turn off
  after with it in the same save (the contract applies a policy all-or-nothing).
* A change goes through the page's debounced save (500 ms for power policy). An invalid typed value is not sent.
* Colours change over `motion.desktop-hover`; instant with reduced motion.

## Accessibility

* The value is `role="spinbutton"` with `aria-valuenow` (seconds), `aria-valuetext` ("2 minutes"),
  `aria-valuemin` and `aria-valuemax`, named by its row label. Heard: "Dim after, 2 minutes, spin button".
* Minus and plus are buttons named "Shorter" and "Longer", hidden from the tab order but reachable by pointer and
  assistive technology.
* Errors are tied with `aria-describedby` and set `aria-invalid="true"`.
* Contrast: value `color.text` on `color.surface-2` is validated.

## Variants by theme switch

| Switch | Effect |
|---|---|
| `radius` | box corners 3/8/12 |
| `typeface`, `tile-style`, `bar-style` | none (the value is mono) |

## Do / Don't

* Do write durations in words and units, never raw seconds.
* Do keep the box width fixed so the row does not jump as the value changes.
* Don't use a stepper for a percentage that is better dragged; use a [Slider](slider.md).
* Don't allow a value outside the contract's range to be sent.

## Reference

`display-sleep` (Dim after 2 min, Turn off after 5 min, Stay awake after a touch 30 s, Static content limit 10 min).
