# Icon tile, mini tile, dot and hue square

## Purpose

The small coloured marks the desktop uses for identity and state: the icon tile (a glyph on its hue), the mini tile
(a Quick Actions button at desktop size), the 8 px status dot and the 8 px hue square.

## Anatomy

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| **Icon tile 24** | 24 x 24, corners `radius.desktop-control` minus 2 (1, 6, 10); 16 px glyph centred | per tile style (below) | |
| **Icon tile 32** | 32 x 32, corners `radius.desktop-control` (3, 8, 12); 16 px glyph | per tile style | |
| **Icon tile 40** | 40 x 40, corners `radius.desktop-control`; 20 px glyph | per tile style | |
| Icon tile body, `glyph` | fill and 1 px rim | `color.surface-2`, rim `color.line` | |
| Icon tile body, `tinted` | fill and 1 px rim | `hue.fill`, rim `hue.edge` | |
| Icon tile glyph | Lucide, 2 px stroke | `hue` | |
| **Mini tile 40** | 40 x 40, corners `radius.tile` x 0.4 (1.6, 7.2, 11.2); 20 px glyph | as the keyboard tile (below) | |
| **Mini tile 28** | 28 x 28, corners `radius.tile` x 0.28 (1.12, 5.04, 7.84); 16 px glyph | as the keyboard tile | |
| **Status dot** | 8 x 8 circle | `color.ok`, `color.warn`, `color.error` or `color.off` | |
| **Hue square** | 8 x 8, square corners in every radius set | `hue` | |

Mini tile looks mirror `design/components/keyboard/tile.md`:

| Kind | Body | Rim | Glyph |
|---|---|---|---|
| Idle, `tinted` | `hue.fill` | `hue.edge` | `hue` |
| Idle, `glyph` | `color.surface` | `color.line` | `hue` |
| On (toggle) | `hue` | `hue` | `hue.on` |
| Off (toggle) | `color.surface` | `color.line` | `color.off` |
| Explicit `bg` and `fg` | `bg` | none | `fg` |
| Full-colour image | the image replaces the glyph at glyph size, not tinted | as idle | |

Hue 0 uses `color.hue-neutral`, `color.hue-neutral-fill`, `color.hue-neutral-edge` and `color.hue-neutral-on`.

Where they are used: icon tile 24 in the sidebar navigation (there it keeps `hue.fill` with no rim in every tile style,
`sidebar.md`), 32 in list rows, transfer rows, info rows and link rows, 40 in plugin rows, the banner and the drop
zone; mini tile 40 in the button inspector head and the icon picker, 28 in log rows; status dots in pills, the device
card, the service row and the stats note; hue squares in stat rows and the ordered list.

## Tokens used

`hue`, `hue.fill`, `hue.edge`, `hue.on`, `color.hue-neutral`, `color.hue-neutral-fill`, `color.hue-neutral-edge`,
`color.hue-neutral-on`, `color.surface`, `color.surface-2`, `color.line`, `color.off`, `color.ok`, `color.warn`,
`color.error`, `radius.desktop-control`, `radius.tile`.

## States

| State | What changes | Tokens |
|---|---|---|
| Default | as above | |
| Hover, focus-visible, pressed, selected | none on the mark itself; the row or control that holds it has the state. A mini tile picked in the icon picker takes the selection ring there ([Icon picker](icon-picker.md)) | |
| Disabled (its row is disabled) | glyph in off; body unchanged | `color.off` |
| Absent icon (a button with no icon) | the mini tile shows its body with no glyph, as the keyboard tile then shows only its label | |

## Behaviour

* Not focusable, no pointer target of its own.
* Colour changes with the theme and the item's hue index at once; nothing animates.

## Accessibility

* Every mark is decorative (`aria-hidden="true"`) and always sits next to words that carry the meaning: a status dot
  beside "Connected", a hue square beside "CPU", an icon tile beside a row title.
* `hue` passes 3:1 on `color.surface` and on its own `hue.fill` by theme validation (large shapes); `hue.on` passes
  4.5:1 on `hue`. Status dots have no contrast rule; the word beside them carries the state.

## Variants by theme switch

| Switch | Effect |
|---|---|
| `tile-style` | icon tile and mini tile bodies (tables above); dots and hue squares do not change |
| `radius` | icon tile corners through `radius.desktop-control`; mini tile corners through `radius.tile`; dots stay round, squares stay square |
| `bar-style`, `typeface` | none |

## Do / Don't

* Do keep the mini tile identical to the keyboard tile in miniature: same tile style, same on and off looks.
* Do pair every dot with a word.
* Don't use a status colour as a hue, or a hue to mean a state.
* Don't round the hue square.

## Reference

`overview` (sidebar 24 px chips, 32 px list tiles, status dots), `plugins` (40 px tiles), `quick-actions` (mini tile
40 in the inspector and icon picker), `quick-actions-log` (mini tile 28), `stats` (hue squares), `files` (transfer
tiles).
