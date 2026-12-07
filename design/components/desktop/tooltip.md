# Tooltip

## Purpose

A short explanation that appears next to an element on hover or keyboard focus: the name of an icon-only button,
why a control is disabled, what a status means. It never holds anything to click.

## Anatomy

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Box | max-content, at most 260 wide; padding 8 12 (`space.2`, `space.3`); corners `radius.desktop-control` | `color.surface-2`, 1 px rim `color.line`, `shadow.desktop-float` | |
| Text | wraps inside the box; at most 4 lines | `color.text` | `type.desktop-caption`, `weight.regular` |
| Placement | 8 below the anchor (`space.2`), left edge on the anchor's left edge | | |

The reference tooltip ("The service does not run computer parts yet...") is 260 x 66, 8 below its pill.

Placement rules: below and left-aligned by default; above when there is not room below; shifted left so it stays
8 px inside the window; for an icon-only button in a header or toolbar, centred under the button.

## Tokens used

`color.surface-2`, `color.line`, `color.text`, `shadow.desktop-float`, `radius.desktop-control`, `space.2`,
`space.3`, `type.desktop-caption`, `weight.regular`, `motion.desktop-panel`, `motion.desktop-ease-enter`,
`motion.desktop-ease-leave`.

## States

| State | What changes | Tokens |
|---|---|---|
| Hidden | not in the layout | |
| Showing | fades in over `motion.desktop-panel` with `motion.desktop-ease-enter` | `motion.desktop-panel`, `motion.desktop-ease-enter` |
| Leaving | fades out over `motion.desktop-panel` with `motion.desktop-ease-leave` | `motion.desktop-ease-leave` |
| Reduced motion | appears and disappears at once | |

A tooltip has no hover, focus, pressed or disabled state of its own: it is not interactive.

## Behaviour

* Shows after the pointer rests 500 ms on the anchor; at once when the anchor receives keyboard focus. While one
  tooltip is showing, moving to another anchor shows the next at once.
* Hides when the pointer leaves the anchor (after 100 ms, so it can be read while moving), when the anchor loses
  focus, on Escape, on scroll and when the anchor is activated.
* The anchor must be focusable for keyboard users: a disabled control with a reason keeps `aria-disabled="true"`
  and stays in the tab order; a status pill with a tooltip becomes a tab stop.
* One tooltip at a time. Never over a menu or a dialog's own controls.
* Uses: icon-only button names ("Refresh", "Close", "Add page"), disabled reasons ("Not available in safe mode"),
  status explanations, the fixed scope pill ("Quick Actions are always per computer."), long names cut with an
  ellipsis.

## Accessibility

* `role="tooltip"`; the anchor references it with `aria-describedby` (or `aria-labelledby` when the tooltip is the
  icon-only button's only name, in addition to its `aria-label`).
* A screen reader hears it as the anchor's description: "Computer part stopped, The service does not run computer
  parts yet...".
* Contrast: `color.text` on `color.surface-2` (7:1 by validation).
* Content must also be available another way when it matters (a caption, a panel note); a tooltip is a convenience.

## Variants by theme switch

| Switch | Effect |
|---|---|
| `radius` | box corners 3/8/12 |
| `typeface` | text in Geist or Alexandria |
| `tile-style`, `bar-style` | none |

## Do / Don't

* Do keep it to one or two sentences.
* Do give every icon-only button a tooltip with its name.
* Don't put links, buttons or inputs in a tooltip; use a [Menu](menu.md) or a [Dialog](dialog.md).
* Don't use a tooltip for an error the user must act on; use the field's error line or a toast.

## Reference

`plugins` (tooltip under "Computer part stopped").
