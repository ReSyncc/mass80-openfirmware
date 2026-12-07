# Plugin kit

Third-party plugins may add pages to the keyboard. The kit is the small set of components they may use. Its
defaults look native, so a plugin page cannot be told apart from a built-in one by style.

## Components in the kit

| Component | Use | Spec |
|---|---|---|
| Scaffold | Page frame: header with an uppercase mono label at the left and the computer chip at the right | `components/keyboard/screen-scaffold.md` |
| Stat row | Label, sub-label, value with unit, bar; row or card per theme | `components/keyboard/stat.md` |
| Tile | A Quick Actions style button: push, toggle or folder | `components/keyboard/tile.md` |
| List row | Plain, with value, with chevron, with a control, key-value | `components/keyboard/list-row.md` |
| Value | A number with its unit, in the numeral faces (the value part of a stat or a key-value row) | `components/keyboard/stat.md` |
| Bar | Segmented or solid, chosen by the theme, not by the plugin | `components/keyboard/bar.md` |
| Chip | Status label with a dot | `components/keyboard/chip.md` |
| Button | Plain button and pill button | `components/keyboard/button.md` |

Nothing else is in the kit. No free drawing, no custom widgets. Images only on tiles: a tile's icon, or a
full-colour image (not tinted) at the glyph size or filling the tile. Components not listed (widget panel, media
widget, clock, toast, confirmation page, theme card) belong to the system.

## Rules that keep it native

1. **Tokens only.** Every colour, size, radius and spacing is a token. A plugin states a hue as an index 0 to 8
   and never a colour value; only a full-colour tile image carries its own colours.
2. **Colour only through hues.** No custom colours outside the eight hues and neutral, the accent and the status
   colours. A plugin cannot name `color.error` for decoration; status colours are set by component state.
3. **Type scale only.** Text uses `type.text-s`, `type.text-m`, `type.mono-s`, `type.mono-m`, `type.num-m` or
   `type.num-l`. The clock tokens are not available. No other size. 14 px floor.
4. **Layout from the scaffold.** Content starts at y 48 and uses the 448 px width; positions come from the
   components and the spacing scale (`space.1` to `space.8`). No absolute positions.
5. **No scrolling in v1.** A plugin page shows at most 6 list rows, and the rows must fit between y 48 and 464
   (416 px): for example 6 key-value rows (336 px) or 5 standard rows (360 px). A page that does not fit is
   refused by the kit, not cut.
6. **Theme switches are not the plugin's concern.** It never reads or sets `tile-style`, `radius`, `bar-style`
   or `typeface`. The components apply them.
7. **All states supplied.** The plugin provides data; the components provide live, stale, absent and pressed
   looks (see `foundations/states.md`). A plugin must say when a value is absent rather than sending zero.
8. **Touch rules hold.** 56 px minimum target, 8 px gaps, the grid formula for Quick Actions style layouts.
9. **Words follow `foundations/wording.md`.** The plugin provides text; text that does not fit is cut by the
   component and ends with "...".
10. **No full-screen takeover.** A plugin page is one page in the pager, after Quick Actions and before Settings,
    in install order, with a back control on its sub-pages. It cannot hide the navigation, hold the screen awake,
    or show a pop-up.
11. **Repaint-aware.** A plugin updates values, not layouts. Updates arrive at most once per second per
    component and repaint only that component.
12. **Installed for all, turned on per computer.** A plugin package is installed onto the keyboard and shared by
    every computer. Whether it is turned on, and its settings, belong to each computer's profile. Its optional
    computer part is installed on each computer separately. A plugin page keeps its place in the pager; with no
    computer connected it shows the empty state (`components/keyboard/empty-state.md`).

## Defaults

* Header label: the plugin's name in uppercase mono.
* Strip glyph: `plug`.
* Hue: neutral (index 0) until set.
* Unset value: absent (the long dash glyph).

## Example

A plugin that shows three values: scaffold with label "WEATHER", three stat rows (label, value in `type.num-l`,
hues 6, 3 and 1), computer chip at the right. A plugin button that triggers an action: a tile with an icon from
the Lucide set and a hue, or with a full-colour image. Nothing else.

## Do and don't

* Do declare data (values, labels, hue indices) and let the system draw it.
* Do test the plugin in all five themes; it must work with every switch.
* Don't ship fonts, full-colour chrome icons, or raw bitmaps for layout.
* Don't plan for more than four plugin pages on one keyboard (8 pages in all).

## Open points

* The plugin data format (how a plugin declares pages) is not part of this design; it is a contract.
