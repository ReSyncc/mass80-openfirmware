# Page indicator

## Purpose

A slim row of marks at the bottom edge showing how many pager pages there are and which one is showing. It overlays
the page and never reserves layout height.

## Anatomy

N marks for N pager pages (2 to 8). Screen positions.

| Part | Position and size | Colour | Type |
|---|---|---|---|
| Row | width 16 x N + 8, x = 236 - 8 x N, y 460, h 4 | | |
| Current mark | 24 x 4; corners `radius.badge` capped at 2 | `color.accent` | |
| Other marks | 8 x 4, same corners | `color.track`; on an image `image.track` | |
| Gap | 8 (`space.2`) between marks | | |

| N | 2 | 3 | 4 | 5 | 6 | 7 | 8 |
|---|---|---|---|---|---|---|---|
| Row x | 220 | 212 | 204 | 196 | 188 | 180 | 172 |
| Row width | 40 | 56 | 72 | 88 | 104 | 120 | 136 |

The bottom edge is at y 464, the inner edge of the 16 px margin, so pixel shift cannot push it off the screen.

## Tokens used

`color.accent`, `color.track`, `image.track`, `radius.badge`, `space.2`.

## States

| State | What changes | Tokens |
|---|---|---|
| Visible | marks drawn; the current one wide | `color.accent`, `color.track` |
| On an image (Home) | other marks use the on-image track; the current one stays accent | `image.track`, `color.accent` |
| Hidden | not drawn, 10 s after the last touch; it returns on the next touch | |
| Strip open | replaced by the navigation strip | |
| Sub-page, folder page, confirmation page | not drawn | |
| Dimmed | no change | |

## Behaviour

* It is chrome: hidden 10 s after the last touch, shown again on a touch (the firmware's chrome rule, the same for
  every page). The reference shows Home with it visible and the other pages with it hidden; both are moments of
  this one rule.
* On Quick Actions it overlays the bottom 4 px of the grid.
* It has no touch target of its own (4 px). The navigation strip opens as described in
  `patterns/navigation.md`.
* On a page change the current mark moves in the same frame as the new page. No slide.

## Variants by theme switch

None that show: `radius.badge` is at least 2 in every set and the cap is 2, so all three sets look the same.
`tile-style`, `bar-style` and `typeface` do not apply.

## Repaint cost

| Change | Area | How often |
|---|---|---|
| Show or hide | row box, 88 x 4 = 352 px for five pages (0.15 %) | on the first touch after 10 s, and 10 s after the last |
| Page change | inside the full repaint of the page change | on a swipe |

## Do / Don't

* Do use one mark per pager page; sub-pages never add a mark.
* Don't make it taller to make it tappable; the strip is the tappable form.
* Don't animate the current mark between positions.

## Reference

`home-idle`, `home-media`, `home-two`, `home-noart`, `home-transport`, `home-none`, `syncing`.
