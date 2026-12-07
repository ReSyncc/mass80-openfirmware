# States

Every screen and every component spec must cover every state below that applies, and say so when one does not.
A state that is not specified is a defect. Never leave a screen blank, frozen or showing old data as if it were
current.

## Data states

| State | When | How it is shown |
|---|---|---|
| **Live** | Fresh data from a linked computer | Normal colours. Value in `color.text`, bar lit in `hue` |
| **Stale** | No update for **3 s** | Last value kept, in `color.muted` (unit and arrows too); bar keeps its lit count, lit in `color.muted`; the note at the right becomes an 8 px `color.warn` dot and "NO DATA <n> S", n counting whole seconds |
| **Absent** | The computer reports the value does not exist (no GPU, no sensor) | Immediately: a long dash (U+2014) in place of the value, in `color.muted`; unit hidden; empty bar track; note "NOT AVAILABLE"; the label stays. See `patterns/absent-data.md` |
| **No computer** | **15 s** without any update (the link counts as lost), or never linked | Chip: `color.off` dot, "NO COMPUTER" in `color.muted`. Home shows the clock with no image and no widgets; Stats, Quick Actions and plugin pages show the empty state (`components/keyboard/empty-state.md`); Settings works |
| **Syncing** | Files, layout or settings are being sent | The chip reads "SYNCING <NAME>"; on Home with no widget a 160 x 6 `color.accent` bar sits 8 px under it. Touch input still works |
| **Dimmed** | Backlight at 15 % | Nothing changes in the layout or colours. Every theme must stay legible. Any touch wakes and does nothing else. Reduced motion applies |

Stale and absent are different. Absent means "this will not appear". Stale means "this was true a moment ago".

## Interaction states

| State | How it is shown |
|---|---|
| **Pressed** | Instant change to a `color.raise` fill with content in `color.text`, rim removed, for every control (tiles, rows, buttons, strip targets). Over an image: `image.track` fill, `image.text` content. No animation |
| **Long press** | Held 500 ms: the pressed look plus the 3 px selection ring in `color.text`; the long action runs and the tile reports acknowledged ok or failed |
| **On** | Solid `hue` block with `hue.on` content (toggle tile); switch: `color.accent` track, `color.on-accent` knob |
| **Off** | Toggle tile: `color.surface` with a `color.line` rim, glyph in `color.off`, label in `color.muted`. Switch: `color.surface-2` track with a `color.line` rim, knob in `color.off` |
| **Selected** | 3 px ring in `color.text`, 3 px outside the element, plus a check where a list shows the choice (theme card) |
| **Acknowledged ok** | For 300 ms the tile shows a check glyph in `color.ok` on `color.surface-2` with a `color.line` rim |
| **Acknowledged failed** | For 300 ms the tile shows a cross glyph in `color.error` on `color.surface-2` with a `color.line` rim, and a toast names what happened |
| **Unavailable** | Glyph in `color.off`, label in `color.muted`, fill `color.surface` with a `color.line` rim, no hue, no pressed state; a tap shows the information toast giving the reason ("<Label> needs the computer"). Reference `deck-away`, `toast-info` |
| **Disabled** | Content in `color.off` (over an image `image.track`, as the on-image set has no off); no target. A control that is a solid accent block when enabled (media play or pause) loses the accent and takes the neutral control fill of its row. Reference `home-media-limited`, `home-media-disabled` |

Badge and progress on a tile are layers on top of these states, not separate states.

## Rules

* Never use colour alone. A state colour comes with a glyph, a word or a shape change.
* `color.warn` and `color.error` mean something specific. Do not use them for decoration.
* `color.off` marks off and disabled content only; never text the user must read.
* Every actionable element has a pressed state. The press is instant.
* The first touch on a dark or dimmed screen only wakes it. It never presses anything.
* Unavailable controls are shown, not hidden, so layout does not jump. The exception is a media widget whose
  media is unavailable: it never appears (see `patterns/home-widgets.md`).
* Error and empty states say what happened and what to do, in the words from `wording.md`.
* A state change repaints only the changed element. Specs list the cost.

## Desktop interaction states

The desktop app has a pointer and a keyboard, so it adds hover and focus. Full rules:
`components/desktop/app-shell.md`.

| State | How it is shown |
|---|---|
| **Hover** | The fill rises one neutral step: `color.surface` to `color.surface-2` to `color.raise`; an element with no fill takes the step above what it sits on, and its label goes to `color.text`. Primary and solid danger buttons do not change; a text field changes its rim to `color.text-2`; an unselected segment changes only its label |
| **Focus-visible** | A 2 px ring in `color.accent`, 2 px outside the element, on every interactive element; keyboard focus only, never after a pointer click |
| **Pressed** | `color.raise` fill, rim hidden, content `color.text` (a danger label keeps `color.error`) |
| **Selected** (segment, tab) | `color.raise` fill with `color.text`, never the accent. In pickers (theme, wallpaper, icon, hue, a tile in the grid editor) the 3 px selection ring in `color.text` as on the keyboard |
| **Disabled** | Content in `color.off`; ignores input and is skipped by Tab, unless it explains itself with a tooltip (then focusable with `aria-disabled`) |
| **Loading** | Nothing for the first 300 ms, then "Loading…" in `color.muted` in the panel that waits; a button that runs shows its "-ing" label ("Saving…") |
| **Saving** (changes that save by themselves) | The page save pill: "Saving…", then "Saved" with a `color.ok` dot for 2 s; failure "Could not save" with a `color.error` dot |
| **Not saved** (pages with a Save button) | The "Not saved" pill in the page header; drafts are kept until saved, so leaving never loses them |
| **Unavailable** (no keyboard, safe mode, no contract yet) | Controls disabled, and the reason said once in the panel head or a tooltip ("Connect the keyboard to change this", "Not available in safe mode", "Not available yet") |

Exactly one accent-filled primary action per page; `prefers-reduced-motion` removes every transition. Desktop data
states (live, stale, absent, no keyboard) follow the data table above, with "no keyboard" in place of "no computer".

## Checklist for a new component

1. Draw idle, pressed, on, off, selected and unavailable in all five themes and in both `tile-style` values (desktop:
   also hover, focus-visible, disabled and loading).
2. Draw live, stale, absent and no-computer if it shows data.
3. Draw it at 15 % backlight.
4. List every colour token used in each state.

## Open points

* Pressed, long-press and acknowledged looks are specified but not rendered in the reference. Unavailable is
  rendered (`deck-away`).
* Syncing on pages with a header changes only the chip text; the bar is shown on Home with no widget only,
  because elsewhere it would overlap content (proposal; the reference shows syncing on Home only).
