# Level bar

## Purpose

A short-lived bar that shows the computer's output volume when it changes from somewhere else (the volume keys, the
computer) while the sound panel is closed: the "level HUD" of SPEC section 10. It shows on whatever page is up and
never takes touches.

## Anatomy

Screen positions; the toast's box (`toast.md`).

| Part | Position and size | Colour | Type |
|---|---|---|---|
| Body | 16, 408, 448, 56; corners `radius.control`; opaque | `color.surface-2`, 1 px rim `color.line` | |
| Glyph | 32, 426, 20, 20 (16 px padding, vertically centred): `volu`, or `volx` while muted | `color.text-2`; muted: `color.muted` | |
| Bar | 64, 432, 308, 8 (12 after the glyph); 24 segments or solid (`bar.md`) | lit `color.accent` (muted: `color.off`), track `color.track` | |
| Value box | 384, 418, 64, 36 (12 after the bar; 64 is the width of "100%", so the bar never resizes); right-aligned: "62%" | `color.text` | `type.num-m` |
| Value, muted | "MUTED", vertically centred in the box | `color.muted` | `type.mono-s`, uppercase, tracking 1 |
| Value, no volume control | "—" (U+2014); the bar shows only its track | `color.muted` | `type.num-m` |

The bar is 8 px high like a stat bar, not 20 px like a slider: it reports and cannot be dragged.

## Tokens used

`color.surface-2`, `color.line`, `color.text`, `color.text-2`, `color.muted`, `color.off`, `color.accent`,
`color.track`, `type.num-m`, `type.mono-s`, `radius.control`, `radius.badge`, `space.3`, `space.4`, `motion.hud`.

## States

| State | What changes | Tokens |
|---|---|---|
| Shown | appears in one frame (no slide), held for `motion.hud` (2 s) after the last change | `motion.hud` |
| Updated | another change while shown: the bar and the value change in place, the hold restarts | |
| Muted | `volx` glyph in muted, lit segments in off at the remembered level, value "MUTED" | `color.muted`, `color.off` |
| Output with no volume control | shown only for a mute change: empty track, value "—" or "MUTED" | |
| Leaving | removed in one frame | |
| On Home over an image | unchanged: opaque, theme tokens | |
| Dimmed | shown as on a lit screen; a volume change does not wake a dark screen | |

## Behaviour

* Shows when the computer reports a new output volume or mute and the change did not come from the sound panel:
  with the panel open, the panel shows the change instead.
* It shows only for a change of a level or a mute that the output had before and still has. It does not show when
  the output changes to another one (also one with the same level), nor when a volume or mute control appears or
  goes. The first state after a connection never shows it.
* While it is shown, every further change updates it in place and restarts the `motion.hud` hold; it is never shown
  anew (no second appearance, no flicker).
* Never takes touches: a touch goes to the page under it.
* It shares the toast's box: a toast replaces a shown level bar and a level bar replaces a shown toast, in place.
* Like a toast, it closes the navigation strip if that is open and covers the page indicator while shown.
* Not shown on the safe mode, start-up and ambient clock screens, nor when the feature is off for this computer.
  Start-up lasts until the pager has shown its first page.

## Variants by theme switch

| Switch | Effect |
|---|---|
| `bar-style` | segmented or solid bar |
| `radius` | body `radius.control` (3, 10, 14); solid bar ends `radius.badge` |
| `tile-style`, `typeface` | none: every part is mono or a glyph |

## Repaint cost

| Change | Area | How often |
|---|---|---|
| Appear or leave | 448 x 56 = 25,088 px (10.9 %); on leaving the page underneath redraws | per burst of changes |
| Level step | changed segments (about 10 x 8 = 80 px each) and the value box (64 x 36 = 2,304 px): about 2,500 px (1.1 %) | per change, up to the key repeat rate |
| Mute change | glyph 400 px, bar 2,464 px, value box 2,304 px: 5,168 px (2.2 %) | per change |

## Do / Don't

* Do keep the value box a fixed width so the bar never moves.
* Don't make it a control or give it a pressed look.
* Don't show it for a change the user is making in the sound panel.

## Reference

`level-bar` (over the Stats page, 62 %).
