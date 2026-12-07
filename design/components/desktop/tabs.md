# Tabs

## Purpose

Switches between views of the same thing without leaving the page: Quick Actions pages (Main, Media, Dev tools)
and the keyboard preview screens (Home, Stats, Quick Actions). The selected tab is raised, never the accent.

## Anatomy

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Tab row | tabs 4 apart (`space.1`); left-aligned (Quick Actions toolbar, Appearance preview) or centred (theme editor preview) | none | |
| Tab | auto x 32 (`size.desktop-control`); padding 0 16, gap 8; corners `radius.desktop-control` | no fill | |
| Tab in a 270 px column (Appearance preview tabs) | padding 0 12 (`space.3`), so "Home", "Stats" and "Quick Actions" fit in Alexandria too | no fill | |
| Tab in the Quick Actions toolbar | padding 0 12 (`space.3`), so three page tabs, the add tab and Page options leave room for the Grid select in the 450 px column | no fill | |
| Label | one line ("Main" tab 63 wide at padding 16, 55 at padding 12; "Quick Actions" 120) | `color.text-2` | `type.desktop-body`, `weight.medium` |
| Selected tab | same box | `color.raise` | label `color.text` |
| Add tab (Quick Actions) | 32 x 32, padding 0 8; `plus` glyph 16, icon-only | glyph `color.muted` | |
| Overflow button | 32 x 32 quiet icon button, `chev` 16, after the last visible tab; opens a [Menu](menu.md) of the hidden tabs | glyph `color.text-2` | |
| Page options (Quick Actions) | 32 x 32 quiet icon button, `cog` 16, after the add tab; tooltip and accessible name "Page options"; opens the page menu of the selected tab under itself | glyph `color.text-2` | |
| Rename field | replaces the label in place: a 32 px text field ([Field](field.md)), as wide as the tab, at least 96 | per field | |

Positions in the reference: Quick Actions tabs at 268, 104 (toolbar row); Appearance preview tabs at 877, 165 inside
the Preview panel; theme editor tabs centred at y 125 inside the headless preview panel. Content under a tab row
starts 16 below it (`space.4`).

## Tokens used

`color.surface`, `color.surface-2`, `color.raise`, `color.text`, `color.text-2`, `color.muted`, `color.off`,
`color.accent`, `radius.desktop-control`, `size.desktop-control`, `space.1`, `space.2`, `space.4`,
`type.desktop-body`, `weight.medium`, `motion.desktop-hover`, `motion.desktop-ease-enter`,
`motion.desktop-ease-leave`.

## States

| State | What changes | Tokens |
|---|---|---|
| Default | as above | |
| Hover, unselected | fill one step above the ground: `color.surface` on `color.bg-app` (page tabs), `color.surface-2` inside a panel; label text | `color.surface`, `color.surface-2`, `color.text` |
| Hover, selected | no change | |
| Focus-visible | 2 px accent ring, 2 px gap, corners `radius.desktop-control` + 2 | `color.accent` |
| Pressed | fill raise, label text | `color.raise`, `color.text` |
| Selected | fill raise, label text, on the page and in panels alike | `color.raise`, `color.text` |
| Disabled | label off, no hover (a preview screen the theme cannot show) | `color.off` |
| Dragging (Quick Actions) | the dragged tab keeps its look and follows the pointer along the row; a 2 px accent bar marks the drop position | `color.accent` |
| Renaming | the label becomes a text field with an accent rim | `color.accent` |

## Behaviour

* Keyboard: the row is one tab stop on the selected tab. Left and Right move and select at once (automatic
  activation), Home and End jump to the ends; the overflow button, the add tab and Page options are separate tab
  stops after the row. Page options is how the page menu is reached without a pointer.
* Pointer: a click selects. Quick Actions page tabs also: double click renames (Enter commits, Escape cancels), drag
  reorders, right click opens a menu with Rename, Move left, Move right and Delete page (danger label); Page options
  opens the same menu for the selected tab. Its glyph is `cog`, never `chev`, which is the overflow button's. Page changes
  are part of the deck edit and are written by Save, so Delete page has no confirmation.
* The add tab creates a page named "Page <n>", selects it and starts renaming. At 16 pages (the deck contract's
  limit) it is disabled, stays focusable, and its tooltip reads "Quick Actions can have at most 16 pages."
* Overflow: when the tabs do not fit the row, the ones that do not fit move into the overflow menu; the selected tab
  is always visible.
* Colours change over `motion.desktop-hover`; the selection jumps, it never slides. Instant with reduced motion.

## Accessibility

* `role="tablist"` named by what it switches ("Quick Actions pages", "Preview screen"); tabs `role="tab"` with
  `aria-selected` and `aria-controls`; the content is a `tabpanel` labelled by its tab.
* Heard: "Media, tab, 2 of 3, not selected".
* Add tab: a button named "Add page" with the same tooltip.
* Contrast: label `color.text-2` on `color.bg-app` or `color.surface`; selected `color.text` on `color.raise` (7:1).

## Variants by theme switch

| Switch | Effect |
|---|---|
| `radius` | tab corners 3/8/12 |
| `typeface` | labels in Geist or Alexandria |
| `tile-style`, `bar-style` | none |

## Do / Don't

* Do use tabs for views of one object; use the [Sidebar](sidebar.md) for pages and a
  [Segmented control](segmented-control.md) for a setting.
* Do keep labels short and in the user's words.
* Don't fill the selected tab with the accent.
* Don't wrap tabs to a second row; use the overflow menu.

## Reference

`quick-actions`, `quick-actions-log` (page tabs with the add tab), `appearance` (preview tabs in a panel),
`theme-editor` (centred preview tabs). The selected tab is `color.raise` everywhere, on the page (Quick Actions "Main") and inside panels.
