# Sound panel

## Purpose

The computer's output volume and mute, and its microphone, controlled from Home without the computer in reach.
Opened from the [Sound entry point](sound-entry.md). While it is open it takes the Home widget area; other features
may add rows to it.

## Anatomy

A widget panel in every visual respect (`widget-panel.md`): x 16 to 464, from y 132, corners `radius.frame`,
`color.surface` with a `color.line` rim, on an image `image.panel` with an `image.line` rim. Padding 16 at the top
and the sides; the last row carries its own 16 below its content, so the panel ends at that row's bottom edge.
Content x 32 to 448 (416 wide). Screen positions below.

**Output block** (always first, panel y 16 to 128):

| Part | Position and size | Colour, no image | Colour on an image | Type |
|---|---|---|---|---|
| Head line | 32, 148, 416, 36 (the `type.num-m` line); label, name and value share one baseline | | | |
| Label "OUTPUT" | 32, 161, auto, 20 | `color.muted` | `image.muted` | `type.mono-s`, uppercase, tracking 1 |
| Device name ("Studio Display") | 12 after the label, y 161, up to the value less 16, 20; cut with "..." | `color.text-2` | `image.text-2` | `type.text-s` |
| Value | right edge at 448, y 148, auto, 36: "62%" | `color.text` | `image.text` | `type.num-m` |
| Value, muted | "MUTED", on the same baseline | `color.muted` | `image.muted` | `type.mono-s`, uppercase, tracking 1 |
| Value, no volume control | "—" (U+2014) | `color.muted` | `image.muted` | `type.num-m` |
| Mute button | 32, 188, 56, 56; corners `radius.tile` | `color.surface-2`, rim `color.line`; glyph `color.text` | `image.control`, no rim; glyph `image.text` | |
| Mute glyph | 28 px, centred: `volu`, or `volx` while muted | as the button | as the button | |
| Slider band (touch area) | 100, 188, 348, 56 | | | |
| Slider bar | 100, 206, 348, 20; 24 segments or solid (`bar.md`) | lit `color.accent` (muted: `color.off`), track `color.track` | lit `color.accent` (muted: `image.muted`), track `image.track` | |
| Slider thumb | drawn 12 x 36 at y 198 (a 6 x 30 bar with a 3 px ring), centred on the level; corners `radius.badge`. At 62 %: x 312 to 324 | bar `color.text`, ring `color.surface` | bar `image.text`, ring `image.panel` | |
| No volume control line (in place of the slider) | 100, 206, auto, 20: "THIS OUTPUT HAS NO VOLUME CONTROL" | `color.muted` | `image.muted` | `type.mono-s`, uppercase, tracking 1 |

The thumb's centre follows `slider.md`: segmented, the middle of the gap after the last lit segment; solid, the fill
end; clamped to 6 px from each end of the bar. While muted the thumb stays at the remembered level.

**Rows** (each 72 high, a 1 px hairline at its top: `color.line`, on an image `image.line`). The first row starts at
panel y 128 (screen 260), the second at 200 (screen 332). Positions relative to the row (row x 0 = screen x 32).

| Part | Position and size | Colour, no image | Colour on an image | Type |
|---|---|---|---|---|
| Icon tile | 0, 16, 40, 40; corners `radius.control` | `color.surface-2`, rim `color.line` | `image.control`, no rim | |
| Icon glyph | 20 px, centred | per row | per row | |
| Title | 56, 14, up to the button less 16, 24 | `color.text` | `image.text` | `type.text-m` |
| Status line | 56, 38, auto, 20 | per row | per row | `type.mono-s`, uppercase, tracking 1 |
| Pill button | right edge at 416, 16, label + 32, 40; touch 56 high (y 8 to 64), at least 56 wide | `color.surface-2`, rim `color.line`, label `color.text` | `image.control`, no rim, label `image.text` | `type.mono-s`, uppercase, tracking 1 |

**Microphone row** (always second):

| Microphone | Glyph | Title | Status (colour) | Button |
|---|---|---|---|---|
| In use, not muted | `mic` in `color.warn` / `image.hue-orange` | "Microphone" | "IN USE" (`color.warn` / `image.hue-orange`) | "MUTE" |
| In use, muted | `micoff` in `color.muted` / `image.muted` | "Microphone" | "IN USE, MUTED" (`color.muted` / `image.muted`) | "UNMUTE" |
| Not in use, not muted | `mic` in `color.text-2` / `image.text-2` | "Microphone" | "NOT IN USE" (`color.muted` / `image.muted`) | "MUTE" |
| Not in use, muted | `micoff` in `color.muted` / `image.muted` | "Microphone" | "MUTED" (`color.muted` / `image.muted`) | "UNMUTE" |
| None on the computer | `micoff` in `color.muted` / `image.muted` | "No microphone" | "NOT FOUND" (`color.muted` / `image.muted`) | none |
| No mute control (any of the four states above) | as that state | "Microphone" | as that state | none: the pill is not drawn and there is no target |
| The computer cannot tell whether it is in use, not muted | `mic` in `color.text-2` / `image.text-2` | "Microphone" | no status line | "MUTE" |
| The computer cannot tell whether it is in use, muted | `micoff` in `color.muted` / `image.muted` | "Microphone" | "MUTED" (`color.muted` / `image.muted`) | "UNMUTE" |

A row with no status line keeps the title where it is (it does not centre), so the title never moves when a status
arrives. When the computer cannot tell whether the microphone is in use, the entry point draws no microphone glyph
(`sound-entry.md`): the glyph means "in use", and that is not known.

Pill widths: "MUTE" 70 px, "UNMUTE" 88 px.

**Slider row** (a further row with a level, for example Screen brightness):

| Part | Position and size | Colour, no image | Colour on an image | Type |
|---|---|---|---|---|
| Icon tile and glyph | 0, 16, 40, 40 (`sun` for Screen brightness) | as above, glyph `color.text-2` | as above, glyph `image.text-2` | |
| Title | 56, 4, auto, 24: "Screen brightness" | `color.text` | `image.text` | `type.text-m` |
| Value | right edge at 416, y 6, auto, 20: "70%" | `color.text` | `image.text` | `type.mono-s`, tracking 1 |
| Slider band (touch area) | 56, 16, 360, 56 | | | |
| Slider bar | 56, 38, 360, 20 (4 px below the band's centre, so the thumb clears the title's descenders) | as the output slider | as the output slider | |
| Slider thumb | drawn 12 x 36 at y 30; at 70 %: row x 306 to 318 (screen 338 to 350) | as the output slider | as the output slider | |

**Height.** At most three rows in total, the output block counting as one: the output block plus the microphone row
is 200 high (screen y 132 to 332); with one further row 272 (y 132 to 404). A fourth row would end at y 476, past the
margin, so it is not allowed. At 272 the panel ends above the toast (y 408), so a toast never covers it.

## Tokens used

`color.surface`, `color.surface-2`, `color.line`, `color.raise`, `color.track`, `color.text`, `color.text-2`,
`color.muted`, `color.off`, `color.warn`, `color.accent`, `image.panel`, `image.line`, `image.control`,
`image.track`, `image.text`, `image.text-2`, `image.muted`, `image.hue-orange`, `type.text-m`, `type.text-s`,
`type.mono-s`, `type.num-m`, `radius.frame`, `radius.tile`, `radius.control`, `radius.badge`, `space.1`, `space.3`,
`space.4`, `size.touch-min`, `motion.sound-close`.

## States

| State | What changes | Tokens |
|---|---|---|
| Open, output on | as the anatomy | |
| Output muted | value "MUTED"; mute glyph `volx`; slider fill in off (on an image `image.muted`), thumb at the remembered level | `color.off`, `image.muted` |
| Output with no volume control | the line "THIS OUTPUT HAS NO VOLUME CONTROL" replaces the slider (no target there); value "—"; the mute button stays while the computer says mute works | `color.muted`, `image.muted` |
| Mute not supported | the mute button is disabled: same fill, glyph `color.off` (on an image `image.track`), no target | `color.off`, `image.track` |
| Dragging the volume | thumb, lit segments and value follow the finger; no pressed fill | |
| Waiting for the computer | the dragged level stays shown for up to 1 s until the computer echoes it; the mute and microphone looks do not change before the echo (only the slider is optimistic) | |
| Refused, or not confirmed within 1 s | the control returns to the computer's last state; failed toast "<Label> failed: <reason>" (labels under "Confirmation"; "Volume failed: no reply" after 1 s) | `toast.md` |
| Button pressed (mute button, pill) | fill raise, no rim, content text, while held (on an image `image.track`, `image.text`) | `color.raise`, `color.text`, `image.track`, `image.text` |
| Microphone states | per the microphone table | |
| No computer, feature off | the panel closes with the entry point (`sound-entry.md`) | |
| Dimmed | the panel closes as the display dims | |

## Behaviour

* **Opening.** A tap on the entry point opens the panel. Home switches to its with-widgets layout if it was idle
  (compact clock, date line), the panel takes the widget area from y 132, and the other widgets (media, strips) are
  hidden until it closes. The background stays as it was (wallpaper, artwork or `color.bg`) for as long as the
  panel is open, also when it would change meanwhile (a new track's artwork, a rotating wallpaper): the new
  background shows with the full repaint that closing costs anyway. One full repaint.
* **Closing.** A tap on the entry point; a tap anywhere outside the panel (it only closes: it is not delivered to
  what was under it, and the pager does not move); `motion.sound-close` (6 s) without a touch on the panel, the
  timer restarting with every touch; the display dimming; the link counting as lost. Closing restores the layout Home
  had, with its widgets. One full repaint.
* **Volume.** The touch area is the whole 56 px band. Touch down moves the thumb to the touch x at once; dragging
  follows the finger (value = round((x - bar left) / bar width x 100), limited to 0 to 100). The keyboard asks the
  computer to set the volume at most every 100 ms while dragging and once more on release. While the finger is down
  echoes from the computer do not move the thumb; after release the computer's echoed value places the thumb. A
  volume change does not change mute on the keyboard: if the computer unmutes on a volume change, its echo shows it.
* **Mute.** A tap on the mute button asks the computer to set the output mute to the opposite of what it reports;
  the glyph, value and fill change when the computer echoes it.
* **Microphone.** A tap on the pill asks the computer to set the microphone mute; status, glyph and label change on
  the echo.
* **Confirmation.** Every request is confirmed by the computer echoing the new state. No echo within 1 s of the last
  request, or a refusal: the control returns to the computer's last state and the failed toast names it,
  "<Label> failed: <reason>". The labels are "Volume", "Mute", "Unmute" (the output), "Mic mute" and "Mic unmute"
  (the microphone); the reason is the computer's, or "no reply" after 1 s. The labels are this short on purpose: the
  toast's text box is 384 px, and the longest pair, "Mic unmute failed: no mute control", measures 326 px in Geist
  and 355 px in Alexandria ("Microphone unmute failed: no mute control" would be 402 and 441 and would be cut).
* **Changes from elsewhere** (keys, the computer) while the panel is open update it in place and raise no level bar.
* **Further rows.** Another feature may add a row (the 72 px text row or slider row above) below the microphone row,
  up to the three-row limit; with more on offer, the first ones registered are shown. Each row is one action.

## What the firmware and the computer must provide

From the computer (state, sent when it changes and after each handshake):
* output volume 0 to 100, or a flag that this output has no volume control;
* output muted (true or false), and whether mute is supported for this output;
* the output device name (text, cut on the keyboard);
* microphone present; microphone muted; microphone in use by some app (no app name);
* whether the feature is enabled for this computer (a per-computer flag; off: no entry point, no level bar).

From the keyboard (requests, each answered by the computer echoing the new state, or refused with a short reason):
* set the output volume (0 to 100);
* set the output mute (true or false);
* set the microphone mute (true or false).

The firmware needs: the entry point's target on Home, the panel's layout switch and full repaints, the 1 s
confirmation timer per request, the `motion.sound-close` timer, and the level bar on every page (`level-bar.md`).
The sound contract (`docs/contracts/sound/`) carries all of this: the state and the three requests on its own channel, the two per-computer switches as Home settings.

## Variants by theme switch

| Switch | Effect |
|---|---|
| `bar-style` | slider bars segmented or solid; with solid the thumb sits on the fill end |
| `radius` | panel `radius.frame`, mute button `radius.tile`, icon tiles and pills `radius.control`, thumb `radius.badge` |
| `typeface` | titles and the device name in Geist or Alexandria; labels, status lines and values stay mono |
| `tile-style` | none: icon tiles are neutral controls in both styles |

## Repaint cost

| Change | Area | How often |
|---|---|---|
| Open or close | 230,400 px (100 %), one-off full repaint | on tap, timeout, dimming |
| One volume drag step | changed segments (about 11 x 20 = 220 px each), old and new thumb (2 x 12 x 36 = 864 px), value box (64 x 36 = 2,304 px): about 3,400 px (1.5 %); never more than the band and the value, 348 x 56 + 64 x 36 = 21,792 px (9.5 %) | at the touch rate while dragging, about 30 per second |
| Echoed volume moves the thumb | as one drag step | on each echo |
| Mute change | mute button 3,136 px, bar 6,960 px, value 2,304 px, entry glyph 1,936 px: 14,336 px (6.2 %) | on the echo |
| Microphone change | tile glyph 1,600 px, status line about 5,500 px, pill 3,520 px, entry microphone glyph 400 px: about 11,000 px (4.8 %) | on the echo |
| Device name change | head line, 416 x 36 = 14,976 px (6.5 %) | when the output changes |
| Press and release, mute button or pill | 3,136 px or about 3,520 px | on touch |

## Do / Don't

* Do keep the output block first and the microphone row second.
* Do show the computer's state, not the request: a control that was not confirmed goes back.
* Don't add a fourth row or a scrolling list; the panel holds what fits above y 404.
* Don't animate the thumb to an echoed value; it moves in one step.

## Reference

`sound-panel` (over the wallpaper; two rows), `sound-panel-muted` (over artwork; output and microphone muted),
`sound-panel-rows` (no image; three rows with Screen brightness; also Slate and Paper), `sound-panel-fixed` (an
output with no volume control; microphone muted, not in use).
