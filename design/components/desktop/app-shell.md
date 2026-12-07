# App shell

## Purpose

The window every desktop page lives in: a fixed sidebar on the left and a vertically scrolling content area.
It also states, once in full, the rules every desktop component shares: focus, hover, press, disable, motion, type.

## Anatomy

Reference window 1200 x 760. Window coordinates.

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Window | 0, 0, 1200, 760; minimum 960 x 600 | `color.bg-app` | |
| Sidebar | 0, 0, 236 (`size.desktop-sidebar`), full height; 1 px right edge inside the 236 | `color.bg-side`, edge `color.line` | [Sidebar](sidebar.md) |
| Content area | 236, 0, rest of the width, full height; padding 24 top and bottom (`space.6`), 32 left and right (`space.8`) | `color.bg-app` | |
| Page header | 268, 24, content width, at least 56 high (`size.desktop-header`) | | [Page header](page-header.md) |
| Body | 268, header bottom + 24 (`space.6`): y 104 at 1200 x 760, 632 high | | per page spec |
| Panels | in the body, 16 apart in both directions (`space.4`) | | [Panel](panel.md) |
| Toast region | centred on the content area; bottom edge 24 above the window bottom | | [Toast](toast.md) |
| Scrim and dialog | the whole window, above the sidebar and the content | `desktop.scrim` | [Dialog](dialog.md) |
| macOS drag band | content area y 0 to 24; sidebar y 0 to 48 | no fill | |

Content width = window width - 236 - 64: 900 at 1200, 740 at 1040, 660 at 960.

| Text role | Token | Weight | Face |
|---|---|---|---|
| Page title | `type.desktop-title` (25/32, tracking -0.5) | `weight.bold` | Geist |
| Panel and dialog title, emphasis | `type.desktop-emphasis` (16/24) | `weight.semibold` | Geist |
| Body, descriptions, values in prose | `type.desktop-body` (13.5/20) | `weight.regular` | Geist |
| Navigation, labels, list titles, field labels | `type.desktop-body` or `type.desktop-caption` | `weight.medium` | Geist |
| Buttons | `type.desktop-body` | `weight.semibold` | Geist |
| Captions, hints, sub-labels | `type.desktop-caption` (12/16) | `weight.regular` | Geist |
| Uppercase label | `type.desktop-caption`, uppercase, tracking 1 (that of `type.mono-s`), `color.muted` | `weight.medium` | Geist Mono |
| Values, ids, paths, times, key caps | the role's size | as the role | Geist Mono |

Numerals: every digit in the window uses tabular figures (`font-variant-numeric: tabular-nums` on the window and
everything in it, in Geist, Geist Mono and Alexandria alike), so a changing value never moves its neighbours. A
component that sets a `font` shorthand must keep it, because the shorthand resets the feature.

Fonts are the vendored variable files in `design/assets/fonts/` (Geist, Geist Mono, Alexandria, weights 100 to 900),
bundled with the app. Glyphs are Lucide 1.72.0, the subset vendored in `design/assets/icons/`; specs name each glyph
by its reference name in `design/assets/icons/map.json` (for example `chev` for chevron-down, `about` for an info
note). Sizes: 16 px inline and in 32 px controls, 14 in 28 px controls, chevrons in fields and the stepper, 20 for
the back control and in 40 px icon tiles, 24 in the keyboard card, 28 in empty-state heroes. Stroke 2 px, round
caps, `currentColor`.

## Tokens used

`color.bg-app`, `color.bg-side`, `color.surface`, `color.surface-2`, `color.raise`, `color.line`, `color.text`,
`color.text-2`, `color.muted`, `color.off`, `color.accent`, `desktop.scrim`, `shadow.desktop-float`,
`size.desktop-sidebar`, `size.desktop-header`, `size.desktop-control`, `size.desktop-control-s`,
`size.desktop-focus-ring`, `size.desktop-focus-gap`, `space.4`, `space.6`,
`space.8`, `type.desktop-title`, `type.desktop-emphasis`, `type.desktop-body`, `type.desktop-caption`, `type.mono-s`,
`weight.regular`, `weight.medium`, `weight.semibold`, `weight.bold`, `motion.desktop-hover`, `motion.desktop-panel`,
`motion.desktop-ease-enter`, `motion.desktop-ease-leave`.

## States

| State | What changes | Tokens |
|---|---|---|
| Linked | sidebar card "Connected"; pages show their content | |
| Connecting, service down, no keyboard, safe mode | the sidebar stays; the body shows the matching empty state or banner (page specs) | |
| Window narrower than 1040 | two-column pages stack into one column, left column first; fixed-width columns become full width | |
| Content taller than the window | the body scrolls; the sidebar and the page header do not move | |
| Window inactive | no change; the OS greys the macOS traffic lights | |
| Theme changes | every `--m80-*` variable is replaced at once; one repaint, no colour transition | |

## Behaviour

* **Resize.** Minimum window 960 x 600, enforced by the window. The sidebar is always 236 wide and full height and
  never scrolls away. The body is the only scroll container: vertical only, never horizontal at or above the
  minimum width. The page header stays in place; the body scrolls under it and is clipped at its own box (y 104 to
  736 at 1200 x 760), and a page taller than the body ends 24 px under its last panel. A panel may stay in place
  while the body scrolls (sticky), as Appearance's Preview does. Below a 1040 px window, two-column pages stack.
* **Focus ring**, every interactive element: a 2 px ring (`size.desktop-focus-ring`) in `color.accent`, 2 px
  outside the element (`size.desktop-focus-gap`), corners = the element's radius + 2. Keyboard focus only (`:focus-visible`), never after a pointer click. `size.ring` (3) is the selection ring,
  not focus.
* **Tab order:** the sidebar navigation (one stop), the page header (back control, then its right-hand controls
  left to right), the body in reading order (left column top to bottom, then the right column), toast actions.
  Escape closes the topmost float (tooltip, menu, dialog) and returns focus to its opener.
* **Hover** raises the fill one step on the ladder `color.surface` -> `color.surface-2` -> `color.raise`. An
  element with no fill takes the step above what it sits on: on a `color.surface` panel `color.surface-2`, on
  `color.bg-app` or `color.bg-side` `color.surface`. Its label goes to `color.text`. Exceptions, named in their specs:
  primary and solid danger buttons do not change; a text field changes its rim to `color.text-2`; an unselected
  segment changes only its label.
* **Pressed:** `color.raise` fill, rim hidden (rim in `color.raise`), content `color.text`; a danger label keeps
  `color.error`.
* **Disabled:** content `color.off`; ignores pointer and keyboard and is skipped by Tab. A disabled control that
  explains itself with a tooltip stays focusable with `aria-disabled="true"`.
* **Selected** segments and tabs: `color.raise` fill, `color.text` label, never the accent.
* **One primary per page:** exactly one accent-filled button. A dialog may hold its own; the page under the scrim
  is inert.
* **Hit areas:** at least 28 px (`size.desktop-control-s`) for small controls, 32 px (`size.desktop-control`)
  otherwise. Smaller visuals get a transparent hit area of that size.
* **Motion:** hover and press colours change over `motion.desktop-hover` (120 ms), entering with
  `motion.desktop-ease-enter`, leaving with `motion.desktop-ease-leave`. Floats (menu, tooltip, toast, dialog and
  scrim) enter over `motion.desktop-panel` (200 ms) with `motion.desktop-ease-enter` and leave over
  `motion.desktop-panel` with `motion.desktop-ease-leave`. Nothing else animates; values never tween.
* **Reduced motion:** with `prefers-reduced-motion: reduce` every transition and animation is removed and every
  state change is instant.
* **Elevation:** only floats carry `shadow.desktop-float`; only the dialog scrim (`desktop.scrim`) is translucent.
* **Theme:** the app wears the keyboard's theme: the resolved theme's colours as `--m80-<key>` on the root element
  with `data-theme`, `data-tile`, `data-radius`, `data-bar`, `data-typeface` (theme contract, "Desktop app"). Until a
  theme arrives the built-in Graphite applies. Dark by default; Paper is light, so no colour is ever hard-coded.
* **macOS:** the OS draws the traffic lights (12 px, 8 apart, at x 20, y 16) over the sidebar; the drag band is the
  top 48 px of the sidebar and the top 24 px of the content area. **Windows:** the window controls are the system's
  at the top right; the sidebar keeps the same top band (y 0 to 48) empty so both platforms share one layout.

## Accessibility

* Landmarks: the sidebar is a `nav` named "Sections"; the content area is `main`. One `h1` per page (the page
  title); panel titles are `h2`. The document title is "<Page title> · MASS80".
* Every state change that matters (connection, saving, transfer done) is announced through a polite live region
  (the sidebar card, the page's save pill, the toast region).
* Contrast: `color.text` passes 7:1 and `color.muted` 4.5:1 on `color.bg`, `color.surface` and `color.surface-2`
  (theme validation). `color.bg-app` and `color.bg-side` are not checked by validation; they sit within one step of
  `color.bg` in all five themes. `color.off` is never used for text the user must read.

## Variants by theme switch

| Switch | Effect |
|---|---|
| `radius` | every control and panel corner (`radius.desktop-control` 3/8/12, `radius.desktop-panel` 4/12/18) |
| `typeface` | Geist roles become Alexandria; mono roles stay Geist Mono |
| `tile-style` | icon tiles, mini tiles and stat cards only (their specs) |
| `bar-style` | bars only ([Bar and storage bar](storage-bar.md)) |

## Do / Don't

* Do take every colour from a token; the same code must work in all five themes.
* Do keep the sidebar and the page header in place in every state; only the body changes.
* Don't add a second scroll container inside a page, except a table or log panel with its own fixed height.
* Don't animate a theme change, a value or a layout change.

## Reference

Every page: `overview`, `overview-notices`, `overview-incident`, `appearance`, `appearance-home`, `appearance-sound`,
`appearance-add`, `theme-editor`, `stats`, `quick-actions`, `quick-actions-log`, `quick-actions-imported`, `plugins`,
`plugins-empty`, `display-sleep`, `display-sleep-scope`, `files`, `files-delete`, `computers`, `device`,
`device-service-notes`, `state-service-starting`, `state-service-stopped`, `state-service-failed`,
`state-service-details`, `state-service-crashed`, `state-service-wrong-version`, `state-no-keyboard`, `state-port-busy`,
`state-two-keyboards`, `state-safe-mode`. The body scrolled under a fixed header: `appearance-home`,
`appearance-sound`, `state-two-keyboards`. A body taller than the window, shown from its top: `overview-notices`,
`overview-incident`, `device-service-notes`, `state-safe-mode`.
