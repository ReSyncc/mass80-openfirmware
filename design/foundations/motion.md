# Motion

The keyboard has no GPU. Every pixel that changes costs time, so motion on the keyboard is minimal. Cost is
proportional to the pixels changed per frame.

## Keyboard

| Event | Behaviour | Duration | Easing | Reduced variant |
|---|---|---|---|---|
| Pressed state | Instant change to the pressed look | 0 ms | none | same |
| Page change | A cut. Only the page indicator moves | 0 ms | none | same |
| Acknowledgement flash | Tile shows the check (`color.ok`) or cross (`color.error`) look, then returns | `motion.flash` (300 ms) | none: a step on and a step off | same |
| Toast | Slides up 16 px (`size.toast-shift`) into place | `motion.toast` (200 ms) | ease-out | Appears in place, no slide |
| Toast leaving | Removed in one frame | 0 ms | none | same |
| Long press | The long action fires at 500 ms (deck contract); the long-press look holds until release | 0 ms | none | same |
| Page indicator and navigation strip | Appear on touch, hide 10 s after the last touch | 0 ms | none | same |
| Switch, slider | Instant state change; the knob and thumb jump | 0 ms | none | same |
| Ambient clock | Jumps to a new position every 30 s | 0 ms | none | same |

Every animation has a reduced variant that is an instant state change. The reduced variant applies automatically
while the display is dimmed and while the keyboard is busy (a sync or file transfer is running). There is no user
setting for it on the keyboard. Today the toast slide is the only animation with a separate reduced form.

Motion tokens live in `tokens/core.json`: `motion.flash` and `motion.toast` (with its ease-out easing).

## Desktop

The desktop has a GPU, but the same restraint applies: motion confirms a change, it never decorates.

| Event | Duration | Entering | Leaving |
|---|---|---|---|
| Hover and press colours (fill, rim, label) on every control | `motion.desktop-hover` (120 ms) | `motion.desktop-ease-enter` | `motion.desktop-ease-leave` |
| Floats appearing and leaving: menu, tooltip, toast, dialog and its scrim | `motion.desktop-panel` (200 ms) | `motion.desktop-ease-enter` | `motion.desktop-ease-leave` |
| A Quick Actions tile settling into its new cell after a drop; a cancelled drag returning | `motion.desktop-panel` | `motion.desktop-ease-enter` | `motion.desktop-ease-leave` |

* **Easing (settled):** entering uses ease-out (`motion.desktop-ease-enter`, `cubic-bezier(0, 0, 0.2, 1)`), leaving
  uses ease-in (`motion.desktop-ease-leave`, `cubic-bezier(0.4, 0, 1, 1)`). "Entering" is a state or float
  arriving (hover on, a menu opening); "leaving" is it going away (hover off, a menu closing).
* A float enters and leaves as a fade (opacity 0 to 1 and back). A toast also rises 8 px as it enters. The dialog
  scrim fades with its box.
* **Never animated on the desktop:** values (numbers, bars, sliders, progress jump to the new value), a theme change
  (all colours swap at once), page changes in the sidebar (a cut), layout changes (stacking columns), the device
  preview (it repaints like the keyboard: a cut).
* **Reduced motion:** with `prefers-reduced-motion: reduce` every transition and animation is removed; every state
  change is instant, floats appear and disappear at once, and a dragged tile jumps with the pointer.
* Timers are not motion: the tooltip delay (500 ms), the 300 ms "Loading…" delay and toast hold times (5 s, errors
  8 s) stay the same with reduced motion.

## What must never animate on the keyboard

* **Large areas.** No full-screen or wide-panel fade, slide or wipe.
* **Panel opacity.** Widget panels and any translucent surface never animate their opacity. A panel is drawn
  once when it appears.
* **Backgrounds.** A wallpaper or artwork change repaints the whole screen once, on track change or wallpaper
  rotation. Never continuously, never as a cross-fade.
* **Bars as tweens.** A bar value jumps to its new quantised value. It does not glide.
* **Anything per second** on a large region. The Home clock repaints its whole box, once a minute.
* No shadows, blur or gradients appear at all, so none can animate.

## Repaint budget thinking

Before adding any change to a screen, count the pixels it repaints. The screen is 230,400 px.

1. Find the smallest rectangle that contains the change. Update only that rectangle.
2. Estimate cost as area. A full screen is 230,400 px. A 448 x 8 bar is 3,584 px, one of its segments about
   120 px. A media time readout is about 800 px. A 4 x 4 tile is 10,609 px.
3. Rank the screen's updates: once per minute, once per second, on touch. A per-second update must stay under a
   few thousand px.
4. State changes that need a whole-screen repaint (page change, theme change, background change, the pixel-shift
   step every 60 s) happen only on a user action or a rare event, and never together with another full repaint.
5. Quantise values so most updates change nothing: a 24-segment bar repaints only when the segment count
   changes.

Every screen spec in `screens/keyboard/` carries a repaint budget table: what changes, how often, the area in px
and as a share of the screen.

## Do and don't

* Do make state changes instant and show them by colour.
* Do coalesce several value updates into one repaint of one region.
* Don't use motion to draw attention. Use colour and position.
* Don't loop an animation. Nothing on the keyboard loops, with one exception: the start-up screen's waiting
  segment and, in a hung start, its travelling segment are repeating step changes of one or two 32 px squares
  (see `screens/keyboard/boot.md`).

## Open points

* None for the desktop. On the keyboard, see the screen specs.
