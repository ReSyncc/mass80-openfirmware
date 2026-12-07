# Scope control

## Purpose

Says which value a page with shared settings shows and edits: the value shared by all computers, or this computer's
own. A pill in the page header opens a two-item menu; per-computer pages show a fixed pill that does not open.

## Anatomy

Header coordinates at 1200 x 760: the pill's right edge at 1168, y 24.

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Pill | auto x 32 (`size.desktop-control`): "All computers" 159, "Studio Mac only" 173; padding 0 12, gap 8; corners `radius.desktop-control` | `color.surface-2`, 1 px rim `color.line` | |
| Computer glyph (`monitor`) | 16 x 16, first | `color.text-2` | |
| Label | "All computers" or "<Computer name> only"; at most 240 wide, then an ellipsis | `color.text` | `type.desktop-body`, `weight.medium` |
| Chevron (`chev`) | 14 x 14, last | `color.text-2` | |
| Menu | 280 wide, 8 below the pill (y 64), right edge on the pill's right edge; [Menu](menu.md) | `color.surface-2`, rim `color.line`, `shadow.desktop-float` | |
| Menu item | 270 x 68: padding 8 12, gap 12; 16 px check slot | | |
| Check (`check`) | 16 x 16 on the current item, blank slot on the other | `color.accent` | |
| Item title | "All computers" / "<Computer name> only" | `color.text` | `type.desktop-body`, `weight.medium` |
| Item caption | "The shared value, for every computer without its own" / "Only while the keyboard is connected to <Computer name>"; wraps to 2 lines | `color.muted` | `type.desktop-caption` |
| Fixed pill (Quick Actions, Plugins; and in the panel heads of Appearance's Home screen, Media and Sound) | auto x 32 ("Studio Mac only" 151); glyph and label, no chevron; not a button | no fill, 1 px rim `color.line`; glyph and label `color.text-2` | `type.desktop-body`, `weight.medium` |

Panel notes that the scope produces, at the right of a panel head ([Panel](panel.md)), gap 8:

| View | Panel's value | Note |
|---|---|---|
| All computers | this computer uses the shared value | none |
| All computers | this computer has its own value | uppercase [Status pill](status-pill.md) "STUDIO MAC DIFFERS" (`color.text-2` on `color.surface-2`, rim `color.line`) and a "Show" link ([Button](button.md)) that switches the view to "Studio Mac only" |
| <Computer> only | own value | status pill "Overrides all computers" with `color.accent` text, and a quiet small button "Use all computers" |
| <Computer> only | shared value | caption "Same as all computers", `type.desktop-caption`, `color.muted` |

The computer name comes from `profile.get` (`name`), as written in the pill, menu and captions, uppercase in the
DIFFERS pill. Unknown name: "This computer only".

## Tokens used

`color.surface-2`, `color.raise`, `color.line`, `color.text`, `color.text-2`, `color.muted`, `color.accent`,
`color.off`, `shadow.desktop-float`, `radius.desktop-control`, `size.desktop-control`, `space.2`, `space.3`,
`type.desktop-body`, `type.desktop-caption`, `weight.medium`, `motion.desktop-hover`, `motion.desktop-panel`,
`motion.desktop-ease-enter`, `motion.desktop-ease-leave`.

## States

| State | What changes | Tokens |
|---|---|---|
| Default | as above | |
| Hover | fill raise; label text | `color.raise`, `color.text` |
| Focus-visible | 2 px accent ring, 2 px gap, corners `radius.desktop-control` + 2 | `color.accent` |
| Pressed | fill raise, rim raise | `color.raise` |
| Open | rim text-2; the menu shows; the pill keeps its hover fill while the pointer is on it | `color.text-2` |
| Menu item highlighted (hover or arrow keys) | item fill raise | `color.raise` |
| Fixed | no fill, label and glyph text-2, no chevron, no hover or press | `color.text-2`, `color.line` |
| Disabled (no keyboard, saving a scope switch) | label and glyphs off; does not open | `color.off` |
| Service not running | not shown: the page body shows the service body of its state | |

## Behaviour

* Keyboard: one tab stop. Enter, Space or Down opens the menu with focus on the current item; Up and Down move,
  Enter or Space choose and close; Escape or Tab close and return focus to the pill.
* Pointer: a click opens or closes; a click outside closes.
* Choosing an item changes only the page view at once: no dialog, nothing written, nothing applied. The page then
  shows the chosen slot's values and the panel notes above. Writes happen only when the user edits a value or uses
  "Use all computers": `power.set_policy` with `"scope"`, `theme.set` with `"scope"` (page specs map each control).
* The view is remembered per page while the app runs; a new app start opens every page on "All computers".
* Contract note: `power.get` and `theme.get` return only the slot in effect. While this computer uses its own value,
  the shared value cannot be read, so the "All computers" view of that panel cannot show it with today's
  contracts. The interim form is in `patterns/scope.md`.
* The fixed pill is plain text. Hovering it shows a [Tooltip](tooltip.md): "Quick Actions are always per computer."
  or, on Plugins, "Turning plugins on, and their settings, apply to <Computer name> only."
* Menu motion: enters over `motion.desktop-panel` with `motion.desktop-ease-enter`, leaves with
  `motion.desktop-ease-leave`; pill colours over `motion.desktop-hover`. None with reduced motion.

## Accessibility

* Pill: a button with `aria-haspopup="menu"` and `aria-expanded`, name "View: All computers". Heard: "View: All
  computers, menu button, collapsed".
* Menu: `role="menu"`, items `menuitemradio` with `aria-checked`; the caption is each item's description. Heard: "All
  computers, checked, The shared value, for every computer without its own".
* Fixed pill: text with the tooltip as its description: "Studio Mac only, Quick Actions are always per computer".
* Panel notes are part of the panel head; the DIFFERS pill reads "Studio Mac differs" (not spelled letter by letter).
* Contrast: label `color.text` on `color.surface-2`; captions `color.muted` on `color.surface-2` (4.5:1 by validation).

## Variants by theme switch

| Switch | Effect |
|---|---|
| `radius` | pill and menu corners 3/8/12; menu items 1/6/10 |
| `typeface` | labels and captions in Geist or Alexandria |
| `tile-style`, `bar-style` | none |

## Do / Don't

* Do say the scope in words; never a glyph alone.
* Do keep one scope control per page, in the header, never inside a panel.
* Don't apply anything when the view changes.
* Don't use `color.warn` or `color.error` for a computer that differs; it is information.

## Reference

`appearance`, `display-sleep` (All computers, "STUDIO MAC DIFFERS"), `display-sleep-scope` (menu open, "Studio Mac
only", "Overrides all computers", "Same as all computers"), `quick-actions` and `plugins` (fixed pill "Studio Mac only").
