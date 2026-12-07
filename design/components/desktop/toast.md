# Toast

## Purpose

A short message that confirms a finished action or reports a failure, then leaves by itself: "Exported the Studio
Mac profile to Downloads". It may carry one quiet action. Nothing the user must act on goes in a toast.

## Anatomy

Relative to the content area.

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Box | auto width, at most 560; 44 high; padding 0 8 0 16, gap 12 (`space.3`); corners `radius.desktop-control` | `color.surface-2`, 1 px rim `color.line`, `shadow.desktop-float` | |
| Placement | centred on the content area; bottom edge 24 above the content area's bottom (`space.6`); reference 470 x 44 at 483, 692 | | |
| Glyph | 16 x 16, first: `check` (finished), `x` (failed), `about` (information) | `color.ok`, `color.error`, `color.text-2` | |
| Message | one line; text wider than the box wraps to a second line (box 64 high, padding 12 top and bottom); beyond two lines cut with an ellipsis | `color.text` | `type.desktop-body`, `weight.regular` |
| Action (optional) | quiet small button, 28 high, last ("Show in Finder"; "Show in Explorer" on Windows) | `color.text-2` | `type.desktop-body`, `weight.semibold` |
| Stack | at most 4; newest at the bottom; 8 apart (`space.2`); older ones move up | | |

Without an action the right padding is 16 instead of 8.

## Tokens used

`color.surface-2`, `color.raise`, `color.line`, `color.text`, `color.text-2`, `color.ok`, `color.error`,
`color.accent`, `shadow.desktop-float`, `radius.desktop-control`, `space.2`, `space.3`, `space.4`, `space.6`,
`size.desktop-control-s`, `type.desktop-body`, `weight.regular`, `weight.semibold`, `motion.desktop-panel`,
`motion.desktop-hover`, `motion.desktop-ease-enter`, `motion.desktop-ease-leave`.

## States

| State | What changes | Tokens |
|---|---|---|
| Finished | check glyph in ok; stays 5 s | `color.ok` |
| Failed | cross glyph in error; stays 8 s | `color.error` |
| Information | `about` glyph in text-2; stays 5 s | `color.text-2` |
| Entering | rises 8 px and fades in over `motion.desktop-panel` with `motion.desktop-ease-enter` | |
| Paused | while the pointer is over the toast or focus is on its action, the countdown stops; it restarts in full on leave | |
| Leaving | fades out over `motion.desktop-panel` with `motion.desktop-ease-leave`; the stack closes up | |
| Reduced motion | appears and disappears at once; the stack jumps | |
| Action hover / pressed / focus-visible | per the quiet button: fill raise (one step above `color.surface-2`) / raise, label text / 2 px accent ring, 2 px gap | `color.raise`, `color.text`, `color.accent` |

## Behaviour

* Timing as the app uses today (`host/ui/src/state/Toasts.tsx`): 5 s, failures 8 s; a fifth toast pushes out the
  oldest.
* No close button (as the reference). Escape while the pointer or focus is on a toast dismisses it. Activating the
  action runs it and dismisses the toast.
* A toast never takes focus. Its action is a normal tab stop at the end of the content area's tab order while the
  toast is shown.
* Toasts appear above the content and above a dialog's scrim, never over the sidebar.
* Message wording: say what happened in the past tense, no full stop for a single short sentence ("Exported the
  Studio Mac profile to Downloads", "Deleted lanterns.jpg"); failures name the thing and the reason
  ("Could not delete lanterns.jpg: the keyboard is not connected"). No "successfully", no "please".
* Use a toast for results of an action started on this page. Persistent conditions (service down, safe mode, a
  failed save) belong in the page, not in a toast.

## Accessibility

* The stack is a region named "Notifications" with `aria-live="polite"`; a finished or information toast has
  `role="status"`, a failed one `role="alert"`.
* The glyph is decorative; the message carries the meaning. Heard: "Exported the Studio Mac profile to Downloads,
  Show in Finder, button".
* Contrast: message `color.text` on `color.surface-2` (7:1 by validation). The state is never colour alone: the
  glyph shape (check or cross) and the words differ.

## Variants by theme switch

| Switch | Effect |
|---|---|
| `radius` | box corners 3/8/12 |
| `typeface` | message and action label in Geist or Alexandria |
| `tile-style`, `bar-style` | none |

## Do / Don't

* Do keep it to one sentence.
* Do offer the one obvious follow-up as the action (show the exported file).
* Don't put a question, a choice or a destructive action in a toast.
* Don't stack a toast for every item of a batch; summarise ("Uploaded 3 files").

## Reference

`computers` (finished toast with "Show in Finder"). host/ui today shows a close button on each toast and ends
messages with a full stop; the spec follows the reference.
