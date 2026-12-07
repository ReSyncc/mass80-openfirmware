# Panel

## Purpose

The one container for page content: a flat `color.surface` block with a hairline rim, a head with a title and
optional right-hand items, an optional one-line description, and a body.

## Anatomy

Relative to the panel. Panels sit in the body 16 apart (`space.4`).

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Body box | width from the page layout; height from content or the layout; corners `radius.desktop-panel` | `color.surface`, 1 px rim `color.line` | |
| Padding | 20 on all sides (`space.5`) | | |
| Head | 20, 20, width - 40, at least 24; gap 12 (`space.3`); items centred | | |
| Title | first in the head; one line, no wrap | `color.text` | `type.desktop-emphasis` (16/24), `weight.semibold` |
| Head right group | right edge at width - 20; gap 8 (`space.2`): links, status pills, small buttons, captions, a segmented control | per component | |
| Head caption (count, rate, scope, reason) | in the right group | `color.muted` | `type.desktop-caption` |
| Gap under the head | 16 (`space.4`) | | |
| Description | 8 under the head, 16 above the body; wraps | `color.muted` | `type.desktop-body` |
| Body | under the head or description; rows directly under them carry no top hairline | per content | |
| Sub-heading | 20 above, 16 padding above with a 1 px top hairline, 4 below | text `color.text`, hairline `color.line` | `type.desktop-body`, `weight.semibold` |
| Section label (in a body) | uppercase label, 12 below it (theme editor "SWITCHES") | `color.muted` | `type.desktop-caption`, Geist Mono, `weight.medium`, tracking 1 |
| Actions row (Device: Service) | the body's last part: a 1 px top hairline, 12 above the buttons (`space.3`), 41 high in all; small buttons 8 apart (`space.2`), then a flexible space, then links at the right edge | hairline `color.line` | [Button](button.md) |
| Note under a row | an inline note or inline warning directly under a setting row, before the next row's hairline ([Banner](banner.md)) | | |

Variants:

| Variant | Difference |
|---|---|
| Standard | as above |
| Flush | padding 0, content clipped to the corners; the head has padding 16 20 (56 high with a 24 px title); tables and logs run edge to edge ([List and table](list-and-table.md)) |
| Headless | no head; the body starts at 20 (theme editor preview, validation panel) |
| Link panel | a whole panel that is one link ("Restore the original firmware"): padding 16 20, a 32 px [icon tile](icon-tile.md), title and caption, an `ext` glyph 16 in `color.muted` at the right |
| Per-computer (on a scoped page) | the head right group carries the [scope control](scope-control.md)'s fixed pill "<Computer> only" (32 high, so the head is 32): a setting that is always this computer's on a page whose header pill switches the others (Appearance: Home screen, Media, Sound). The pill's tooltip: "Home screen settings are always per computer." |

Parts of the per-computer panels on Appearance ([Appearance](../../screens/desktop/appearance.md) has the
positions and every wording):

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Capability line (Media) | first in the body: a [status pill](status-pill.md) with a dot, gap 12, one sentence that wraps, its 20 px line 2 below the pill top | sentence `color.text-2` | `type.desktop-body` |
| Now-playing block (Media) | a 1 px hairline 16 under the capability line, 16 padding above the [now-playing row](list-and-table.md); a caption 8 under the row | caption `color.muted` | `type.desktop-caption` |
| Privacy note (Media) | 16 under the caption: a 16 px `shield` glyph, gap 8, one line | glyph `color.muted`; text `color.text-2` | `type.desktop-caption` |
| Description (Sound) | the panel description, under the head | `color.muted` | `type.desktop-body` |
| Rows (Home screen, Sound) | [setting rows](list-and-table.md) with switches, a segmented control, the strip rows and the [capability row](list-and-table.md) | per row | |

The Sound panel's data (sound contract, `docs/contracts/sound/`): the two switches are this computer's Home
settings `[home] sound` (Show sound controls on Home) and `[home] sound_level` (Show the level when volume changes),
both default on, read with `home.get` and set with `home.set`; they reach the keyboard over the sound channel, not
in the Home profile file. The capability row reads `sound.get` `capability` (`volume`, `mute`, `microphone`), also
while "Show sound controls on Home" is off, and follows the `sound` topic.

## Tokens used

`color.surface`, `color.surface-2`, `color.line`, `color.text`, `color.text-2`, `color.muted`, `color.off`,
`color.error`, `color.accent`, `radius.desktop-panel`, `space.2`, `space.3`, `space.4`, `space.5`,
`type.desktop-emphasis`, `type.desktop-body`, `type.desktop-caption`, `type.mono-s`, `weight.medium`,
`weight.semibold`, `weight.regular`, `motion.desktop-hover`, `motion.desktop-ease-enter`,
`motion.desktop-ease-leave`.

## States

| State | What changes | Tokens |
|---|---|---|
| Default | as above; a panel itself is not interactive | |
| Loading | head stays; after 300 ms without data the body shows one line "Loading…" at its top left and keeps the panel's layout height | `color.muted`, `type.desktop-body` |
| Empty | the body shows the [Empty state](empty-state.md) (panel form) | |
| Error | the body shows one line: `alert` 16 in error, 8 gap, "Could not load <what>: <reason>." in text-2, then a quiet small "Try again" button | `color.error`, `color.text-2` |
| Unavailable (no keyboard, safe mode) | controls in the body are disabled; the head right group shows the reason as a caption ("Not available in safe mode", "Connect the keyboard to change this") | `color.muted`, `color.off` |
| Scope notes | the head right group carries the scope notes ([Scope control](scope-control.md)) | |
| Link panel hover / pressed | fill surface-2 / raise; title text | `color.surface-2`, `color.raise` |
| Link panel focus-visible | 2 px accent ring, 2 px gap, corners `radius.desktop-panel` + 2 | `color.accent` |

## Behaviour

* A panel is not a tab stop; its controls are, in reading order (head right group first, then the body).
* A link panel is one tab stop; Enter or click opens its target (an external guide opens in the system browser).
* Panels never collapse, animate or change height on hover. Content that grows (logs, lists) scrolls inside a
  panel only when the page spec gives the panel a fixed height.
* Loading delay: show "Loading…" only after 300 ms so a fast answer causes no flicker. "Try again" repeats the call.
* Link panel colours change over `motion.desktop-hover`; none with reduced motion.

## Accessibility

* A titled panel is a `section` labelled by its title (`h2`); the description is its `aria-describedby`.
* Loading sets `aria-busy="true"` on the panel; errors are announced through a polite live region.
* Link panel: a link named by its title, described by its caption; "opens in your browser" is appended for an
  external target.
* Contrast: `color.text` and `color.muted` on `color.surface` are validated (7:1, 4.5:1).

## Variants by theme switch

| Switch | Effect |
|---|---|
| `radius` | corners 4/12/18 (`radius.desktop-panel`) |
| `typeface` | title, description and body text in Geist or Alexandria; uppercase labels stay mono |
| `tile-style`, `bar-style` | none on the panel itself |

## Do / Don't

* Do give every panel a title unless the page spec says headless.
* Do put head actions in the right group, small (28 px) or as links. When the head already holds a pill and the
  panel has more than one action, put them in an actions row at the end of the body (Device: Service).
* Don't nest a panel in a panel; use a sub-heading or a hairline.
* Don't give a panel a shadow or a second fill.

## Reference

`overview` (Keyboard, Service, Showing now, Recent), `display-sleep` (head notes), `quick-actions-log` (flush),
`files` (flush table), `theme-editor` (headless, section label), `device` (link panel, sub-heading-free rows, the
Service panel's actions row), `device-service-notes` (notes under rows),
`state-safe-mode` (unavailable caption), `display-sleep` "Now" (sub-heading "Why did it sleep?"),
`appearance-home` and `appearance-sound` (per-computer panels: Home screen, Media, Sound).
