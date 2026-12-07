# Key cap

## Purpose

Shows a keyboard shortcut as keys, in the Quick Actions hotkey action, and records a new one. Caps are display
only; the recorder is the interactive part.

## Anatomy

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Cap row | caps 8 apart (`space.2`), 28 high; a spacer, then the "Record shortcut" quiet small button at the right | | |
| Cap | at least 28 x 28; padding 0 8; corners `radius.desktop-control` minus 2 (1/6/10) | `color.surface-2`, 1 px rim `color.line`, bottom rim 2 px | |
| Cap legend | centred, line box 28 | `color.text` | `type.desktop-body`, Geist Mono, `weight.medium` |
| Plus sign (between caps, only when the legends are words) | 8 px gaps either side | `color.muted` | `type.desktop-body` |
| Recorder box | the cap row's place, full width x 28; padding 0 8; corners `radius.desktop-control` | `color.surface-2`, 1 px rim `color.accent` | |
| Recorder prompt | "Press a shortcut" until a key is held; then the held keys as caps | `color.muted` | `type.desktop-body` |

Legends. macOS: symbols in Apple's order, Control, Option, Shift, Command, then the key: `⌃ ⌥ ⇧ ⌘ M`. Windows
and Linux: words "Ctrl", "Alt", "Shift", "Win" ("Super" on Linux) in that order, then the key, joined by plus signs.
Letters uppercase; named keys as words ("Space", "Tab", "Esc", "F5"); arrows as glyphs (← → ↑ ↓). The recorder names
a key from the physical key that was pressed, not from the character it types, so the shortcut presses the same
keys whatever the layout; on a layout other than US the cap shows the key's US name. The deck action stores the keys as text
(`hotkey`, `{"keys": [text]}`); the caps only render them.

## Tokens used

`color.surface-2`, `color.line`, `color.text`, `color.text-2`, `color.muted`, `color.accent`, `color.off`,
`color.raise`, `radius.desktop-control`, `size.desktop-control-s`, `space.2`, `type.desktop-body`, `weight.medium`,
`motion.desktop-hover`, `motion.desktop-ease-enter`, `motion.desktop-ease-leave`.

## States

| State | What changes | Tokens |
|---|---|---|
| Default | caps as above; not interactive | |
| No shortcut yet | one line "No shortcut" in muted in place of the caps | `color.muted` |
| Recording | the recorder box with an accent rim replaces the caps; the button label becomes "Cancel" | `color.accent` |
| Recording, keys held | held keys appear as caps inside the box | `color.text`, `color.surface-2` |
| Recorded | the new caps replace the old; the inspector counts as changed (Save) | |
| Disabled (inspector read-only) | legends off; "Record shortcut" disabled | `color.off` |
| Error (shortcut the OS reserves) | caps unchanged; the field's error line: "That shortcut is used by the system." | `color.error` |

## Behaviour

* Caps are not focusable. The "Record shortcut" button ([Button](button.md), quiet small, 28 high) is the tab stop.
* Recording starts on the button (click, Enter or Space). Focus moves to the recorder box. The shortcut is
  committed when all held keys are released after at least one non-modifier key; modifiers alone do nothing.
  Escape alone cancels and keeps the old shortcut; "Cancel" does the same; a click outside cancels.
* While recording, the app swallows the keys it captures, so a shortcut such as Cmd+W does not close the window.
* Focus ring on the button and on the recorder box: 2 px `color.accent`, 2 px gap, corners + 2.
* No transitions besides the button's hover; none with reduced motion.

## Accessibility

* The cap row is one text element (`kbd` caps inside a group) with an accessible name in words: "Command Shift M"
  (Windows: "Control Shift M").
* The recorder box is `role="textbox"` named "Shortcut", with `aria-live="polite"` announcing "Recording. Press a
  shortcut." and then the recorded keys.
* Contrast: legends `color.text` on `color.surface-2` (7:1 by validation).

## Variants by theme switch

| Switch | Effect |
|---|---|
| `radius` | cap corners 1/6/10, recorder 3/8/12 |
| `typeface`, `tile-style`, `bar-style` | none (legends are mono) |

## Do / Don't

* Do render the exact keys the action will press.
* Do use the platform's own order and symbols.
* Don't make a cap a button.
* Don't record a shortcut on key down; wait for release.

## Reference

`quick-actions` (Press a hotkey: ⇧ ⌘ M with "Record shortcut", in Apple's order; the trust note reads "Presses ⇧⌘M
on Studio Mac"), `quick-actions-log` (action lines "Hotkey ⇧⌘M", "Hotkey ⇧⌘5").
