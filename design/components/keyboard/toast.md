# Toast

## Purpose

A one-line message over the bottom of the page after an action finished, failed or could not run. It goes away by
itself and never needs a tap.

## Anatomy

Screen positions.

| Part | Position and size | Colour | Type |
|---|---|---|---|
| Body | 16, 408, 448, 56; corners `radius.control`; opaque | `color.surface-2`, 1 px rim `color.line` | |
| Glyph | 32, 426, 20, 20 (16 px padding, vertically centred) | per kind | |
| Text | 64, 424, up to 384, 24 (12 px after the glyph) | `color.text` | `type.text-m` |

| Kind | Glyph | Glyph colour | Example text |
|---|---|---|---|
| Finished | `check` | `color.ok` | "Deploy finished" |
| Failed | `x` | `color.error` | "Mute failed: no reply" |
| Information (an unavailable control was tapped) | `about` (information) | `color.text-2` | "Mute needs the computer" |

On Quick Actions: finished appears only for a run that took longer than 2 s (a shorter run just flashes the tile);
failed covers a failed run, no acknowledgement within 5 s ("<Label> failed: no reply") and a refused press
("<Label> failed: computer locked"); information answers a tap on an Unavailable tile ("<Label> needs the
computer"). All three kinds share one geometry.

Text is one line, cut with "..." at 384 px (about 35 characters).

**Room.** In "<Label> failed: <reason>" the reason matters more than the label, which the person has just tapped:

1. If the whole line fits in 384 px, it is drawn as it is.
2. Otherwise the label is cut with "..." at its end to the room left by " failed: " (68 px) and the reason, but
   never to less than 126 px (about 12 characters): "Open the project f... failed: computer locked".
3. If the line still does not fit (a reason that is not one of ours), it is cut with "..." at its end, as any
   toast is.

Reasons of ours are at most 190 px, so rule 3 only meets the system's own messages, a plugin's detail and "cannot
open <target>". "<Label> finished" and "<Label> needs the computer" cut the label the same way, keeping the words
after it whole. The wording of every reason: `foundations/wording.md`, "Toast reasons (keyboard)".

## Tokens used

`color.surface-2`, `color.line`, `color.text`, `color.text-2`, `color.ok`, `color.error`, `type.text-m`,
`radius.control`, `space.3`, `space.4`, `size.toast-shift`, `motion.toast`.

## States

| State | What changes | Tokens |
|---|---|---|
| Entering | slides up 16 px (`size.toast-shift`) from y 424 to 408 in `motion.toast` (200 ms, ease-out) | |
| Shown | held 3 s (finished, information) or 5 s (failed) | |
| Replaced | a new toast replaces the shown one in place, with no slide; the hold time restarts | |
| Leaving | removed in one frame, no slide | |
| Reduced motion (dimmed or busy) | appears at y 408 in one frame | |
| On Home over an image | unchanged: opaque, theme tokens | |

## Behaviour

* One toast at a time. A tap on it hides it at once and is not delivered to the page underneath.
* The [Level bar](level-bar.md) uses the same box: a toast replaces a shown level bar, and a level bar replaces a
  shown toast, in place. The sound panel's failures use the failed kind ("Volume failed: no reply").
* It closes the navigation strip if that is open. It covers the page indicator while shown.
* Wording: finished is "<what> finished" or a past participle ("Saved"); failed is "<button> failed: <reason>";
  information is "<button> needs the computer".

## Variants by theme switch

`radius`: `radius.control` (3, 10, 14). `typeface`: the text uses Geist or Alexandria. `tile-style` and
`bar-style` do not apply.

## Repaint cost

| Change | Area | How often |
|---|---|---|
| Slide in | 448 x 72 = 32,256 px (14.0 %) per frame, about 6 frames in 200 ms | per toast |
| Appear without slide | 448 x 56 = 25,088 px (10.9 %) | per toast, reduced motion |
| Replace | glyph and text box, 400 x 24 = 9,600 px (4.2 %) | per new toast while one shows |
| Leave | 448 x 56 = 25,088 px (10.9 %); the page underneath redraws | per toast |

## Do / Don't

* Do name the button and the reason in a failure.
* Don't stack toasts or queue more than the latest.
* Don't use a toast for something the user must confirm; use a confirmation page.

## Reference

`toast-ok`, `toast-error`, `toast-info`.
