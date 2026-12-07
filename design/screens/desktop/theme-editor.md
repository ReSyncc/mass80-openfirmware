# Theme editor

## Purpose

Creates and edits a user theme, with a live keyboard preview and the validation result beside the form, so a theme
that would be unreadable can never be saved. Reached from Appearance (Edit, New theme); the sidebar keeps Appearance
current.

## Layout

Reference window 1200 x 760; window coordinates.

| Region | x | y | w | h | When the window is resized |
|---|---|---|---|---|---|
| Page header with back control | 268 | 24 | 900 | 56 | back control 32 x 32 at 268, title at 312 |
| Save pill ("Not saved") | 1093 | 28 | 75 | 24 | right edge of the header |
| Left column | 268 | 104 | 380 | 632 | fixed 380 |
| Preview panel | 268 | 104 | 380 | 390 | no title; height from content |
| Preview tabs (centred) | 289 | 125 | 338 | 32 | panel width |
| Device preview | 308 | 173 | 300 | 300 | fixed 300, centred |
| Checks panel | 268 | 510 | 380 | 226 | fills the rest of the column; its rows scroll inside it when they do not fit |
| Colours panel | 664 | 104 | 504 | 632 | `1fr`; fills the body height; the footer sits at its bottom |

* Grid: 380 and `1fr`, gap 16. Below a 1040 px window: one column, Preview, Checks, then Colours.
* Colours form: a 112 px label column and a `1fr` control column, gaps 16. When the panel's inner width is under 462
  (windows from 1040 to 1199) each label moves above its control and the switch grid becomes one column.
* The Checks panel has a fixed height only in the two-column layout; stacked, it takes its content height.

## Components used

[Page header](../../components/desktop/page-header.md) (back control), [Status pill](../../components/desktop/status-pill.md),
[Panel](../../components/desktop/panel.md), [Tabs](../../components/desktop/tabs.md),
[Device preview](../../components/desktop/device-preview.md), [Validation list](../../components/desktop/validation-list.md),
[Field](../../components/desktop/field.md) (text, select, hex), [Segmented control](../../components/desktop/segmented-control.md),
[Hue picker](../../components/desktop/hue-picker.md) (with the tint variant and colour swatch),
[Button](../../components/desktop/button.md), [Dialog](../../components/desktop/dialog.md), [Toast](../../components/desktop/toast.md).

## Data and actions

| Shown or done | Service method or notification | Notes |
|---|---|---|
| Open a user theme | `theme.get` `{"id"}` | `source` fills the form; `errors` fill Checks |
| Open New theme | `theme.get` (active) | a copy of the theme in effect, name "New theme", a new `id` |
| Every edit | `theme.validate` `{"source"}`, 150 ms after the last edit | `theme` drives the preview; `errors` drive Checks and Save |
| Simple mode derivation (tint, accent, palette to the 12 neutrals and hues) | no contract yet | the derivation steps are open in the theme contract; the app computes the source, the service validates it |
| Preview | none (drawn by the app from the resolved theme) | Home, Stats and Quick Actions with sample data; the tab choice is kept while the editor is open |
| Brighten muted (fix button) | `theme.validate` after the change | the app changes only the offending colour by the smallest lightness step that passes |
| Save | no contract yet for writing an edited theme | interim: the app writes the source to a temporary file and calls `theme.import` `{"path", "replace": true}`; no confirmation, it is the user's own edit |
| Save a theme in effect | then topic `theme` `{"active"}` | the app and the keyboard take the new colours |
| Export | native save dialog, then `theme.export` `{"id", "path"}` | toast "Exported <name> to <folder>" with "Show in Finder" |
| Delete | `theme.delete` `{"id"}` after the confirmation "Delete “<theme>”?" | then back to Appearance; Graphite replaces it where it was in use |
| Back | none | to Appearance; unsaved edits stay as a draft (below) |

Save is unavailable for an unchanged saved theme; a new theme can be saved as soon as Checks shows no problem. Export
and Delete are unavailable (disabled) until the theme has been saved once. Built-in themes never open here (they have
no Edit link).

## States

| State | What shows |
|---|---|
| Loading | form labels drawn, controls empty; preview placeholder (`color.surface-2`); Checks "Loading…" after 300 ms |
| Clean | no save pill; Save disabled with the hint "No changes" |
| Not saved | header pill "Not saved" (plain); a quiet small "Discard changes" button left of it; Save enabled when Checks shows no problem |
| Validation problems | Checks lists them; Save disabled; footer hint "Fix 1 problem to save" ("Fix 3 problems to save") |
| All checks pass | Checks header "All checks pass" with an ok glyph; footer hint empty |
| Saving | Save shows "Saving…"; the pill reads "Saving…"; edits stay possible |
| Saved | pill "Saved" with an ok dot for 2 s, then none |
| Could not save | pill "Could not save" with an error dot; toast "Could not save <name>: <reason>"; the draft stays |
| Structurally invalid source (`theme` null) | the preview keeps the last valid colours with the caption "The preview shows the last colours that worked."; Checks shows the `source` problem |
| Service not running | the body is the service body of its state ([App states](states.md)); the draft is kept |
| No keyboard | everything works; after Save the toast reads "Saved <name>. The keyboard gets it when it connects." (two sentences keep their full stops) |

Drafts: unsaved edits are kept per theme id in the app's local storage until saved or discarded, so leaving the
page, another page or quitting the app loses nothing and needs no confirmation. Reopening shows "Not saved" again.

## Further states not rendered in the reference

* **Advanced mode** (segmented control at the panel head). The form becomes a list grouped under uppercase labels
  "NEUTRALS" (Background, Window, Sidebar, Surface, Surface 2, Raise, Line, Track, Text, Text 2, Muted, Off),
  "ACCENT" (Accent, On accent), "STATUS" (OK, Warning, Error), "HUES" (Red to Pink). Each row is 40 high: a 24 px
  [colour swatch](../../components/desktop/hue-picker.md) that opens the system colour picker, the colour's name
  (`type.desktop-body`, `weight.medium`), then a 96 wide hex [field](../../components/desktop/field.md) in Geist
  Mono at the right ("#8c93a0"). A hue row also shows its derived fill, edge and on colours as three 16 px swatches
  and a small quiet button "Set by hand", which adds them as overrides with their own hex fields. Under a field whose
  value snaps to another on the keyboard: caption "Shows as #8a92a0 on the keyboard" in `color.muted`.
* **Switching modes.** Simple to Advanced keeps every colour. Advanced to Simple, after a colour was set by hand,
  keeps the hand-set colours as overrides and the Simple controls read "Custom" in their select or with no swatch
  selected; the hint reads "Some colours are set by hand in Advanced."
* **Hex field validation.** Accepts "#" and six hex digits in any case, stored lower case; anything else: field rim
  `color.error`, message "Use six hex digits, like #8c93a0." The last valid value stays in the preview.
* **Name validation.** Empty: "Give the theme a name." Over 48 bytes: "Use a shorter name." The id is made once from the
  first saved name (lower case letters, digits and hyphens, starting with a letter, at most 32 characters, a number
  added if taken) and never changes.
* **Hue palette** select options: "Vivid", "Soft", "Pale", "Deep" (proposal: the hues of Graphite, Ember, Slate and
  Paper), each with its eight 8 px squares at the right.
* **Light scheme.** Choosing Light derives light neutrals from the tint; the tint swatches then use the light steps.
* **Delete the theme in effect.** The confirmation body adds "Graphite takes its place."

## Copy

"Your theme. The preview follows every change; the keyboard gets it when you save."; "Not saved"; "Discard changes";
"Home", "Stats", "Quick Actions"; "1 problem"; "· 43 of 46 checks pass"; "Muted text on Surface is 3.4:1; it needs
4.5:1."; "Set in Advanced. Also too faint on Background and Surface 2."; "Brighten muted"; "Colours"; "Simple",
"Advanced"; "Name"; "Scheme"; "Dark", "Light"; "Background tint"; "Accent"; "Hue palette"; "Vivid"; "Simple mode
works out the twelve neutral colours from the tint, so text stays readable."; "SWITCHES"; "Tile style": "Tinted",
"Glyph"; "Corners": "Sharp", "Soft", "Round"; "Bar style": "Segmented", "Solid"; "Typeface": "Geist", "Alexandria";
"Save"; "Fix 1 problem to save"; "No changes"; "Export"; "Delete"; "All checks pass"; "Delete “<theme>”?".

## Open points

* No contract method writes an edited theme; Save goes through `theme.import` with a temporary file until one exists.
* The Simple-mode derivation and the palette presets are not specified in the theme contract.
