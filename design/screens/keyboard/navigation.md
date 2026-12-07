# Navigation

## Purpose

How the user moves between pages: the pager and its order, the page indicator, the navigation strip, sub-pages and
Back. The rules are in `patterns/navigation.md`; this file gives the screen geometry and the costs.

## Layout

| Region | x | y | w | h |
|---|---|---|---|---|
| Pager page | 0 | 0 | 480 | 480 |
| Header row (pages that have one) | 16 | 16 | 448 | 24 |
| Back hit area (sub-pages) | 0 | 0 | max(56, name right edge + 8) | 56 |
| Page indicator, N pages | 236 - 8 x N | 460 | 16 x N + 8 | 4 |
| Indicator band (opens the strip on Home) | 16 | 424 | 448 | 56 |
| Swipe-up start band (opens the strip) | 0 | 440 | 480 | 40 |
| Navigation strip | 16 | 400 | 448 | 64 |
| Strip target k of N | 16 + floor(k x 448 / N) | 400 | floor((k + 1) x 448 / N) - floor(k x 448 / N) | 64 |

**Page order.**

| Order | Page | Strip glyph | Header label |
|---|---|---|---|
| 1 | Home | `home` | none |
| 2 | Stats | `chart` | "SYSTEM" |
| 3 | Quick Actions | `grid` | none |
| 4 to 7 | Plugin pages, in install order | `plug` | the plugin's name |
| last | Settings | `cog` | "SETTINGS" |

At most 8 pager pages (`UI_MAX_SCREENS`), so at most 4 plugin pages. Sub-pages (Theme, About, folder pages,
confirmations) are not in the pager and add no mark.

**Life of the device.** The pager is not the first thing shown.

| Moment | Screen | In the pager |
|---|---|---|
| Power-on, until start-up finishes | [Start-up screen](boot.md): boot ring, wordmark, version; no indicator, no strip, touch does nothing | no |
| Start-up finished | Home, as a cut (one full repaint) | page 1 |
| Start-up ends in safe mode | the safe-mode screen ([System screens](system.md)), never announced on the start-up screen | no |
| Restart confirmed | the start-up screen with "RESTARTING" (or "RESTARTING IN SAFE MODE") until the reset, then a new start | no |
| Display ambient | the ambient clock overlay ([System screens](system.md)) | no |

## Components used

* [Page indicator](../../components/keyboard/page-indicator.md)
* [Navigation strip](../../components/keyboard/navigation-strip.md)
* [Screen scaffold](../../components/keyboard/screen-scaffold.md) (back control)
* [Tile](../../components/keyboard/tile.md) (Back tile on folder pages)
* [Confirmation page](../../components/keyboard/confirmation-page.md)
* [Boot ring](../../components/keyboard/boot-ring.md) (start-up screen, before the pager)

## Data shown and its source

| Data | Source |
|---|---|
| Page list and order | the firmware's screen registry (built-in pages) and the connected computer's plugins (install order) |
| Current page | the pager; reported over the link (`dbg.screen`, deck PAGE) |
| Chrome visibility | the firmware's chrome rule: hidden 10 s after the last touch, shown on a touch |

## States

| State | What shows | Reference |
|---|---|---|
| Page at rest | page only; indicator hidden after 10 s | `stats`, `deck`, `settings` |
| Just touched | page and indicator | `home-idle` |
| Strip open | strip over y 400 to 464; current page pill in raise with an accent glyph | `nav-strip` |
| Sub-page | back control in the header, no indicator, no strip; a swipe does nothing | `settings-theme`, `settings-about` |
| Folder page | Back tile first, no indicator, no strip; a swipe does nothing | `deck-folder` |
| Confirmation | no header, no indicator; Cancel returns | `restart` |
| Dark or dimmed | the first touch only wakes; it never changes page or opens the strip | |
| Starting up | the start-up screen, before Home; no pager, no swipe, no strip | `boot-start` |

## Repaint budget

| What changes | How often | Area px | % of 230,400 |
|---|---|---|---|
| Page change (swipe or strip) | on the gesture | 230,400 | 100, one-off full repaint |
| Sub-page open, Back | on tap | 230,400 | 100, one-off full repaint |
| Indicator show or hide (five pages) | on touch, 10 s later | 352 | 0.15 |
| Strip open or close | on the gesture, 10 s later | 28,672 | 12.4 |
| Strip pill moves (swipe while open) | on a swipe | 6,912 | 3.0 |
| Strip target pressed | on touch | 3,456 | 1.5 |
| Start-up screen to Home | once per start | 230,400 | 100, one-off full repaint |

A page change never coincides with another full repaint: a background change or pixel-shift step due in the same
frame waits for the next.

## Open points

* The gesture that opens the strip (swipe up from the bottom edge, or a tap on the indicator band on Home) is a
  proposal; the reference shows the open strip only.
* With eight pages the strip targets are 56 px with no gap between them, which meets the 56 px floor but not the
  8 px gap rule.
