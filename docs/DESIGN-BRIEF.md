# Design brief: MASS80 open firmware UI

Audience: a UI/UX designer starting cold. This is everything you need to design a visual language and
screens for the keyboard's touchscreen (and, secondarily, the desktop app) that can actually be built and will
run well on the hardware. Facts are marked **[verified]** (measured or read from code/hardware),
**[emulated]** (true in our emulator, not yet on the real panel) or **[unknown]**.

Repo root: the repository folder. Companion docs:
`docs/ARCHITECTURE.md` (system), `docs/EXTENDING.md` (how code is added), `docs/DESIGN-sleep.md`,
`docs/DESIGN-profiles-and-deck.md`, `docs/contracts/*/README.md` (feature behaviour).

---

## 1. The product in one paragraph

The MW Keys MASS 80 is a TKL mechanical keyboard with a square touchscreen where the navigation cluster
would be. We are replacing the vendor firmware on the **screen module** with our own ("m80fw"): our own UI,
theming and wallpaper system — a clean break, nothing inherited from the vendor look. A background service on
the computer (macOS + Windows) feeds it data and executes actions; a desktop app configures everything. The
screen is a glanceable companion surface next to the user's hands: clock, system stats, a Stream-Deck-style
button grid, plugin surfaces. It is not a phone: interactions are brief, one-handed, often peripheral-vision.

What the owner has asked for so far:
* a **Home screen** with wallpaper and clock (the rest of the home concept is open — ask),
* **System stats**: CPU %, GPU %, CPU clock speed, temperature, memory, network up/down,
* a **Deck** screen: configurable buttons with icons and a default icon library, changing with the connected computer,
* **multi-computer** behaviour (KVM switch): the screen changes context per computer,
* **display sleep + protection** against image retention (moving/dimmed ambient mode, pixel shift),
* **plugins** that can bring their own screen,
* efficient and robust over flashy.

## 2. The canvas

| Property | Value | Status |
|---|---|---|
| Resolution | **480 x 480 px, square** | verified |
| Panel | TFT LCD (ST7701 controller) with LED backlight; listings say IPS | LCD verified, IPS unconfirmed |
| Colour format | **RGB565** (16-bit: 5 bits red, 6 green, 5 blue) end to end | verified |
| Physical size | Not measured. Plausible range 50–72 mm per side (≈170–245 ppi). **Ask the owner to measure the visible area** before fixing type and touch sizes | unknown |
| Bezel | The removable "M-Panel" frames the screen; whether it covers pixels at the edges or has rounded corners is unknown — keep important content ≥ 12 px from every edge until measured | unknown |
| Touch | Capacitive (FT5x06). Firmware uses a single touch point. No hover, no pressure, no haptics, no speaker | verified |
| Backlight | PWM, user brightness 0–100 %; the sleep feature dims it (default dim level 15 %) | verified in code / emulated |
| Viewing | On the desk, to the right of the typing area, ~50–70 cm from the eyes, viewed at a downward angle. LCD contrast and colour shift off-axis: favour strong luminance contrast over subtle hue differences | reasoning |
| Refresh | 60 Hz panel. Real achieved frame rates with our firmware: not measured on hardware | unknown |

## 3. What draws the pixels

* **LVGL 9.2.2** (C library), software rendering on a dual-core ~360–400 MHz RISC-V chip (ESP32-P4).
  There is **no GPU**. Two software draw threads. 32 MB of external RAM (slower than internal) and roughly
  half a megabyte of fast internal RAM shared with everything else.
* One full-screen framebuffer (480x480x2 bytes = 460 KB) in external RAM. LVGL renders **only the areas that
  changed**, in strips 60 lines tall, then copies them into the framebuffer. **Cost is proportional to the
  number of pixels that change per frame** — this is the single most important fact for design.
* No tearing synchronisation yet in our firmware, so large fast-moving areas may tear; small changes won't
  be noticed.
* The emulator (`emu/`) runs the real firmware binary and produces pixel-exact frames **[emulated]**, but it
  tells you nothing about speed, colour accuracy, gamma, viewing angle or backlight bleed. Nothing of ours
  has been seen on the physical panel yet.

## 4. What exists today

Screens (all placeholder-quality, "simple and tasteful dark" pending this design work):

* **Home** — large clock (custom 120 px digits-only font), date, "Host linked / No host" indicator.
  Golden screenshot: `tests/golden/m80fw_home.png`.
* **Stats** — CPU %, GPU %, CPU MHz, temperature, memory, network. `tests/golden/m80fw_stats.png`.
* **Dock** — bottom bar, 64 px tall, one button per screen (icon + label); auto-hides 10 s after the last
  touch and returns on touch. Horizontal swipe also changes screen (a pager).
* **Ambient overlay** — dim clock that changes position every 30 s (shown instead of "off" when the
  always-on-clock option is set, or when the static-content watchdog fires).
* **Refresh pass** — 1.5 s of moving greys before the panel sleeps (normally invisible: backlight is off).
* Coming from features in progress: **Safe mode** screen (reason + "Start normally" + "Flash mode"; must be
  ultra-plain and work with zero assets), **Deck**, per-plugin screens, toasts/overlays.

Current design tokens (`firmware/components/ui/include/ui_screen.h`) — yours to replace:

```
background 0x0B0D10   surface 0x161A21   border 0x232833
text       0xE8EAED   muted   0x8B93A1   accent 0x4FC3F7   ok 0x3DDC84   off 0x5B6270
dock height 64 px     UI refresh tick 250 ms
```

Fonts compiled in today: Montserrat 14, 20, 28, 48 (ASCII, anti-aliased) + the 120 px clock digits.

How a screen is added (so you know the unit of design): one C file that registers
`UI_SCREEN(name, .order, .title, .icon, .create, .refresh)`; `create` builds widgets inside its page;
`refresh` runs every 250 ms and updates only what changed. Shared helpers: `ui_box()` (a surface card),
`ui_label()`. Up to 8 screens. Details: `docs/EXTENDING.md`.

## 5. Surfaces that need a design

On the keyboard:
1. **Navigation model** — pager + dock today. With Deck and plugin screens there will be 4–8 screens and the
   dock buttons shrink; this needs a real answer (icon-only dock, page dots, an overview/launcher, edge
   swipes…). Remember the dock auto-hides.
2. **Home** — clock/date, wallpaper, link state, perhaps one or two glanceable widgets. Wallpaper legibility
   (scrims, text shadows are expensive — see §7).
3. **Stats** — seven-plus values, each possibly **absent** (GPU temperature is absent on Apple Silicon; any
   value can be missing). Values arrive once per second. Decide: numbers only, bars, sparklines, rings.
4. **Deck** — default 4x4 grid (configurable 1–6 per side), buttons with icon and/or label, kinds: push,
   toggle (on/off look), folder; states: idle, pressed, long-press (500 ms), success/failure flash, badge,
   progress. Pages and folders. Layout arrives from the computer; icons are bitmaps rendered on the computer.
5. **States every screen must handle** — no computer connected ("neutral profile"), connected but data not
   yet received, switching computer profile, value absent, error/toast.
6. **Sleep states** — ON → DIM (default 15 % backlight: is the design still legible?) → OFF, and **Ambient**
   (always moving, dim, minimal).
7. **Safe mode** — see §4.
8. **Plugin surfaces** — third parties will draw through an API we define; the design language should give
   them a small set of components and tokens that look right by default.
9. **Overlays** — toasts, confirmations, brightness/volume-style HUDs.

On the computer: the **manager app** — see §5A for everything it must let the user do.

## 5A. Feature inventory: what each surface must show and let the user control

You are designing **both** surfaces. Status key: **built** (code exists and is tested; visuals are
placeholder and unreviewed), **contract** (behaviour and interfaces fixed in `docs/contracts/<name>/`, not
built), **designed** (described in a design doc, interfaces not fixed), **idea** (requested, undefined).

### How the two surfaces relate

* The **computer is where things are configured**; the **keyboard screen is where they are glanced at and
  touched**. Almost nothing is configured on the keyboard itself.
* A background **service** runs all the time and does the work (talks to the keyboard, syncs time, pushes
  stats, runs Deck actions). The **manager app is only a window onto the service**: the user opens it to
  change something and closes it again; closing it must visibly not stop anything. Whether the service also
  gets a menu-bar / system-tray presence is an open design question (§15).
* The user may have **several computers** sharing one keyboard through a KVM switch. Each computer has its own
  install of the app and its own configuration ("profile"); the keyboard shows the profile of whichever
  computer is currently connected.

### A. Keyboard screen (480x480 touch)

| Feature | What the user sees / does on the keyboard | Status |
|---|---|---|
| Home | Clock and date (set automatically by the computer; placeholder before the first sync), wallpaper, which computer is connected / "no computer". Anything else on Home is open — ask the owner | built (plain), concept open |
| System stats | CPU %, GPU %, CPU clock speed, temperature(s), memory used/total, network up/down; per-core CPU is available; any value may be absent | built (plain) |
| Deck | Grid of buttons (default 4x4, 1–6 per side) with icon and/or label; tap, long-press; toggle buttons show on/off; folders and pages; success/failure flash after an action; badges and progress on buttons driven live by the computer or a plugin | contract |
| Plugin screens | A plugin can add its own screen (and Deck actions). Needs default components so third-party screens look native | idea (runtime not designed) |
| Navigation | Move between Home, Stats, Deck and plugin screens (4–8 screens). Today: swipe + auto-hiding bottom dock | built, needs redesign |
| Computer context | On connect (or after a KVM switch and reboot) the right computer's profile appears: its Deck, theme, wallpaper, plugins. Before any computer says hello: a neutral state. Feedback while a profile is syncing | contract |
| Display sleep | Dim after inactivity, then off; wake on touch (first touch only wakes) or when the computer reports activity; optional always-on **ambient** clock instead of off | built |
| Screen protection | Pixel shift, auto-hiding chrome, ambient mode when content has been static too long, a "clear ghosting" refresh pass | built |
| Toasts / overlays | Short messages (action failed, file received, profile switched), confirmations, level HUDs | idea |
| Wallpaper and theme | Shows the wallpaper and theme chosen on the computer; nothing is picked on the keyboard | designed (theming system not specified yet) |
| File transfer | No file UI on the keyboard; possibly a small activity indicator while something is being received | built (no device UI) |
| Safe mode | Bare screen: why it is in safe mode, firmware version, "Start normally", "Flash mode". Must work with no assets, no SD card and possibly no touch | contract, in progress |
| On-device settings | Open question: should anything (e.g. brightness, "sleep now") be adjustable on the keyboard without the computer? Today nothing is | open |
| Virtual keys / media | The vendor firmware had on-screen navigation keys and a music page. Not requested for ours; the Deck covers the use case | not planned |

### B. Manager app on the computer (macOS and Windows)

Technology: Tauri + React + TypeScript in `host/ui/`, plain CSS modules, follows the OS light/dark setting,
left navigation. It is an ordinary desktop UI with none of the keyboard's rendering constraints, and should
feel like the same product. Nobody has visually reviewed the existing screens.

| Area | What the user must be able to see and do | Status |
|---|---|---|
| Overview | Is the service running; is a keyboard connected (and which one: product name + serial); firmware version, uptime, storage free; clear next steps when the service is not running or no keyboard is found | built |
| System stats | The same live values the keyboard is being sent, so the user can check what the screen shows; choose which values are sent and how often | built (viewer only; choosing values is designed) |
| Time | Time is synced automatically; a "sync now" action; time/date format and time zone follow the computer | built (sync), formats are an idea |
| Display settings | Brightness; later theme and wallpaper per computer | built (brightness) |
| Sleep | Dim-after and off-after times, dim level, behaviour when the computer is locked, wake on touch and for how long, always-on clock, pixel shift, static-content limit; "keep awake for 1 hour" / "sleep now" / cancel; current display state with the reason in plain language; recent transitions ("why did it sleep?"); apply to all computers or only this one | built |
| Files | Browse the keyboard's SD card: folders, upload (multiple, queued), download, delete with confirmation, new folder, transfer progress with cancel | built |
| Plugins | See installed plugins with name, version, whether the keyboard part and the computer part are running; install from a folder/package, enable, disable, uninstall with confirmation; per-plugin settings; (later) discover plugins | built (list/install/enable/disable/uninstall), settings and discovery are ideas |
| Deck editor | Arrange buttons on a grid by drag and drop; pages and folders; per button: label, colours, icon (search the bundled icon library or import an image), kind (push/toggle/folder), action; action types: run a program or script, open app/file/URL, hotkey, media key, type text, switch page, multi-step, plus actions contributed by plugins (each with its own generated form); "Test" button; action log showing what ran and whether it succeeded; preview of how the page looks on the keyboard | contract |
| Computers (profiles) | This computer's display name; whether its profile is in sync with the keyboard; which other computers' profiles the keyboard has cached, with "forget"; export a profile to a file and import one; choose per setting whether it is shared by all computers or specific to this one | contract |
| Themes and wallpapers | Pick the keyboard's theme and accent; add wallpapers from images (crop to square, preview at 480x480, the app converts them); rotation schedule; per-computer choice | designed (wallpaper rotation, per-computer) / idea (theme picker) |
| Device maintenance | Firmware version and update; reboot; "restart in safe mode" and "restart in flash mode"; show when the keyboard is in safe mode and what to do; restore-to-stock guidance | contract (reboot modes), idea (update flow) |
| Service | Install/remove "start at login"; service status and version; logs for troubleshooting; which serial port/keyboard it is using when several are attached | built in the CLI, not in the app |
| Keyboard keys and lighting | Remapping keys and controlling the key backlight/light bar. These live on a separate controller reached through the VIA protocol; reserved in the architecture, nothing built. Design may leave room for it in the navigation | idea, deferred |

### Cross-cutting behaviours to design for (both surfaces)

* **Per-computer vs. shared**: many settings can be "all computers" or "this computer". The app needs one
  consistent way to show and change that scope.
* **Absent and stale data**: any stat can be missing; the keyboard can be unlinked; the service can be down.
  Each has a distinct, non-alarming state on both surfaces.
* **Trust and safety around actions**: Deck buttons run programs with the user's own permissions. The editor
  should make it obvious what a button will run, and the log should make it obvious what did run.
* **Honest labels**: e.g. the Apple Silicon GPU figure is "time the GPU was active", which reads high at idle.
* **Nothing depends on the app being open.** Any design that implies the window must stay open is wrong.

## 6. Building blocks available (LVGL 9.2)

Widgets: label, image, button, image-button, bar, slider, arc (rings/gauges), line, chart (line/bar,
sparklines), meter-style scales, switch, checkbox, dropdown, roller, list, table, tabview, tileview (pager),
message box, keyboard, text area, spinner, LED, canvas, animated image, span (mixed-style text).
Layouts: flex and grid. Styling: background colour/gradient, border, outline, radius, padding, opacity,
shadow, text properties, image recolour, transforms (scale/rotate), per-state styles (pressed, checked,
disabled, focused), style transitions and timeline animations with easing.
Built-in icon font: LVGL's symbol set (a small FontAwesome subset) — fine for placeholders, not a design system.

Everything in that list *exists*; §7 says what is *affordable*.

## 7. Performance: what to do and what to avoid

Think in "pixels repainted per frame". 480x480 = 230,400 px. Repainting all of them every frame is the
worst case and should be reserved for rare, short moments (screen change).

**Cheap — use freely**
* Solid fills, rectangles, borders, modest corner radii on smallish objects.
* Text in pre-rendered bitmap fonts; changing a few characters repaints only their bounding boxes.
* Opaque images blitted 1:1 in RGB565 (wallpaper as a static background costs nothing until something moves over it).
* Small, localised animations: a value ticking, a 40 px ring advancing, a button's pressed state, a toast sliding a short distance.
* Opacity/colour **state** changes on small objects.
* Updating at the data rate: stats change once per second — animate between values only if the animated area is small.

**Costly — use sparingly, keep small**
* Alpha blending over large areas (translucent panels, scrims over wallpaper, fades of whole screens). Each blended pixel is read-modify-write in slow memory.
* Rounded corners / clipping on large containers; anti-aliased arcs and lines with large radii; thick arcs that animate every frame.
* Gradients over large areas (and they band — see §8).
* Images with per-pixel alpha at large sizes; image **scaling or rotation** at runtime (pre-render at final size instead).
* Shadows: every shadow is a blurred alpha mask. A few small static ones are fine; animated or large ones are not.
* Full-screen transitions (slide/fade between pages): acceptable briefly, but design them to tolerate a lower frame rate (short distance, ease-out, ≤ 200–250 ms), or prefer an instant cut with a small moving accent.
* Long scrolling lists with complex rows; charts with many points redrawn every second.

**Avoid**
* Blur / frosted glass / backdrop effects (not available; emulating them is prohibitive).
* Continuous full-screen animation (animated wallpapers, particle fields, video) as a default. A slow
  ambient motion is fine if only a small region moves per frame.
* Layer-level effects on big subtrees (opacity or transform applied to a whole page forces off-screen rendering of the page).
* Runtime decoding of PNG/JPEG for UI chrome (not enabled; slow; memory-hungry). There is a hardware JPEG decoder suitable for photos/album art, not for icons.
* Many font sizes/weights (see §8): each one is flash space and design noise.
* Anything that must be perfectly smooth at 60 fps over a large area. Assume 20–30 fps for big moves until measured on hardware.

**Rules of thumb**
* A frame that repaints ≤ ~15–20 % of the screen is comfortably fast; plan most motion inside that.
* Prefer moving a small accent over moving a large surface.
* Static complexity is free; **changing** complexity is what costs.
* Design each animation with a "reduced" variant (instant state change) — it will be used when the device is busy and for the dimmed state.

## 8. Colour, type, icons, images

**Colour (RGB565)**
* Only 32 levels of red/blue and 64 of green: **smooth gradients band**, especially dark-to-darker ones and
  large soft glows. Use flat colour, or short/steep gradients, or pre-dithered images.
* Near-black distinctions (e.g. 0x0B0D10 vs 0x161A21) may collapse or tint on the real panel; define
  surfaces by clear luminance steps and/or 1 px borders, not by faint shade differences. Unverified on hardware.
* Grey neutrals can pick up a green/magenta cast from 5-6-5 rounding; check tokens after quantisation
  (the emulator shows the quantised result exactly).
* An LCD backlight is on regardless of content: a dark theme does not save power or prevent retention, but it
  reduces glare next to a monitor and hides backlight bleed less well. Light themes are possible. Both must work at 15 % backlight.
* Minimum contrast: aim for WCAG AA (4.5:1) for text at default brightness, and check legibility when dimmed.

**Type**
* Fonts are **pre-rendered bitmaps per size and weight**, compiled into the firmware (or loaded from the SD
  card as LVGL binary fonts). No runtime font scaling. A text size not in the set does not exist.
* Budget: a Latin font at 4-bit anti-aliasing costs roughly its pixel area per glyph — tens of KB for small
  sizes, hundreds of KB for display sizes with full ASCII. Digits-only display fonts (like the 120 px clock)
  are cheap. Keep the scale small: e.g. caption / body / title / display + one numeric display face.
* Tabular (fixed-width) digits matter: values update in place every second and must not jitter.
* Glyph coverage is a decision: ASCII only today. Latin-1/Latin Extended is affordable; CJK is megabytes
  per size and would need a subset or SD-card fonts.
* Licensing: fonts must be redistributable (OFL or similar). Montserrat (OFL) is what is there now.
* Small text: without knowing the physical size, treat 14 px as the floor for secondary text and ≥ 20 px for anything read at a glance; revisit once the panel is measured.

**Icons**
* Best format: **alpha-only (A8) bitmaps** or an **icon font** — one colour channel, recoloured by style,
  so one asset serves every theme and state. Design icons as single-colour glyphs on a pixel grid at the
  exact sizes used (e.g. 24, 32, 48, 72).
* Multi-colour icons are full bitmaps per theme; reserve them for Deck button art supplied by users.
* Deck icons are rendered on the computer at the button's pixel size and uploaded; the device only blits them.

**Images / wallpapers**
* Native format is raw RGB565 (optionally with a separate 8-bit alpha) at final size. 480x480 wallpaper =
  460 KB on the SD card, loaded into external RAM. Conversion (crop, scale, dither) happens on the computer.
* If text sits on wallpapers, the wallpaper pipeline (on the computer) can bake in a darkened/blurred region
  so the device never blends a scrim at runtime — design with that in mind.

## 9. Screen protection is a design constraint, not an afterthought

(`docs/DESIGN-sleep.md`) The panel can retain a faint ghost of static content. The firmware enforces:
* **Pixel shift**: the whole UI drifts within ±3 px. Leave ≥ 4 px of bleed around edge-anchored elements;
  nothing may rely on touching the exact screen edge.
* **Auto-hiding chrome**: the dock (and any persistent status element) hides after 10 s without touch.
  Screens must look complete without the dock.
* **Static-content watchdog**: if < 10 % of sampled pixels change for a configurable time (default 10 min)
  the device switches to Ambient. Screens that are meant to be left up should have gentle built-in variation
  (the home clock is the classic ghost source: consider layout drift, alternating positions, thin strokes).
* **Ambient mode** is always moving and dim; **dimmed mode** is the same UI at ~15 % backlight.
* Avoid large, permanent, high-contrast static shapes (logos, thick frames, fixed bright bars).

## 10. Touch and interaction

* Finger, not stylus; often a quick reach from the home row. Use large targets: until the panel is measured,
  treat **72 px** as the comfortable minimum and 56 px as the absolute floor, with ≥ 8 px gaps. (At a 4x4
  Deck grid each cell is ~104 px with gutters.)
* Gestures available: tap, long-press (500 ms on Deck), horizontal swipe between screens, drag (sliders).
  Avoid gestures that start at the very edge (bezel) and multi-touch.
* Every touch target needs an immediate **pressed** state (cheap: colour/opacity change of that element);
  the action's success/failure may arrive from the computer tens of milliseconds later (Deck "ack" flash).
* The **first touch on a sleeping or dimmed screen only wakes it** and is not delivered — never rely on a
  single tap working from dark.
* No keyboard focus model on the device (it has no arrow-key input from the main keyboard — the key matrix
  is a separate controller).
* Feedback is visual only.

## 11. Data you will be displaying

Stats arrive once per second in these units (convert for display): CPU and GPU utilisation as percent x10
(0–1000), per-core list, CPU MHz, temperatures in °C x10, memory used/total in MiB, network up/down in
bytes per second, each **optional**. On Apple Silicon the GPU figure is "time the GPU was powered", which
reads tens of percent on an idle desktop — label it honestly (e.g. "GPU active"). Time comes from the
computer; before the first sync the clock shows a placeholder. Link state: linked / not linked (after 15 s of
silence). Which computer: name + per-computer profile.

## 12. Theming requirements

* The design language must be expressible as **tokens** (colours, radii, spacing, type scale, motion
  durations) that compile to C constants now and to a runtime theme later. Per-computer profiles can select a
  theme and wallpaper, so more than one theme must hold together (at least dark and light; ideally an accent
  the user can change).
* Themes are data: colours, wallpapers, icon tint — not new layouts or effects.
* Plugins and the Deck consume the same tokens.

## 13. How to prototype and check your work

* Fastest loop for exploration: static mockups at exactly **480x480** (HTML/CSS or images). Quantise to
  RGB565 before judging colour (drop to 5/6/5 bits per channel) and apply the rules in §7.
* Ground truth: implement in the firmware and look at it in the emulator.

```sh
cd <repository folder>
firmware/build.sh                                            # Docker build, a few minutes -> firmware/build/m80fw.bin
.venv/bin/python emu/gui.py --fw firmware/build/m80fw.bin    # window; mouse = finger; S = screenshot; Q = quit
```

  Scripted screenshots (for before/after comparisons):

```python
from emu.harness import Mass80
kb = Mass80('firmware/build/m80fw.bin').boot()
kb.swipe(400, 240, 80, 240).run_ms(500).screenshot('build/stats.png')
```

  For live data, start the emulator with `--link-port 5580` and run the service against it
  (`host/README.md`, "Against the emulator"). `tests/m80fw_util.py` shows how tests feed fake stats and time.
* Regression: screens have golden screenshots in `tests/golden/` compared in `tests/test_m80fw_ui.py`
  (regenerate with `M80_UPDATE_GOLDEN=1`). Any visual change must update them deliberately.
  `tools/test-all.sh --lane firmware` runs the firmware + emulator suites.
* A custom font: see `firmware/components/ui/fonts/gen_clock_font.py` (renders a TTF to an LVGL bitmap font).
* Coordinate with the maintainer before editing shared UI files (`ui.c`, `ui_screen.h`): other
  features are built in parallel; new screens live in their own files.

## 14. What a good outcome looks like

1. A short design-language document: principles, tokens (colour, type scale with exact px sizes and glyph
   sets, spacing, radii, elevation without relying on shadows, motion durations/easings and their reduced variants).
2. Component specs with states: card/surface, value tile, bar/ring, list row, button (Deck: push/toggle/folder
   + pressed/long-press/ack/badge/progress), dock/navigation, toast, empty/absent/disconnected states.
3. Screen designs at 480x480 for Home, Stats, Deck, Ambient, Safe mode, and the navigation model — each
   shown at full and 15 % brightness, with and without dock, with absent data.
4. An asset list with formats and sizes (fonts, icon set as single-colour glyphs, default wallpapers,
   default Deck icon pack and its licence).
5. A per-screen "repaint budget" note: what changes each second/frame and roughly how much of the screen.
6. The desktop app, designed to the same depth as the keyboard: information architecture covering every
   area in §5A-B (including the ones not built yet: Deck editor, Computers, Themes and wallpapers, Device
   maintenance, Service), key screens in light and dark, the shared-vs-this-computer scope pattern, empty and
   error states, and how it shares identity with the keyboard UI.

## 15. Open questions to raise with the owner

* Physical screen size and what the M-Panel bezel covers (drives type and touch sizes).
* The rest of the Home screen idea (their sentence was cut off: "I love the idea of a Home Screen that…").
* Dark only, or dark + light? User-selectable accent?
* Languages/glyph coverage beyond English.
* How playful vs. utilitarian; any brands/products they want it to feel like (or not like).
* Navigation with 4–8 screens.
* Should the background service have a menu-bar / system-tray presence (status, "keep awake", open the app),
  or is the manager app the only visible surface?
* Should anything be adjustable on the keyboard itself without the computer (brightness, sleep now)?
* Should the app show a live preview of the keyboard's screen (useful for the Deck editor and wallpapers)?
* Themes: how much may a user change — accent only, a few presets, or full custom palettes?
* Whether real-panel photos of prototypes are possible soon (first hardware flash is pending a safe-mode
  feature; until then everything is emulator-only).
