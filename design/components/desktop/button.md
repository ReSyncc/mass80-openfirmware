# Button

## Purpose

Every clickable action that is not a menu item or a row: primary, secondary, quiet, danger, danger solid, small,
icon-only, and the inline link. A label names the action, sentence case, verb first; never "OK".

## Anatomy

Base: inline flex, centred, gap 8 (`space.2`), corners `radius.desktop-control`, 1 px border (transparent unless
stated), label one line.

| Kind | Size (px) | Fill and rim | Label and glyph | Type |
|---|---|---|---|---|
| Primary | 32 high (`size.desktop-control`), padding 0 16 | `color.accent`, no rim | `color.on-accent` | `type.desktop-body`, `weight.semibold` |
| Secondary | 32 high, padding 0 16 | `color.surface-2`, rim `color.line` | `color.text` | same |
| Quiet | 32 high, padding 0 8 | none | `color.text-2` | same |
| Danger | 32 high, padding 0 16 | `color.surface-2`, rim `color.line` | `color.error` | same |
| Danger quiet | as quiet | none | `color.error` | same |
| Danger solid (dialog confirm only) | 32 high, padding 0 16 | `color.error`, rim `color.error` | `color.on-error` | same |
| Small (any kind) | 28 high (`size.desktop-control-s`), padding 0 12 | as its kind | glyph 14 | same |
| Icon-only | 32 x 32, padding 0; small 28 x 28 | as its kind (usually quiet or secondary) | glyph 16 (20 for the page back control) | |
| Link | inline, no box; gap 4 (`space.1`); underline 1 px, 3 px below the baseline | none; underline `color.line` | `color.text-2` | `type.desktop-body`, `weight.medium` |

A leading glyph is optional (16, or 14 when small) and sits before the label; a trailing `ext` marks a
link that leaves the app. Widths come from the label; full-width buttons (Overview "Sleep now") stretch to their
column. Buttons in a row sit 8 or 12 apart, as the page spec says.

## Tokens used

`color.accent`, `color.on-accent`, `color.surface`, `color.surface-2`, `color.raise`, `color.line`, `color.text`,
`color.text-2`, `color.off`, `color.error`, `color.on-error`, `radius.desktop-control`, `size.desktop-control`,
`size.desktop-control-s`, `space.1`, `space.2`, `space.3`, `space.4`, `type.desktop-body`, `weight.semibold`,
`weight.medium`, `motion.desktop-hover`, `motion.desktop-ease-enter`, `motion.desktop-ease-leave`.

## States

| State | Primary | Secondary, danger | Quiet, danger quiet | Danger solid | Link |
|---|---|---|---|---|---|
| Hover | no change | fill `color.raise` | fill one step above what it sits on (`color.surface-2` on a panel, `color.surface` on `color.bg-app`); quiet label `color.text` | no change | label `color.text`, underline `color.text-2` |
| Focus-visible | 2 px `color.accent` ring, 2 px gap, corners + 2 | same | same | same | same, around the text box |
| Pressed | fill `color.raise`, label `color.text` | fill and rim `color.raise`, label `color.text` (danger keeps `color.error`) | fill `color.raise`, label `color.text` (danger keeps `color.error`) | fill `color.raise`, label `color.error` | label `color.text` |
| Disabled | fill `color.surface-2`, rim `color.line`, label `color.off` | fill `color.surface`, rim `color.line`, label `color.off` | label `color.off` | fill `color.surface`, rim `color.line`, label `color.off` | label `color.off`, no underline |
| Loading | label becomes the -ing form with an ellipsis ("Saving…", "Testing…", "Syncing…"); width never shrinks; ignores input; fill unchanged | same | same | same | n/a |
| Current (link to the open view) | n/a | n/a | n/a | n/a | label `color.text`, underline `color.text-2` |

Buttons have no error state: a failed action reports through a toast or an inline message, and the button returns
to default.

## Behaviour

* Keyboard: every button is a tab stop (unless disabled); Enter and Space activate. Focus ring per the table.
* Pointer: acts on release inside; moving off before release cancels. Hit area: the box (at least 32, or 28 when
  small). A link's hit area is its text plus 4 px around, at least 28 high.
* Colours change over `motion.desktop-hover`, `motion.desktop-ease-enter` in, `motion.desktop-ease-leave` out;
  instant with reduced motion.
* **One primary per page.** Exactly one accent-filled button on a page; a dialog may hold its own while the page is
  inert. On Quick Actions the reference shows two (Add button in the header, Save in the inspector): settled as Save
  primary and Add button secondary, keeping its plus glyph.
* Danger solid appears only as the confirm button of a destructive confirmation ([Dialog](dialog.md)). On a page,
  destructive actions use danger or danger quiet and always open that confirmation.
* A disabled button that needs a reason ("Fix 1 problem to save") shows it beside it as a caption, or in a tooltip;
  with a tooltip it stays focusable with `aria-disabled="true"`.
* Platform words: "Show in Finder" on macOS, "Show in Explorer" on Windows.

## Accessibility

* Native `button` (links that navigate: `a`). Accessible name = the label; icon-only buttons need an `aria-label`
  and the same text in a [Tooltip](tooltip.md) ("Refresh", "Close", "Add page").
* Loading sets `aria-busy="true"`; the new label is announced by the page's live region, not by the button.
* Screen reader: "Delete, button"; disabled: "Save, button, dimmed".
* Contrast: `color.on-accent` on `color.accent` is validated at 4.5:1. `color.on-error` (alias of `color.bg`) on
  `color.error` is not validated; `color.error` on `color.surface-2` is not validated either (open point in the
  colour foundations).

## Variants by theme switch

| Switch | Effect |
|---|---|
| `radius` | corners 3/8/12 |
| `typeface` | labels in Geist or Alexandria |
| `tile-style`, `bar-style` | none |

## Do / Don't

* Do name the action: "Restart in flash mode", "Upload files", "Start the service".
* Do use quiet buttons for low-weight panel actions ("Clear log", "Import theme").
* Don't use danger solid outside a confirmation dialog.
* Don't put two primary buttons on a page, or a primary inside a table row.

## Reference

Primary: `quick-actions` (Save), `plugins` (Install from folder), `files` (Upload files), `state-service-stopped`
(Start the service), `state-service-failed` (Try again), `state-service-wrong-version` (Restart the service); small
primary: `overview-notices` (Keep it on). Secondary: `overview`, `device` (the Service panel's actions row).
Quiet: `appearance` (Import theme, small), `quick-actions-log`, `overview-incident` (Dismiss, small).
Danger quiet: `theme-editor` (Delete), `plugins` (Uninstall). Danger: `files` (Delete, small), `device` (Restart in
flash mode). Danger solid: `files-delete`. Icon-only: `files` (refresh), `theme-editor` (back), `quick-actions-log`
(close). Disabled: `theme-editor` (Save), `state-safe-mode`. Link: `overview`, `display-sleep`, `device` (Copy
details), `state-service-failed` (Show details, Copy details). Secondary with a
glyph: `quick-actions` (Add button, `plus`; the page's one primary is Save).
