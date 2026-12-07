# Theme card and wallpaper thumbnail

## Purpose

The pickers on Appearance: a theme card shows a theme on its own keyboard screen before it is applied; a wallpaper
thumbnail shows one picture (the person's or a starter). The New theme and Add image tiles end each set.

## Anatomy

**Theme grid**: four equal columns in the Theme panel (123.5 wide at the reference size), gap 12 (`space.3`). Order:
Graphite, Slate, Midnight, Ember, Paper, then user themes in `theme.list` order, then New theme.

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Card | column width x 152, padding 8, corners `radius.desktop-panel` | `color.surface-2`, 1 px rim `color.line` | |
| Preview | 8, 8, 106 x 106: [Device preview](device-preview.md) of the Quick Actions screen in the card's own theme; corners `radius.desktop-panel` minus 4 (0, 8, 14) | the card's theme | |
| Footer | 8 under the preview, 20 high, padding 0 4, gap 8 | | |
| Name | footer left | `color.text` | `type.desktop-body`, `weight.medium` |
| Scheme | footer right: "Dark" or "Light" (built-in, not current) | `color.muted` | `type.desktop-caption` |
| Edit link | footer right on a user theme: "Edit" ([Button](button.md), link) | `color.text-2` | `type.desktop-caption`, `weight.medium` |
| Check (current theme) | footer right (left of Edit on a user theme), 20 x 20, corners `radius.desktop-control` minus 2 (1, 6, 10); 14 px `check` glyph | `color.accent`; glyph `color.on-accent` | |
| Selection ring (current theme) | `size.ring` wide, `size.ring-gap` outside the card, concentric corners | `color.text` | |
| New theme tile | same size; transparent; 1 px dashed rim; centred column, gap 8: 20 px `plus`, "New theme" | rim `color.line`; glyph `color.muted`; label `color.text-2` | `type.desktop-body`, `weight.medium` |
| Needs fixing (stored user theme that fails validation) | the preview area filled, a 16 px `alert` glyph centred, "Needs fixing" 8 under it | `color.surface`; glyph `color.warn`; text `color.muted` | `type.desktop-caption` |

**Wallpaper grid**: 64 px columns, gap 12; hint 8 under the grid: "PNG or JPEG. Pictures are cropped to 480 × 480 and
darkened so the clock stays readable." (`type.desktop-caption`, `color.muted`; it wraps to two lines in Alexandria).
The list mixes the person's pictures and the built-in starters (Contour, Phase, Orbit, Tide, Fold, Lanes: the
artwork in `design/assets/wallpapers/`), in rotation order.

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Thumbnail | 64 x 64, corners `radius.desktop-control`, clipped; the processed picture scaled down | picture content; 1 px outline `color.line` | |
| Current | selection ring `size.ring` wide, `size.ring-gap` outside; check 20 x 20 at top 4, right 4 (`space.1`), 12 px glyph | ring `color.text`; check `color.accent`, glyph `color.on-accent` | |
| Add image tile | 64 x 64, 1 px dashed rim, centred column, gap 4: 16 px `plus`, "Add image"; opens the Add image [menu](menu.md) | rim `color.line`; glyph `color.muted`; label `color.text-2` | `type.desktop-caption` |
| Add image tile, menu open | the dashed rim in text-2, label text | rim `color.text-2`; label `color.text` | |
| Processing | a new picture's slot, filled, until the computer has made the 480 x 480 image | `color.surface-2` | |

## Tokens used

`color.surface`, `color.surface-2`, `color.raise`, `color.line`, `color.text`, `color.text-2`, `color.muted`,
`color.accent`, `color.on-accent`, `color.warn`, `radius.desktop-panel`, `radius.desktop-control`, `size.ring`,
`size.ring-gap`, `type.desktop-body`, `type.desktop-caption`, `weight.medium`, `space.1`, `space.2`, `space.3`,
`motion.desktop-hover`, `motion.desktop-ease-enter`, `motion.desktop-ease-leave`, `size.desktop-focus-ring`, `size.desktop-focus-gap`.

## States

| State | What changes | Tokens |
|---|---|---|
| Default | as above | |
| Hover (card) | fill one step up | `color.raise` |
| Hover (New theme, Add image) | fill one step above the panel; label `color.text` | `color.surface-2`, `color.text` |
| Hover (thumbnail) | a 3 px ring 3 px outside | `color.muted` |
| Focus-visible | 2 px ring, 2 px gap; on the current card or thumbnail it sits 2 px outside the selection ring (8 px from the edge) | `color.accent`, `size.desktop-focus-ring`, `size.desktop-focus-gap` |
| Pressed (card, tiles) | fill raise, rim hidden, label text | `color.raise`, `color.text` |
| Selected (current) | selection ring and check | `color.text`, `color.accent` |
| Applying | the ring and check move only when the `theme` notification `active` confirms; the app re-themes at the same moment | |
| Apply failed | a toast: "Could not apply <name>: <reason>"; the ring stays where it was | |
| Needs fixing | as in the anatomy; a click opens the editor instead of applying | `color.warn` |

## Behaviour

* **Keyboard.** The theme grid is one Tab stop with roving focus (arrow keys by row and column, Home, End). Enter or
  Space applies the focused theme; focus moving does not apply anything. Tab from a user theme's card reaches its
  Edit link, then the next group. The wallpaper grid works the same way; Enter, Space or Down on Add image opens its
  menu with focus on "Choose a picture…".
* **Pointer.** A click on a card applies the theme with `theme.set` in the page's scope
  ([Scope control](scope-control.md)). Edit opens the theme editor. New theme opens the editor on a copy of the
  current theme with the name "New theme". A click on a thumbnail makes it the wallpaper. A click on Add image opens
  the menu: "Choose a picture…" (the file chooser for PNG and JPEG, then the crop dialog) or one of the six starters;
  a starter already in the list is disabled with "Added".
* **Data.** Cards come from `theme.list`; a card whose `theme` is null (its `errors` not empty) is "Needs fixing".
  Thumbnails come from `imaging.get` (the list, in rotation order) and `imaging.image {"id", "size": 128}`; the menu's
  starters from `Wallpapers.starters`. Adding is `imaging.add {"path", "crop"}` or `imaging.add {"starter"}`,
  choosing and moving `imaging.set {"wallpapers"}`, removing `imaging.remove {"id"}`
  ([Appearance](../../screens/desktop/appearance.md)).
* **Timing.** Hover fills use `motion.desktop-hover`; `prefers-reduced-motion: reduce` makes them instant.
* Hit areas: a whole card (123.5 x 152) and a whole thumbnail (64 x 64).

## Accessibility

* Each card is a button named "<name>, dark theme" with `aria-pressed="true"` on the current one ("Graphite, dark
  theme, in use"). The preview inside is `aria-hidden`. "Needs fixing" adds ", needs fixing" to the name.
* Thumbnails are buttons named by the picture's file name, `aria-pressed` on the current one.
* The check pairs the ring, so the current choice does not depend on colour.

## Variants by theme switch

| Switch | Effect |
|---|---|
| `radius` | card, check and thumbnail corners (the active theme); the preview's own corners (the card's theme) |
| `tile-style`, `bar-style`, `typeface` | inside each preview, from the card's own theme; the footer follows the active theme |

## Do / Don't

* Do draw every card from its own resolved theme and keep the ring and footer in the active theme.
* Do apply on click; a theme change is easy to undo by clicking the previous card.
* Don't put Delete on a card; it lives in the theme editor behind a confirmation.
* Don't show a thumbnail before the computer has processed the picture.

## Reference

`appearance` (Graphite current, Tide with Edit, New theme; Dunes current, the Contour and Lanes starters, Add
image), `appearance-add` (the Add image menu open). Paper and Slate renders show the light and `round` forms. Hover,
Needs fixing and processing states are not rendered; the crop dialog and the thumbnail menu are specified on the
Appearance page.
