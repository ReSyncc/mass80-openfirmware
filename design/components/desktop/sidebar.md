# Sidebar

## Purpose

The fixed left column: which keyboard this is and its link state, the navigation to every page in two sections,
and the MASS80 service state pinned at the bottom. It is the same on every page and in every state.

## Anatomy

Window coordinates at 236 px. Padding 16 top (`space.4`), 12 left, right and bottom (`space.3`).

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Column | 0, 0, 236, full height; 1 px right edge at x 235 | `color.bg-side`, edge `color.line` | |
| Top band (traffic lights) | y 0 to 48; macOS lights 12 x 12 at x 20, 40, 60, y 16 (drawn by the OS; the reference stands them in) | stand-ins `image.hue-red`, `image.hue-yellow`, `image.hue-green` | |
| Keyboard card | 12, 48, 211, 60; padding 0 12, gap 12; corners `radius.desktop-control` | `color.surface-2` | |
| Card glyph (`kbd`) | 24, 66, 24, 24 | `color.text-2` | |
| Card name ("MASS 80") | 60, 60, auto, 20 | `color.text` | `type.desktop-body`, `weight.semibold` |
| Card state line | 60, 80, auto, 16: 8 px dot, 8 gap, word | dot per state, word `color.muted` | `type.desktop-caption` |
| Navigation | 12, 124, 211, auto; items 4 apart (`space.1`) | | |
| Section label ("SCREEN", "KEYBOARD") | block 40 high: padding 16 top, 8 sides, 4 bottom; text at x 20 | `color.muted` | uppercase label: `type.desktop-caption`, Geist Mono, `weight.medium`, tracking 1 |
| Nav item | 211 x 32; padding 0 4, gap 12; corners `radius.desktop-control` | none at rest | |
| Hue chip | 4 from the item's left: 24 x 24, corners `radius.desktop-control` minus 2 (1/6/10), no rim | `hue.fill` | |
| Chip glyph | 16 px, centred | `hue` | |
| Nav label | x 52 in the window, one line | `color.text-2` | `type.desktop-body`, `weight.medium` |
| Service row | 12, window height - 44, 211, 32; padding 0 8, gap 8 | | `type.desktop-caption` |
| Service dot and words ("Service running") | 8 px dot, 8 gap, words: one line, at most 179 wide, cut with an ellipsis | dot per state, words `color.muted` | `type.desktop-caption` |
| Service version ("0.4.1") | right edge at x 215; only while running | `color.muted` | `type.desktop-caption`, Geist Mono |

Items, in order, with glyph (reference names, `design/assets/icons/map.json`) and hue: Overview (`home`, blue);
SCREEN: Appearance (`theme`, pink), Stats (`chart`, green), Quick Actions (`grid`, orange), Plugins (`plug`,
purple); KEYBOARD: Display & Sleep (`moon`, yellow), Files (`dir`, teal), Computers (`monitor`, neutral), Device
(`chip`, red). At 760 high the items sit at y 124, 204, 240,
276, 312, 392, 428, 464, 500; the labels' blocks at 160 and 348. At the 600 px minimum the service row sits at
y 556, 24 below the last item.

## Tokens used

`color.bg-side`, `color.line`, `color.surface`, `color.surface-2`, `color.raise`, `color.text`, `color.text-2`,
`color.muted`, `color.ok`, `color.warn`, `color.error`, `color.off`, `color.accent`, `hue`, `hue.fill`, `color.hue-neutral`,
`color.hue-neutral-fill`, `image.hue-red`, `image.hue-yellow`, `image.hue-green`, `radius.desktop-control`,
`space.1`, `space.2`, `space.3`, `space.4`, `size.desktop-sidebar`, `size.desktop-control`, `type.desktop-body`,
`type.desktop-caption`, `type.mono-s`, `weight.medium`, `weight.semibold`, `motion.desktop-hover`,
`motion.desktop-ease-enter`, `motion.desktop-ease-leave`.

## States

| State | What changes | Tokens |
|---|---|---|
| Nav item, default | no fill; label text-2; chip in its hue | `color.text-2`, `hue.fill`, `hue` |
| Nav item, hover | fill surface (one step above `color.bg-side`); label text | `color.surface`, `color.text` |
| Nav item, focus-visible | 2 px accent ring, 2 px gap, corners 10/10/14 (radius + 2) | `color.accent` |
| Nav item, pressed | fill raise; label text | `color.raise`, `color.text` |
| Nav item, current page | fill surface-2; label text; hover does not change it | `color.surface-2`, `color.text` |
| Card: Connected | dot ok, "Connected" | `color.ok` |
| Card: Connecting | dot off, "Connecting" (link `handshaking`: a keyboard port is open and the greeting is in flight) | `color.off` |
| Card: Not connected | dot off, "Not connected" (service running, link `connecting` or `waiting` with no keyboard; also while `fw.status.recovery` is set, although the chip's own port is on the bus) | `color.off` |
| Card: Restarting | dot off, "Restarting" (after a restart from Device, until `link.generation` increases) | `color.off` |
| Card: Unknown | dot off, "Unknown" (the service is in any state but running) | `color.off` |
| Card: Safe mode | dot warn, "Safe mode" (never while `fw.status.recovery` is set: recovery is not safe mode, [App states](../../screens/desktop/states.md)) | `color.warn` |

The service row follows `ServiceLifecycle.state` (the Tauri event `m80:service`, lifecycle contract). The version shows
only while running; in every other state the row has no version.

| Service state | Dot | Words | Tokens |
|---|---|---|---|
| `checking` (the app has just started and has not decided yet) | off | "Connecting to the service" | `color.off` |
| `starting` | off | "Starting the service" | `color.off` |
| `running` | ok | "Service running", version | `color.ok` |
| `running` while a stop runs (`stopping`) | off | "Stopping the service" | `color.off` |
| `not_responding` | warn | "Service not responding" | `color.warn` |
| `stopped` | off | "Service stopped" | `color.off` |
| `failed_to_start` | error | "Service did not start" | `color.error` |
| `crashed` | error | "Service quit unexpectedly" | `color.error` |
| `restarting` | off | "Restarting the service" | `color.off` |
| `wrong_version`, the app's own service (`managed` `login_item` or `app`) | warn | "Service needs a restart" | `color.warn` |
| `wrong_version`, a service started outside the app (`managed` `elsewhere`) | warn | "Service cannot be used" | `color.warn` |

Widths at 12 px (Geist / Alexandria): the longest, "Service quit unexpectedly", is 142 / 155 of the 179 px the words
have; "Connecting to the service" 141 / 152. Words that do not fit are cut with an ellipsis; the status region still
reads the whole words.

Nothing in the sidebar is disabled: every page opens in every state and shows its own empty state.

## Behaviour

* Keyboard: the navigation is one tab stop (roving focus) on the current item. Up and Down move focus, Home and End
  jump to the first and last item, Enter or Space opens the page; section labels are skipped. The focus ring
  follows the item corners.
* Pointer: a click on the whole 211 x 32 item opens its page. The card and the service row are status only, not
  targets.
* Opening a page is instant: no transition, the content area scrolls back to the top.
* Hover colours change over `motion.desktop-hover`, `motion.desktop-ease-enter` in, `motion.desktop-ease-leave`
  out; none with reduced motion.
* The chips keep `hue.fill` in both tile styles: they are the section's identity colour, not a tile.
* macOS: the OS draws the traffic lights in the top band, which is also a window drag area. Windows: the window
  controls are the system's at the top right; the band stays empty so the card sits at y 48 on both platforms.

## Accessibility

* `nav` named "Sections"; each section is a group named by its label; items are links with
  `aria-current="page"` on the current one. A screen reader hears "Appearance, link, current page".
* The card is a status region (`role="status"`, polite): "MASS 80, Connected" is announced when the state changes.
  The service row is a second status region: "Service did not start" is announced when the state changes (not the
  version; not "Stopping the service" when a restart follows at once, since "Restarting the service" replaces it).
* Contrast: nav labels in `color.text-2` and the state words in `color.muted` sit on `color.bg-side` or
  `color.surface-2`. `color.bg-side` is not part of theme validation (see [App shell](app-shell.md)). The state is
  never colour alone: the dot always has a word, and the two error states and the two warn states have words of
  their own.

## Variants by theme switch

| Switch | Effect |
|---|---|
| `radius` | card, item and chip corners (control 3/8/12, chip 1/6/10) |
| `typeface` | card name and nav labels in Geist or Alexandria; section labels and version stay mono |
| `tile-style` | none: chips are always `hue.fill` with no rim |
| `bar-style` | none |

## Do / Don't

* Do keep the item order, names and hues above; they match the keyboard and the brief.
* Do keep the sidebar visible in every state, including service down and safe mode.
* Don't add badges or counts to nav items.
* Don't scroll or collapse the sidebar; at the minimum height everything fits.

## Reference

Every page; `state-service-starting` (Starting the service), `state-service-stopped` (Unknown, Service stopped),
`state-service-failed` (Service did not start), `state-service-crashed` (Service quit unexpectedly),
`state-service-wrong-version` (Service needs a restart), `device-service-notes` (the running service's version, 0.4.0),
`state-no-keyboard` (Not connected), `state-safe-mode` (Safe mode). Not rendered: Connecting to the service,
Stopping the service, Service not responding, Restarting the service, Service cannot be used.
