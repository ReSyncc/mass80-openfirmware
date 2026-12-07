# Navigation on the keyboard

Screen geometry and costs: `screens/keyboard/navigation.md`.

## Pages

The keyboard is a pager. Pages in order: Home, Stats, Quick Actions, plugin pages (in install order), Settings.
**Settings is always the last page.** At most 8 pages, so at most 4 plugin pages.

* **Swipe** left or right to move between pages. Horizontal swipe only. There are no scrolling lists.
* A page change is a **cut**, not a slide. Only the page indicator moves.
* The pager does not wrap: swiping past the first or last page does nothing.
* Every page works without a computer (see `absent-data.md`).

## Page indicator

A slim row of marks at the bottom edge, overlaying the page (it never reserves layout height).
Spec: `components/keyboard/page-indicator.md`.

* One mark per page: the current page 24 x 4 in `color.accent`, the others 8 x 4 in `color.track`, 8 px apart;
  88 x 4 for five pages, centred, y 460 to 464. Over an image (Home), the others use `image.track` and the
  current one stays `color.accent`.
* It is chrome: hidden 10 s after the last touch and shown again on a touch, on every page. On Quick Actions it
  overlays the bottom edge of the grid.

## Navigation strip

The indicator's expanded form: one glyph per page. Spec: `components/keyboard/navigation-strip.md`.

* x 16 to 464, y 400 to 464, `color.surface-2` with a `color.line` rim, corners `radius.card`.
* Equal, contiguous targets across the 448 px (89 or 90 px for five pages, 56 px for eight). 28 px glyphs: the
  current page's glyph in `color.accent` on a `color.raise` pill (72 x 48; narrower when targets are under
  80 px), the others in `color.text-2`.
* Opens with a swipe up from the bottom edge on any page, or a tap on the indicator band on Home.
* Tap a glyph to go to that page. The strip hides 10 s after the last touch, at once after a selection, and on a
  tap outside it.
* It repaints only its own band. Flat fills; no scrim over the page.

## Settings and sub-pages

* Settings is the last page of the pager. It lists rows: Brightness, Sleep now, Keep awake, Theme, About.
* A row with a chevron opens a **sub-page**. Sub-pages are not in the pager; the indicator and the strip are
  hidden.
* A sub-page header has a **back control** at the left (arrow glyph plus the uppercase mono page name) and the
  computer chip at the right. Its hit area is at least 56 x 56 from the screen corner and covers the name.
* Back returns to the parent page. **A swipe on a sub-page does nothing**; only Back leaves it.
* A folder in Quick Actions is a sub-page whose first tile is Back (the Back tile replaces the header).

## Confirmation: full page, never a pop-up

A dimmed full-screen scrim is too costly. Confirmation is a **full page** that replaces the screen: a glyph tile,
one question in `type.text-m`, up to two lines of consequence in `type.mono-s` uppercase, a primary button
(`color.accent` fill, `color.on-accent` text), an optional secondary button (`color.surface-2`) and a "Cancel"
text button at the bottom. Cancel returns to where the user came from. Examples: Restart, Restart in safe mode.
Spec: `components/keyboard/confirmation-page.md`.

## Waking

First touch on a dark, dimmed or ambient screen **only wakes** the keyboard. It does not press a button, move a
page or open the strip. The second touch acts.

## Do and don't

* Do keep the same position for the same control on every page.
* Do keep Back at the top left on every sub-page.
* Don't add pop-ups, dropdowns or toasts that need a tap to dismiss. Toasts disappear by themselves.
* Don't put destructive actions on the first level of Settings. They are under About, behind a confirmation.
* Don't use vertical paging.

## Open points

* The gesture that opens the strip (swipe up from the bottom edge, or a tap on the indicator band on Home) is a
  proposal; the reference shows the open strip only.
* With eight pages the strip targets are 56 px with no gap between them: the 56 px floor holds, the 8 px gap rule
  does not.
