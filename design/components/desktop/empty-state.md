# Empty state

## Purpose

What a page or a list shows instead of content that cannot be there: the service is not running, no keyboard is
found, the app is still connecting, or a list has nothing in it. It says what happened and what to do.

## Anatomy

A centred column, text centred. Page form: centred in the page body with 32 extra padding at the bottom (it sits a
little above the middle). Panel form: inside a panel with padding 32 top, 20 sides, 48 bottom.

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Hero tile | 56 x 56, corners `radius.desktop-panel` | `color.surface-2`, 1 px rim `color.line` | |
| Hero glyph | 28 px, centred | `color.text-2`; in a service body `color.error` or `color.warn` by state | |
| Hued hero (list empty states) | as above, in the section's hue | `tinted`: `hue.fill`, rim `hue.edge`, glyph `hue`; `glyph`: `color.surface-2`, rim `color.line`, glyph `hue` | |
| Title | 16 under the hero | `color.text` | `type.desktop-emphasis`, `weight.semibold` |
| Body | 8 under the title, at most 440 wide, wraps | `color.text-2` | `type.desktop-body` |
| Checklist panel | 20 under the body, 440 wide, padding 16 20, left-aligned, steps 12 apart | `color.surface`, 1 px rim `color.line` | |
| Step | number circle (see [Banner](banner.md), 24 round, `color.raise`), gap 12, text | text `color.text-2` | `type.desktop-body` |
| Mono block (service body) | 16 under the body, 520 wide, padding 12 16, at most 8 lines, left-aligned | `color.surface`, 1 px rim `color.line`; text `color.text-2` | Geist Mono `type.desktop-caption` |
| Actions | 20 under the last part, gap 12 ([Button](button.md)) | | |
| Links (service body) | 16 under the actions, 16 apart | link | `type.desktop-body`, `weight.medium` |
| Foot line | 16 under the actions (or the links) | `color.muted`; commands in Geist Mono | `type.desktop-caption` |
| Status line | 16 under the actions | `color.muted` | Geist Mono `type.desktop-caption` |
| Port list (after "Check USB ports") | 16 under the actions, 440 wide, same panel look as the checklist; rows 40 high with hairlines ([List and table](list-and-table.md)) | path `color.text`; product `color.text-2` | path Geist Mono `type.desktop-body` |
| Compact form (an empty table or log) | no hero; one line centred in a 96 high area | `color.muted` | `type.desktop-body` |

Copy per case:

| Case | Glyph | Title | Body and the rest |
|---|---|---|---|
| Service not running | per state | per state | One service body per service state (starting, stopped, did not start, quit unexpectedly, not responding, restarting, wrong version), with the hero glyph in the state's colour, a mono block for the service's own message and a line of links: [App states](../../screens/desktop/states.md). The stopped body: `power`, "The MASS80 service is stopped.", the reason sentence and "The keyboard keeps working, but stats, Quick Actions, time sync and file transfers need the service.", primary "Start the service" with a `playo` glyph, secondary "Open logs", the links "Show details" and "Copy details", foot "Or start it from a terminal with `m80d run`. This window reconnects by itself." |
| No keyboard found | `usb` | "No keyboard found" | "The MASS80 service is running but cannot see the keyboard. Check these, in order:" Steps: "Plug the keyboard in with a USB cable that carries data. Some cables only charge." / "Use a port on the computer itself, not a hub or a display." / "If the keyboard screen says Safe mode, open Device to see what to do." Secondary button "Check USB ports" with a `usb` glyph. Status: "Looking for the keyboard on USB · next try in 4 s (attempt 3)" |
| Connecting | none | none | One line, "Connecting to the MASS80 service", `color.muted`, shown only after 300 ms |
| No plugins | `plug`, purple | "No plugins installed" | "Plugins add pages to the keyboard, like a weather forecast or a timer. Some also run a part on this computer." No action (the page header has "Install from folder") |
| No SD card (Files) | `sd`, teal | "No SD card in the keyboard" | "Put a microSD card in the keyboard to store pictures, icons and plugins." |
| Empty folder | compact | | "This folder is empty." |
| Empty activity log | compact | | "No button has run on Studio Mac yet." |

Port list rows: path and product at the left; at the right a [Status pill](status-pill.md): "MASS80 keyboard" with an
ok dot when `matches`, "Other device" with no dot otherwise, and "Keyboard in safe mode or flash mode" with a warn dot
for the chip's own USB port (VID 303a, PID 1001). Under the list: "Looking for USB ID 303a:4001 named "MASS80 Screen
(m80fw)"." from `usb_filter` and `usb_product`. With no ports: "No serial ports found."

## Tokens used

`color.surface`, `color.surface-2`, `color.raise`, `color.line`, `color.text`, `color.text-2`, `color.muted`,
`color.ok`, `color.warn`, `color.error`, `color.hue-purple`, `color.hue-teal`, `hue`, `hue.fill`, `hue.edge`,
`radius.desktop-panel`, `radius.desktop-control`, `type.desktop-emphasis`, `type.desktop-body`, `type.desktop-caption`, `weight.medium`,
`weight.semibold`, `space.2`, `space.3`, `space.4`, `space.5`, `space.8`.

## States

| State | What changes | Tokens |
|---|---|---|
| Shown | as above, the moment the cause is known | |
| Starting the service | the body becomes the starting body ("Starting the MASS80 service…") at once | |
| Service did not start | the body becomes the did-not-start body with the reason ([App states](../../screens/desktop/states.md)) | `color.error` |
| Checking USB ports | "Check USB ports" shows its loading state; the port list replaces any older list | |
| Port check failed | a caption line: "Could not list the USB ports: <reason>." | `color.error` |
| Link connecting or handshaking | status line: "Connecting to the keyboard on /dev/cu.usbmodem1101" | `color.muted` |
| Link error known | a second status line: "Last error: <text>" | `color.muted` |
| Cause resolved | the page content replaces the empty state with no click | |
| Hover, focus-visible, pressed | only its buttons are interactive (their own states) | |

## Behaviour

* **Keyboard.** The first button is the first Tab stop in the page body. Focus is not moved when a state appears.
* **The service body's buttons** run the app commands of the lifecycle contract (`start_service`, `restart_service`,
  `stop_service`, `reveal`, `service_details`), which work while the service is down; only the actions the app offers
  (`ServiceLifecycle.actions`) are shown. The page recovers by itself when the service is confirmed.
* **Check USB ports** calls `devices.list`. The status line follows `link` (`state`, `attempt`, `retry_in_ms`,
  `endpoint`, `last_error`) and counts down once a second. The safe-mode pill for the chip's USB port is an inference
  from `devices.list`, not a contract.
* The service bodies and the no-keyboard state replace the whole page body on every page that needs them; the
  sidebar stays (device card "Unknown" or "Not connected"). Problem banners may sit above the no-keyboard state, which
  then centres in the space left under them.
* **Timing.** The state appears and leaves in one step; `prefers-reduced-motion` changes nothing.

## Accessibility

* The block is a `region` labelled by its title (an `h2`). A change of state is announced in a polite live region with
  the title ("No keyboard found").
* Steps are an ordered list; the circles are `aria-hidden`, the list numbers them.
* The port list is a `list`; a row reads "/dev/cu.usbmodem1101, MASS80 Screen, MASS80 keyboard".
* `color.text-2` body text on `color.bg-app` is not validated (open point); titles use `color.text`.

## Variants by theme switch

| Switch | Effect |
|---|---|
| `tile-style` | the hued hero only |
| `radius` | hero tile and checklist panel corners through `radius.desktop-panel` |
| `typeface` | words; commands and status lines stay mono |
| `bar-style` | none |

## Do / Don't

* Do say what happened, then what to do, in one sentence each.
* Do keep the sidebar and page title, so the user knows where they are.
* Don't show an error colour for a normal absence; `color.error` is for a failure only (the service did not start
  or quit unexpectedly), never for a service the user stopped.
* Don't show a spinner; the status line says what the app is doing.

## Reference

`state-service-starting`, `state-service-stopped`, `state-service-failed` (mono block), `state-service-crashed`,
`state-service-wrong-version`, `state-no-keyboard`, `state-port-busy` (under banners), `plugins-empty`. Connecting,
no SD card and the compact forms are not rendered.
