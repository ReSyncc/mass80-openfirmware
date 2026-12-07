# Status pill

## Purpose

A short state word in a small box, with an 8 px dot when the state has a colour: "Connected", "Running", "Not saved",
"Computer part stopped", "STUDIO MAC DIFFERS". It reports; it is never a button.

## Anatomy

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Box | auto x 24; padding 0 8, gap 8 (`space.2`); corners `radius.desktop-control` minus 2 (1/6/10) | `color.surface-2`, 1 px rim `color.line` | |
| Dot (optional) | 8 x 8 circle, first | per state word | |
| Word | one line, at most 240 px, then an ellipsis | `color.text-2` | `type.desktop-caption`, `weight.medium` |

Variants:

| Variant | Difference | Used for |
|---|---|---|
| Plain | as above | "Not saved", "In use", "Queued", "Syncing…"; "This keyboard", which marks a setting kept on the keyboard, the same with every computer, in a panel head or a row's end slot, with the tooltip "Kept on the keyboard, the same with every computer." ([Scope](../../patterns/scope.md)) |
| With dot | dot first | link, service, sync, plugin parts, update rate, media capability, imported |
| Uppercase | word in Geist Mono, uppercase, tracking 1 (that of `type.mono-s`) | "STUDIO MAC DIFFERS" ([Scope control](scope-control.md)) |
| Accent | word in `color.accent`, no dot | "Overrides all computers" |

Dot colours, always with a word:

| Dot | Words (examples from the pages) |
|---|---|
| `color.ok` | Connected, Connected now, Running, In sync, Updating every 1 s, Keyboard part running, Computer part running, Saved, Works here (media) |
| `color.warn` | Computer part stopped (enabled but not running), Not in sync, Not tested, Imported (a Quick Actions button from an imported profile, not tested here), Buttons only (media) |
| `color.off` | Keyboard part stopped, Computer part stopped (disabled plugin), Computer part not installed (neutral: this computer lacks the part), Not connected, Stopped, Not available (media), Off (media), Stopping… (the service, while a Stop runs) |
| `color.error` | Could not save, Failed |

## Tokens used

`color.surface-2`, `color.line`, `color.text-2`, `color.accent`, `color.ok`, `color.warn`, `color.off`,
`color.error`, `radius.desktop-control`, `space.2`, `type.desktop-caption`, `type.mono-s`, `weight.medium`.

## States

| State | What changes | Tokens |
|---|---|---|
| Default | as above; no hover, no press, not a tab stop | |
| With tooltip | the pill becomes focusable (tab stop) so the [Tooltip](tooltip.md) can be read by keyboard; focus-visible: 2 px accent ring, 2 px gap, corners 3/8/12 | `color.accent` |
| Word changes | the word and dot swap in place, no animation; the pill's width follows the word | |
| Saving (page save pill) | "Saving…" with no dot, then "Saved" with an ok dot for 2 s, then the pill disappears; failure: "Could not save" with an error dot until the next successful save | `color.ok`, `color.error` |
| Unsaved changes (theme editor) | "Not saved", plain | `color.text-2` |
| Service pill (Overview, Device) | "Running" with an ok dot; "Stopping…" with an off dot while a stop runs (a restart replaces the page with the restarting body at once). The service's other states never show in it: they replace the page body ([App states](../../screens/desktop/states.md)) | `color.ok`, `color.off` |

## Behaviour

* Not interactive. Only a pill that carries a tooltip ("Computer part stopped": "The service does not run computer
  parts yet. The keyboard part works on its own; its page shows no data from Studio Mac.") is focusable; the tooltip
  shows on hover after 500 ms and at once on focus.
* Pills sit in a panel head's right group, a header's right group, a row's end slot, or a row of pills 8 apart
  (Plugins: 12 under the description).
* A pill never wraps; a word that does not fit is cut with an ellipsis and the full word goes in a tooltip.

## Accessibility

* Plain text in a `span`; the dot is decorative (`aria-hidden`), the word carries the state.
* A pill whose word changes while the page is open (service, link, save) sits in a polite live region, so "Saved"
  or "Connected" is announced once.
* The uppercase variant is written in sentence case in the markup and uppercased by style, so a screen reader says
  "Studio Mac differs".
* Contrast: `color.text-2` on `color.surface-2` (between `color.text` and `color.muted`, both validated);
  `color.accent` text on `color.surface-2` is not validated (open point in the colour foundations).

## Variants by theme switch

| Switch | Effect |
|---|---|
| `radius` | box corners 1/6/10 |
| `typeface` | plain and dot words in Geist or Alexandria; the uppercase variant stays mono |
| `tile-style`, `bar-style` | none |

## Do / Don't

* Do pair every coloured dot with a word.
* Do keep words short: a state, not a sentence.
* Don't make a pill clickable; put the action next to it ("Show", "Use all computers", "Install computer part").
* Don't use `color.warn` or `color.error` for information such as a computer that differs.

## Reference

`overview` (Connected, Running), `device` (Running), `theme-editor` (Not saved), `stats` (Updating every 1 s), `plugins` (part states,
tooltip), `files` (Queued), `computers` (Connected now, In sync, In use), `display-sleep` (uppercase, "STUDIO MAC DIFFERS"),
`display-sleep-scope` (accent), `quick-actions-imported` (Imported, warn dot), `appearance-home` (Works here, ok
dot; "This keyboard" in the Clock row's end slot), `display-sleep-unlinked` ("This keyboard" in a panel head),
`state-two-keyboards` (In use). The Device page has no firmware pill: updates from the app do not exist yet.
