# Menu

## Purpose

A floating list of choices opened from a control: the scope menu, select options, the tab overflow, the Add image
menu on Appearance and context menus (right click on a Quick Actions page tab). It closes as soon as a choice is made.

## Anatomy

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Box | 280 wide (scope menu); select menus as wide as their field (at least 160); padding 4 (`space.1`); corners `radius.desktop-control` | `color.surface-2`, 1 px rim `color.line`, `shadow.desktop-float` | |
| Item | full inner width; padding 8 12 (`space.2`, `space.3`), gap 12; corners `radius.desktop-control` minus 2 (1/6/10); 36 high with one line, 68 with a two-line caption | no fill | |
| Leading slot | 16 x 16, 2 px from the item's top line: `check` on the current choice, an item glyph, or blank | check `color.accent`; item glyph `color.text-2` | |
| Item title | one line | `color.text` | `type.desktop-body`, `weight.medium` |
| Item caption (optional) | under the title, wraps | `color.muted` | `type.desktop-caption` |
| Shortcut (optional) | right-aligned | `color.muted` | `type.desktop-caption`, Geist Mono |
| Separator | 1 px, 4 above and below | `color.line` | |
| Section label ("STARTERS") | full inner width, padding 8 12 4, 28 high; uppercase label, written in sentence case | `color.muted` | Geist Mono `type.desktop-caption`, `weight.medium`, tracking 1 (that of `type.mono-s`) |
| Picture item (Add image starters) | 48 high: padding 8 12, gap 12, items centred; a 32 x 32 thumbnail in place of the leading slot (corners `radius.desktop-control` minus 2, 1 px `color.line` outline), the title, an optional end slot | picture content; title `color.text` | `type.desktop-body`, `weight.medium` |
| End slot ("Added") | right-aligned, gap 4: 14 px `check`, the word | `color.muted`; `color.off` on a disabled item | `type.desktop-caption` |
| Danger item ("Delete page") | as an item | title `color.error` | |

Placement: 8 below a header or toolbar control (the scope menu at y 64 under a pill ending at y 56) and 4 below a
field; the right edge on the anchor's right edge when the anchor is in the right half of the window, else the left
edges align; above the anchor when there is no room below. A context menu opens with its top left at the pointer.
Maximum height: the window height minus 16; longer lists scroll inside the box.

## Tokens used

`color.surface-2`, `color.raise`, `color.line`, `color.text`, `color.text-2`, `color.muted`, `color.off`,
`color.accent`, `color.error`, `shadow.desktop-float`, `radius.desktop-control`, `space.1`, `space.2`, `space.3`,
`type.desktop-body`, `type.desktop-caption`, `type.mono-s` (tracking only), `weight.medium`, `motion.desktop-panel`,
`motion.desktop-hover`, `motion.desktop-ease-enter`, `motion.desktop-ease-leave`.

## States

| State | What changes | Tokens |
|---|---|---|
| Item, default | no fill | |
| Item, highlighted (hover or arrow keys) | fill raise | `color.raise` |
| Item, focus-visible (arrow keys) | fill raise plus the 2 px accent ring, 2 px gap, corners 3/8/12 (radius + 2); it fits inside the box's 4 px padding | `color.raise`, `color.accent` |
| Item, pressed | fill raise, title text | `color.raise`, `color.text` |
| Item, current choice | check in accent in the leading slot | `color.accent` |
| Item, disabled | title, caption and glyph off; skipped by the arrow keys; a caption may say why | `color.off` |
| Loading | one item "Loading…" in muted, not selectable | `color.muted` |
| Empty | one item "Nothing to show" in muted, not selectable | `color.muted` |

## Behaviour

* Opening: from its control (click, Enter, Space, Down) with the current choice highlighted, or the first item.
  Focus moves into the menu.
* Keys: Up and Down move and wrap; Home and End; typing letters jumps to the next matching title; Enter or Space
  chooses and closes; Escape closes without a choice and returns focus to the control; Tab closes and moves on.
* Pointer: hover highlights; a click chooses; a click outside closes. Right click on a context target opens its
  menu; the Menu key and Shift+F10 open it from the keyboard.
* Enters over `motion.desktop-panel` with `motion.desktop-ease-enter` (fade); leaves over `motion.desktop-panel` with
  `motion.desktop-ease-leave`; highlights change over `motion.desktop-hover`. All instant with reduced motion.
* One menu open at a time; opening a menu closes any tooltip.

## Accessibility

* `role="menu"` with items `menuitem`, `menuitemradio` (scope, select options, with `aria-checked`) or
  `menuitemcheckbox`; separators `role="separator"`. Select menus use `listbox` and `option` ([Field](field.md)).
* The opening control has `aria-haspopup` and `aria-expanded`.
* A caption is the item's description. Heard: "Studio Mac only, checked, Only while the keyboard is connected to
  Studio Mac, 2 of 2".
* Contrast: titles `color.text` on `color.surface-2` and on `color.raise` (7:1); captions `color.muted` on
  `color.surface-2` (4.5:1).

## Variants by theme switch

| Switch | Effect |
|---|---|
| `radius` | box 3/8/12, items 1/6/10 |
| `typeface` | titles and captions in Geist or Alexandria; shortcuts stay mono |
| `tile-style`, `bar-style` | none |

## Do / Don't

* Do keep titles to a few words and put the explanation in the caption.
* Do mark the current choice with the check, not with a fill.
* Don't nest submenus.
* Don't put a destructive item first; put it last, after a separator.

## Reference

`display-sleep-scope` (scope menu: two items with captions, check on "Studio Mac only", "All computers"
highlighted), `appearance-add` (Add image menu: an item with a glyph and caption, a separator, the section label, six
picture items, two disabled with "Added", "Phase" highlighted; opened above its tile).
