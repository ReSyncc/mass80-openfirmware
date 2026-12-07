# Segmented control

## Purpose

A choice of two to four options that applies at once: "When the computer locks", "Update every", Kind, theme
switches, Simple or Advanced. All options stay visible; the selected one is a raised segment, never the accent.

## Anatomy

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Track | 32 high (`size.desktop-control`); padding 2; corners `radius.desktop-control` | `color.surface-2`, 1 px rim `color.line` | |
| Segment | equal widths (each as wide as the widest label); 26 high; padding 0 12, gap 8; corners `radius.desktop-control` minus 3 (0/5/9) | no fill | |
| Segment label | centred, one line | `color.text-2` | `type.desktop-body`, `weight.medium` |
| Segment glyph (optional) | 14 x 14 before the label (theme editor "Dark", "Light") | as the label | |
| Selected segment | same box | `color.raise` | label `color.text` |

Sizes in the reference: "Turn off / Dim / Stay on" 222 x 32 with 72 px segments; "1 s / 2 s / 5 s" sized by its
labels. Wide variant: the track fills its container and segments share it equally (Quick Actions Kind 394 wide;
the four theme switches each fill a half column of the form).

## Tokens used

`color.surface`, `color.surface-2`, `color.raise`, `color.line`, `color.text`, `color.text-2`, `color.off`,
`color.accent`, `radius.desktop-control`, `size.desktop-control`, `space.2`, `space.3`, `type.desktop-body`,
`weight.medium`, `motion.desktop-hover`, `motion.desktop-ease-enter`, `motion.desktop-ease-leave`.

## States

| State | What changes | Tokens |
|---|---|---|
| Default | as above | |
| Hover, unselected segment | label text only; no fill, because a fill would read as selected (exception to the hover ladder) | `color.text` |
| Hover, selected segment | no change | |
| Focus-visible | 2 px accent ring, 2 px gap, around the focused segment; corners segment radius + 2 | `color.accent` |
| Pressed, unselected segment | fill raise, label text (it becomes the selection on release) | `color.raise`, `color.text` |
| Selected | fill raise, label text | `color.raise`, `color.text` |
| Disabled | track surface with a line rim; labels off; the selected segment keeps a surface-2 fill so the set value still shows | `color.surface`, `color.line`, `color.off`, `color.surface-2` |
| Saving | no change on the control; the page's save pill reports it | |
| Error (the service refused) | selection returns to the previous segment; a toast or the page's save pill says why | |

## Behaviour

* Keyboard: one tab stop, on the selected segment. Left and Right (also Up and Down) move the selection at once and
  apply it; Home and End jump to the first and last option. Space selects the focused segment if focus moved
  without selecting.
* Pointer: a click on a segment selects it on release and applies it.
* A selection applies immediately: scoped settings go through the page's debounced save, theme editor switches
  update the preview at once, Simple or Advanced changes the editor mode.
* Colours change over `motion.desktop-hover` (`motion.desktop-ease-enter` in, `motion.desktop-ease-leave` out); the
  selected fill jumps, it never slides. Instant with reduced motion.
* Hit area: each segment's full track height (32) and width.
* Use only for 2 to 4 short options; labels never wrap or cut.

## Accessibility

* `role="radiogroup"` named by its visible label (row label or field label); segments `role="radio"` with
  `aria-checked`. Heard: "When the computer locks, Turn off, radio button, checked, 1 of 3".
* A glyph is decorative when a label is present.
* Contrast: labels `color.text-2` on `color.surface-2`; the selected label `color.text` on `color.raise` (7:1 by
  validation). Selection is shown by fill and label colour together, plus the radio semantics.

## Variants by theme switch

| Switch | Effect |
|---|---|
| `radius` | track 3/8/12, segments 0/5/9 |
| `typeface` | labels (including "1 s", which is not mono) in Geist or Alexandria |
| `tile-style`, `bar-style` | none |

## Do / Don't

* Do use it for an immediate choice between a few options.
* Do keep the selected segment in `color.raise`; the accent is reserved for the primary action.
* Don't use it for actions or for navigation between pages (use [Tabs](tabs.md)).
* Don't use it for the page scope; that is the [Scope control](scope-control.md). The Computers table rows ("All
  computers" / "This computer") are a per-setting choice and do use it.

## Reference

`display-sleep` (When the computer locks), `stats` (Update every), `quick-actions` (Kind, wide), `theme-editor`
(Simple / Advanced, Scheme with glyphs, four switches, wide), `computers` (What is shared rows).
