# MASS80 design system: design spec

Status: **draft for the owner's approval** (2026-11-13). Nothing described here is built yet.
Audience: whoever plans and builds the design system folder, and whoever consumes it. Background facts about the hardware and the product are in `docs/DESIGN-BRIEF.md`; this spec does not repeat them, it records what was decided.

Marking used below: **[owner]** = the owner said or chose this. **[maintainer]** = decided by the maintainer on
2026-11-13, pending the owner's veto. **[design]** = chosen in this spec, not confirmed by anyone else.

---

## 1. Intent

One visual language for two surfaces of the same product: the 480 x 480 touchscreen on the keyboard (firmware
`m80fw`, LVGL, no GPU, 16-bit colour) and the desktop manager app (`host/ui`, Tauri + React). The deliverable
is a **design system folder** that an implementer can build any screen from, on either surface,
without asking a designer: tokens, a theme system, component specs with states, screen designs, assets, and
the rules that tie them together.

Why now: every screen that exists is placeholder-quality and unreviewed, four large features (Deck, profiles,
plugins, themes) are about to be built in parallel by different contributors, and without a shared system each one
will invent its own look.

## 2. Goals, non-goals, anti-goals

Goals
1. A dark, modern, minimal look the owner likes, with enough colour that it does not read as monochrome. **[owner]**
2. A theme system robust enough for several built-in themes now and user-created themes later. **[owner]**
3. The same theme drives the keyboard and the desktop app, from one source of truth.
4. Everything on the keyboard is affordable on the hardware: flat fills, no blur, no large alpha, no gradients.
5. Specs precise enough to implement without interpretation: exact px, token names, every state.
6. A desktop app with a left sidebar covering every management area. **[owner]**

Non-goals
* Implementing the screens in firmware or React. This work produces the system; lanes build from it.
* Key remapping and lighting UI (deferred in the architecture). The navigation leaves room for it.
* A light-first experience. One light theme exists to prove the theme system; dark is the default. **[owner: mostly dark]**

Anti-goals (a result that does these has failed even if it looks good)
* A look that depends on effects the keyboard cannot draw, so the two surfaces drift apart.
* Themes that can break legibility or layout. A user theme must never produce an unreadable screen.
* Anything that needs Apple-licensed assets (SF Symbols, San Francisco) to look right.
* Editing files that belong to other features. See §3.

## 3. Constraints

Hardware and rendering (details: brief §2, §3, §7, §8)
* 480 x 480, RGB565, software rendering. Cost is proportional to pixels changed per frame.
* No blur; alpha blending and rounded clipping only on small areas; no gradients over large areas.
* Fonts are pre-rendered bitmaps per size and weight. A size not in the set does not exist.
* Flash budget for built-in fonts: 400 KB target, 600 KB ceiling. **[maintainer]**
* Pixel shift moves the whole UI by up to 3 px: keep 16 px screen margins (12 safe + 4 bleed).
* Touch targets: 72 px comfortable, 56 px floor, 8 px gaps. First touch on a dark screen only wakes it.
* The default dim level is 15 % backlight. Every theme must stay legible there.
* The physical size of the screen and what the bezel covers are **unknown**. Every px size in the type and
  touch scales is provisional and must live in tokens so one change regenerates everything.

Licensing
* Fonts and icons must be redistributable. Chosen: Geist and Geist Mono (SIL OFL), Lucide icons (ISC).
  Licence texts are committed next to the assets.

Repository process **[maintainer]**
* Work happens in the worktree `design-system` (a sibling folder `mass80-wt/`) on branch `design-system`, never in the main checkout.
* Only **add** files: `design/**`, `docs/contracts/theme/**`, `tools/gen_tokens.py`, one `tools/test.d/` script,
  and the generator's output files (new files, see §12). Do not edit `ui.c`, `ui_screen.h`, `global.css` or
  other contracts; changes needed there are handed to the maintainer as a list (§13).
* No firmware or Rust builds in this worktree (disk is tight). Python and headless-browser rendering are fine.
* Generated files are committed and checked for freshness by a `tools/test.d/` script.

Review **[owner]**
* Designs are reviewed as PNG images, not as web pages or files to open.

## 4. Approaches considered

Three directions were mocked up on both surfaces (keyboard Home, Stats, Quick Actions; desktop editor).

| | 1 Clear | 2 Graphite | 3 Layered |
|---|---|---|---|
| Idea | Wallpaper behind everything, frosted glass panels | Flat opaque surfaces, hairlines, mono numerals | Solid content, glass only on floating chrome, colour icon tiles |
| Keyboard cost | Computer must pre-render glass into every screen background | Everything drawn live with flat fills | Flat fills plus a prepared Home wallpaper |
| Risk | Panels cannot move or resize; weakest when dimmed | Reads as monochrome | Moderate |

**Chosen: Graphite [owner]**, with two changes the owner asked for: more colour, and a real theme system.
Clear was dropped because it needs a new rendering pipeline and loses definition at 15 % backlight. Layered
was recommended and not chosen; its coloured icon tiles informed how colour was added to Graphite.

Two ways of adding colour to Graphite were then mocked up:
* **Glyph colour**: surfaces stay neutral; each button's icon and each stat's bar takes a colour.
* **Tile colour**: each button and stat card is filled with a deep tint of its colour.

Both are kept, as a per-theme setting called tile style (§6). **[design]** The default Graphite theme uses tile
colour; the owner has seen both and has not yet picked the default.

## 5. The Graphite language

Principles, in priority order when they conflict:
1. **Glanceable.** The keyboard screen is read in peripheral vision from 50 to 70 cm. Big numerals, few words.
2. **Flat and honest.** Surfaces are solid fills separated by luminance steps and 1 px hairlines. No shadows,
   gradients, blur or translucency on the keyboard. The desktop follows the same rule except for one shadow
   on floating menus and dialogs.
3. **Colour means something.** Neutral chrome; colour is reserved for identity (which button, which stat),
   state (on, ok, warning, error) and one accent for the primary action or selection.
4. **Numbers are instruments.** All changing values are set in the monospaced face with tabular digits, so
   nothing jitters when a value updates.
5. **One product.** A component on the desktop that mirrors one on the keyboard (a tile, a stat row) uses the
   same tokens and proportions.

Signature elements: the segmented bar, uppercase mono labels with wide tracking, the solid colour block for a
toggle that is on, the framed wallpaper on Home.

## 6. Colour and themes

### 6.1 What a theme is **[design; shape confirmed feasible by the maintainer]**

A theme is data. It can change colours and a few switches from fixed lists. It cannot change layout, spacing
or type sizes, and it cannot bring its own fonts or images.

A **theme source** is what a person or the app writes:

| Part | Content |
|---|---|
| Identity | `id`, `name`, `scheme` (`dark` or `light`) |
| Neutrals | 12 colours: `bg`, `bg-app`, `bg-side`, `surface`, `surface-2`, `raise`, `line`, `track`, `text`, `text-2`, `muted`, `off` |
| Accent | `accent`, `on-accent` |
| Status | `ok`, `warn`, `error` |
| Hues | 8 named colours: `red`, `orange`, `yellow`, `green`, `teal`, `blue`, `purple`, `pink` |
| Switches | `tile-style` (`glyph`, `tinted`), `radius` (`sharp`, `soft`, `round`), `bar-style` (`segmented`, `solid`), `typeface` (`geist`, `alexandria`); see §6.8 |
| Suggestion | optional `default-wallpaper` (see §6.7) |

`bg-app` and `bg-side` are used only by the desktop app (window and sidebar backgrounds).
Hue 0 is "neutral" and resolves to `text-2`; it is not stored.

A **resolved theme** is what both surfaces consume: a flat, versioned list of final colours plus the switches.
Resolution is done on the computer, never on the keyboard:
1. Derive, for each hue: a tinted fill (`hue` mixed 19 % into `surface`), a tinted edge (36 %), and an `on`
   colour for content placed on a solid block of that hue (the darker or lighter of two candidates, whichever
   has more contrast). Mixing is linear interpolation of 8-bit sRGB channel values, the same as CSS
   `color-mix(in srgb, ...)`, which is what the mockups used. A source may override any derived value.
   The `on` colour is per hue, not shared: a two-colour theme (the Asuka port) puts red and cream in the same
   hue set, and no single colour reads on both.
2. Snap every colour to RGB565 and expand back to 8-bit, so the desktop shows exactly what the panel shows.
3. Validate (§6.4). A theme that fails validation is not applied.

Resolved list: 12 neutrals + 2 accent + 3 status + 8 x 4 hue colours = **49 colours**, plus `scheme`,
`tile-style` and the radius values. Hard cap 64 colour tokens; versioned;
unknown keys are ignored by consumers. **[maintainer]**

### 6.2 Where themes live and how they travel **[maintainer]**

* Source of truth for built-in themes: `design/tokens/themes/*.json`.
* Keyboard: a profile section `theme.cbor` holding the resolved theme, under `/hosts/<host_id>/`, delivered by
  the profiles mechanism like `deck.cbor`. At most 8 KB. User-created themes ride along in the same section, up to eight. **[maintainer]**
* All five built-in themes are compiled into the firmware, Graphite as the default, so the on-keyboard theme
  picker works with no computer and no SD card. **[maintainer]** Graphite is the fallback for a missing SD card and
  any failure to load a theme.
* A built-in theme picked on the keyboard with no computer attached is remembered across restarts; a picked
  user theme is not, because its data lives in a computer's profile. **[orch; the owner was told and has not
  objected]**
* **Safe mode and the ambient clock use fixed built-in colours and never read a theme.**
* The pixel-shift margin revealed at the screen edges uses the theme's `bg`.
* Desktop: the resolved theme is applied as CSS variables at runtime. The app renders from the built-in
  default when the service is not running. The `prefers-color-scheme` behaviour is removed. **[owner: dark app]**
* Theme choice has the same "all computers / this computer" scope as power policy.
* The firmware's LVGL default theme is dark, so any widget not explicitly styled inherits dark defaults. A
  light theme therefore requires **every** component to be explicitly styled from tokens. Component specs must
  list every colour a component uses, with no "inherits default".

### 6.3 Colour by name, not by value

Quick Actions buttons, stat rows and sidebar items store a **hue index 0 to 8**, not a colour value. Switching
theme recolours everything the user already made. A button may still carry explicit `bg`/`fg` values, which
win when present (for user-supplied full-colour art). Library icons are stored as alpha-only shapes and tinted
on the keyboard, so icon files do not change when the theme does. **[maintainer]**

Default hue assignments: CPU blue, GPU purple, memory green, network orange (up) and teal (down),
temperature red. These are part of the Stats screen spec, not of the theme.

### 6.4 Validation rules for any theme **[design]**

Checked on resolved, RGB565-snapped values:
* `text` on `bg`, `surface`, `surface-2`: contrast at least 7:1. `muted` on the same: at least 4.5:1.
* Each hue on `surface` and on its own tinted fill: at least 3:1 (icons and bars are large shapes).
* `on-accent` on `accent`, and each hue's `on` colour on that hue: at least 4.5:1.
* `bg`, `surface`, `surface-2`, `raise` are four distinct values after snapping, each step differing by a
  minimum lightness amount, so surfaces do not collapse on the panel.
* `line` against `surface` and `bg`: visible (minimum lightness difference).
Because backlight dimming scales all luminance equally, the 15 % check is covered by the higher 7:1 text
requirement; reference screens are still rendered at simulated 15 % for a human look.

### 6.5 User-created themes (later, designed for now) **[owner: wanted eventually]**

Two levels in the app's theme editor:
* **Simple**: pick dark or light, a background tint, an accent and a hue palette preset. The app derives the
  12 neutrals from the tint as fixed lightness steps and resolves the rest.
* **Advanced**: edit any source colour; the editor shows validation failures inline and a live 480 x 480 preview.

Themes export and import as a single JSON file (the theme source). The derivation and resolution algorithm is
specified once, in the theme contract, with source-to-resolved fixture pairs, so the Python reference
implementation built here and the later service or UI implementation are tested against the same files.
v1 of this work delivers the algorithm, the reference implementation and the fixtures; the editor UI is
designed (screens and components) but built by a later lane.

### 6.6 Built-in themes

| Theme | Scheme | Character | Tile style |
|---|---|---|---|
| Graphite (default, always compiled into the firmware) **[owner]** | dark | cool near-black neutrals, amber accent, vivid hues | tinted |
| Midnight | dark | navy neutrals, blue accent | tinted |
| Ember | dark | warm brown-black neutrals, coral accent, softer hues | tinted |
| Slate | dark | neutral grey and silver, pale low-colour hues; round, solid bars, Alexandria | glyph |
| Paper | light | cool light neutrals, orange accent, deepened hues | glyph |

Starting values are the CSS custom properties in `design/explorations/directions.html` (rules `.d2` for
Graphite and `.d2.th-midnight`, `.d2.th-ember`, `.d2.th-paper`, and `.d2.th-vdark` for Slate); the rendered boards the owner saw are in
`design/explorations/png/`. Values are adjusted only where validation requires. That file is exploration
source, not a deliverable: the reference implementations in §12 replace it.

### 6.7 Wallpaper and artwork backgrounds **[owner: Home is a lock screen; the details are set here]**

The wallpaper is not part of a theme. The brief asks for user-added wallpapers, a rotation schedule and a
per-computer choice, so it is its own setting, stored beside the theme and scoped the same way. A theme may
name a `default-wallpaper`, used until the user picks one; exporting a theme does not export images.

Only Home shows an image, full-screen behind the clock and widgets (§11). Two kinds:
* **Wallpaper**: the user's picture, cropped to 480 x 480 and darkened by the computer.
* **Artwork**: while media plays, the album or cover art, blurred and darkened by the computer.

Rules
* The keyboard never blurs, scales or darkens. The computer delivers a finished 480 x 480 RGB565 image,
  dithered so soft gradients do not band, darkened enough that white text passes §6.4 against it. The
  computer checks this on the processed image, so legibility does not depend on the picture.
* Text and controls on an image use a fixed **on-image** token set from `core.json` (text, secondary text,
  hairline, panel fill, control fill), not theme colours, because the image decides the background. The
  theme still supplies the accent, the hues and the bar style.
* A widget panel on an image is one flat dark fill at fixed opacity with a 1 px light rim. Over an already
  blurred image this reads as glass and needs no blur. It is drawn when the widget appears; after that only
  small regions inside it change. (The implementer may instead have the computer paint the panels into the
  image; the look is the same.)
* With no image available (no wallpaper set, no artwork, no computer) Home uses the theme's `bg` and normal
  theme tokens, and widget panels use `surface` with a hairline.
* Images live in the content-addressed cache and are referenced by SHA-256. The wallpaper list and rotation
  interval travel in the same profile section as the theme, as separate keys, and the keyboard rotates
  locally. Artwork arrives with the media state.
* Changing the background repaints the whole screen once. It happens on track change or wallpaper rotation,
  never continuously.

### 6.8 Character switches **[owner delegated the choice; this list is set here]**

The owner asked to see the five vendor themes (Dark, Asuka, Reel to Reel, Pixel, Snow Monster) ported. A
vendor theme is a complete custom layout per page with baked images and its own fonts, which this theme model
does not carry by design. Of the five ports the owner liked only **Dark**, the grey one. **[owner]** It becomes
a built-in theme named **Slate**. What made that port look the way it did, beyond its palette:

| Switch | Values | Cost |
|---|---|---|
| `radius` | `sharp`, `soft` (default), `round` | none (already in the model) |
| `bar-style` | `segmented` (default), `solid` | one more draw path |
| `typeface` | `geist` (default), `alexandria` | about 100 KB of flash for the second family (two text sizes and the clock); OFL |

These three plus `tile-style` are the complete switch list for v1. Slate is `round`, `solid`, `alexandria`,
`glyph`. The numeral faces (LCD, stencil, dot, pixel), the dots bar and the bold outline that the other four
ports used are **not** adopted, since the owner did not want those themes; the schema keeps switches as named
enums so more values can be added later without a format change. Numerals stay in Geist Mono in every theme.
Vendor artwork and vendor fonts are not redistributed. Slate ships with its own palette and no vendor image.

## 7. Type

Families: **Geist** for words, **Geist Mono** for numerals, units and uppercase labels. Both OFL.

Keyboard (built-in bitmap fonts, 4 bits per pixel) **[design; budget from the maintainer]**

| Token | Face and size | Glyphs | Used for |
|---|---|---|---|
| `text-s` | Geist Medium 14 | Latin-1 | secondary text, toasts |
| `text-m` | Geist Medium 20 | Latin-1 | titles, names, messages |
| `mono-s` | Geist Mono Medium 14 | ASCII | uppercase labels, tile labels, units |
| `mono-m` | Geist Mono Medium 20 | ASCII | units beside large values, small values |
| `num-m` | Geist Mono Medium 28 | same subset as `num-l` | widget and small values |
| `num-l` | Geist Mono Medium 44 | digits and `. , : % / - + °` space | stat values |
| `clock-l` | Geist SemiBold 136 | digits and `:` | Home clock, no widgets |
| `clock-s` | Geist SemiBold 78 | digits and `:` | Home clock, with widgets |

Eight assets; with Alexandria for the `typeface` switch (two text sizes and two clock sizes) the twelve assets
measure about 160 KB for both typefaces, well under the 400 KB target and the 600 KB ceiling
(`design/foundations/type.md` carries the measured per-asset table, checked by the design tests). **[maintainer]**
The clock uses proportional figures and repaints its whole box each minute; every other numeral uses tabular
figures, and the firmware font build must enable the `tnum` feature for the numeric sets of the Geist and
Alexandria text faces where they show changing numbers. `typeface` chooses between these two compiled-in
families only; a theme cannot bring a font. 14 px is the floor for any text; anything read at a glance is 20 px
or larger. Uppercase labels use 1 px letter spacing. No other sizes may be used on the keyboard.
Theme font packs loaded from the SD card are a possible future extension and are out of scope. **[maintainer]**

Desktop: Geist and Geist Mono bundled with the app (not the system font, so macOS and Windows match).
Scale: 12 caption, 13.5 body, 16 emphasis, 25 page title; mono for values, key caps, ids and paths.

## 8. Icons

* One library for both surfaces and for the default Quick Actions icon pack: **Lucide** (ISC), 24 px grid,
  2 px stroke, round caps and joins. **[design]** The subset the design uses is vendored under `design/assets/icons`
  at a recorded version (with its licence, source and checksums); the hand-drawn mockup placeholders are gone, and
  the reference pages draw the real glyphs.
* Keyboard chrome icons (navigation, arrows, link state, about 40 glyphs) ship in the firmware as alpha-only
  bitmaps at 20 and 28 px.
* Quick Actions icons are rendered by the computer to alpha-only bitmaps at the size the grid needs
  (glyph side = 0.34 x cell side, rounded to even) and tinted on the keyboard by hue.
* User-supplied images stay full colour and are not tinted.
* The app icon and the menu-bar icon are designed as part of this work (§11).

## 9. Shape, spacing, elevation, motion

* **Spacing**: 4 px base; steps 4, 8, 12, 16, 20, 24, 32. Keyboard screen margin 16, tile gap 12.
* **Radius** (the `soft` set, default): keyboard tile 18, stat card 16, wallpaper frame 22, badge 6;
  desktop control 8, panel 12. `sharp` and `round` are two further fixed sets defined in tokens.
* **Elevation**: by luminance step and hairline only. Selection is a 3 px ring in `text`, 3 px outside the element.
* **Motion** (keyboard): pressed state is an instant colour change; page change is a cut, with only the page
  indicator moving; acknowledgement flash 300 ms; toast slides 16 px in 200 ms, ease-out. Every animation has
  a reduced variant that is an instant state change. Desktop: 120 ms for hover and press, 200 ms for panels.

## 10. Components

Each component gets one markdown spec: purpose, anatomy with exact px, every token it uses, every state,
behaviour, do and don't, and for keyboard components the repaint cost of each state change.

Keyboard
* Screen scaffold (header: mono label left, computer chip right)
* Stat row and stat card: label, sub-label, value with unit, segmented bar; states: live, absent ("—", empty
  track), stale (value in `muted`), no computer
* Segmented bar (24 segments, quantised fill)
* Tile (Quick Actions button): kinds push, toggle, folder; states idle, pressed, long-press, on, off,
  acknowledged ok, acknowledged failed, badge, progress, unavailable; both tile styles; grid sizes 1 to 6 per side
* Page indicator and navigation strip (§11)
* Chip (computer and link state), badge
* Clock (large and compact), full-screen image background
* Widget panel (large, strip), media widget, stats strip, the on-image token set
* Toast, confirmation, level HUD
* List row (plain, with value, with chevron, with control), plain button, pill button, switch, slider, value
* Theme card; full-page confirmation (never a pop-up over a dimmed screen: a full-screen scrim is too costly)
* Neutral (no computer), syncing, and error states
* Safe mode screen and ambient clock (fixed colours, no theme, no assets)

Plugin kit: the subset third-party screens may use, with defaults that look native: scaffold, stat row, tile,
list row, value, bar, chip, button.

Desktop
* App shell: sidebar (device card, sections, items with hue icons, service status), content area
* Page header with the scope control ("all computers" or "this computer")
* Panel, field (text, search, select), segmented control, switch, slider, button (primary, secondary, quiet,
  danger), tabs, key cap, status pill, tooltip, menu, dialog, toast
* List and table rows (files, plugins, logs), transfer row with progress
* Device preview (live 480 x 480), tile grid editor (drag states), icon picker, hue picker
* Theme card and theme editor
* Empty and error states: connecting, service not running, no keyboard, keyboard in safe mode

## 11. Screens and patterns to design

Keyboard screens, each shown at full and 15 % brightness, with absent data, with a repaint-budget note:
Home, Stats, Quick Actions (4 x 4, plus 3 x 3 and 6 x 6 to prove the grid), a folder page, no computer,
syncing, a toast, safe mode, ambient, and the settings pages below.

Settings on the keyboard **[owner approved this set on the mockup]**: the
last page of the pager. It holds only what is worth changing without the computer: brightness, sleep now,
keep awake for one hour, theme (from the themes already stored on the keyboard), and About (firmware,
keyboard id, storage, connected computer, clear ghosting, restart, restart in safe mode). Everything else
stays in the desktop app. A change made on the keyboard must reach the computer so the two do not disagree.

Desktop pages: Overview, Appearance (themes and wallpapers, including the theme editor), Stats, Quick Actions
editor, Plugins, Display & Sleep, Files, Computers, Device; plus the service-down and no-keyboard states.

Sidebar structure **[call; the owner asked for a left sidebar and named plugins, stats and quick actions]**
* Overview
* Screen: Appearance, Stats, Quick Actions, Plugins
* Keyboard: Display & Sleep, Files, Computers, Device

Patterns (one document each): navigation on the keyboard; the scope control; absent and stale data; trust
around actions (what a button will run, what did run); the plugin kit; wording and tone.

Layout rules already fixed by the approved mockups
* Home is a lock screen **[owner]**. With no widget: clock centred (136 px), date under it, computer chip at
  the top centre, page indicator at the bottom, over the wallpaper. When at least one widget is present the
  clock moves to the top and shrinks (78 px), with the date and computer on one line under it, and the area
  from y = 132 down belongs to widgets: 448 px wide, stacked, 12 px apart. Sizes: large (220 px high) and
  strip (84 px high); one large plus one strip fit, or three strips.
* Media widget (large) **[owner]**: cover art 84 px, title, artist, source; elapsed time, progress bar in the
  theme's bar style, total time (the bar and times are omitted when the player gives no position); previous,
  play or pause, next, each at least 84 x 56 px, play or pause in the accent colour. While it shows, the
  Home background is the artwork (§6.7).
* Media must degrade cleanly, because system-wide now-playing is unproven on macOS **[maintainer]**: without
  artwork the widget shows a placeholder and Home keeps its wallpaper; without a position the progress row
  is omitted; if only transport works the widget is title-less controls; if media is unavailable the widget
  never appears. Home is complete with no widget at all.
* Widget panels never animate their opacity and are not redrawn each second; progress and time repaint only
  their own boxes. Where the layout is known in advance the computer may paint the panel into the image. **[maintainer]**
* Stats strip (strip): three small values. Further widgets (timer, next event, a row of quick actions) use
  the same two sizes; which ones exist is a product decision outside this spec.
* The earlier framed-wallpaper Home in `explorations/png/g-board-*.png` is superseded by `lock.png`.
* Stats: header row, then four rows of 102 px (CPU, GPU active, memory, network), as in the mockup.
* Quick Actions: the grid owns the whole 448 x 448 area inside the margins. No header and no reserved
  navigation height; the page indicator overlays the bottom edge and hides. Gap 12 px up to 4 per side and
  8 px above that, so a 6 x 6 grid has 68 px cells, above the 56 px floor.

Navigation on the keyboard **[call, to be confirmed on mockups]**: swipe between screens; a slim page
indicator at the bottom that expands on touch into a strip of one icon per screen (56 px targets, up to 8)
and hides again after 10 s.

Naming **[design]**: the user-facing name of the Deck is "Quick Actions" (the owner's own words: "quick action
buttons"). Code and contracts keep `deck`.

Also designed here: an app icon, a menu-bar icon, and a starter set of wallpapers generated for the 480 x 480 frame.

## 12. The folder

```
design/
  README.md            start here: principles, how to use the system, map of the folder
  SPEC.md              this document
  tokens/
    core.json          spacing, radius sets, type scale, sizes, motion
    themes/*.json      theme sources: graphite, slate, midnight, ember, paper
    schema/            JSON Schemas for a theme source and a resolved theme
  foundations/         colour, themes, type, icons, layout, motion, states, wording
  components/keyboard/ one markdown spec per component
  components/desktop/  one markdown spec per component
  patterns/            navigation, scope, absent data, trust, plugin kit
  screens/keyboard/    one markdown spec per screen, with repaint budget
  screens/desktop/     one markdown spec per page
  reference/           HTML reference implementations driven by the generated tokens, a render script,
                       and png/ (480 x 480 keyboard screens, desktop pages; a modest count)
  explorations/        the direction mockups the owner chose from (source and boards); history, not spec
  assets/              fonts/ (Geist, Geist Mono, OFL text), icons/ (UI subset as SVG, licence),
                       wallpapers/, app-icon/
docs/contracts/theme/  README.md (scope, lanes, ownership, acceptance, theme.cbor layout, icon file header,
                       resolution algorithm), ipc.md (theme.get / theme.set / theme.list, topic `theme`),
                       fixtures/ (source and resolved themes as JSON)
tools/gen_tokens.py    deterministic, offline; `--check` fails when outputs are stale
tools/test.d/21-design-tokens.sh
```

Generator outputs (new files, committed): `firmware/components/ui/include/ui_tokens.h` (token ids, core
metrics, the default theme as constants), `host/ui/src/styles/tokens.css` (core tokens and the built-in themes
as CSS variables), `docs/contracts/theme/fixtures/resolved_*.json`. Rust constants only if the service lane
asks for them. Nothing existing includes these files until a lane adopts them.

## 13. Changes handed to the maintainer (not made here)

1. Deck contract: optional `"hue": 0-8` on `Button` and in `STATE_SET`; `bg`/`fg` remain as overrides.
2. Icon file format: final header with fmt 2 = alpha-only, defined in the theme contract.
3. Firmware: a theme seam replacing the compile-time `UI_C_*` macros; every component explicitly styled.
4. Firmware fonts: replace Montserrat with the six assets in §7.
5. Desktop: `global.css` moves to the generated tokens and runtime CSS variables; bundle Geist.
6. Desktop navigation: the sidebar structure and names in §11.
7. Profiles: a `theme` section registered with the profile feature.
8. On-keyboard settings: a way for the keyboard to report a setting the user changed there (brightness,
   theme, keep awake) back to the service, which today only pushes settings down.
9. Firmware fonts: Alexandria at the two text sizes and the two clock sizes, for the `typeface` switch.
10. Media: now-playing state (title, artist, source, position, duration, playing), transport commands
    (previous, play or pause, next) and artwork delivery do not exist in any contract. The brief listed media
    as not planned; the owner now wants it as a Home widget.
11. Home widgets: a way for the computer (and later plugins) to place widgets on Home.
12. Image processing on the computer: crop, darken, blur (artwork only), dither, and the contrast check.

## 14. Decisions and open questions

Settled with the owner
* Graphite is the default theme, always compiled into the firmware, with tile colour as its tile style.
* The desktop app wears the keyboard's theme.
* The choice of character switches is delegated to this spec (§6.8); Slate is a built-in theme.
* The on-keyboard settings set (§11).
* Home is a lock screen with widgets and a media widget over blurred artwork (§6.7, §11).

Still open (none blocks starting; each changes a token value or one screen, not the structure)
1. Physical size of the visible screen, and what the bezel covers. Until measured, sizes are provisional.
2. Languages beyond English. This spec assumes Latin-1 for words.
3. Which Home widgets exist beyond media and the stats strip.
4. Wallpaper as its own setting rather than part of a theme (§6.7) is this spec's choice and not yet confirmed by the owner.

## 15. How it gets built, and how we know it is done

Order: (1) tokens, resolver, generator and its check script; (2) theme contract draft with fixtures;
(3) foundations; (4) keyboard components and screens with reference renders; (5) desktop components and
pages with reference renders; (6) assets; (7) the amendment list for the maintainer.

Review points with the owner, each as images: after step 4 (keyboard), after step 5 (desktop), and at the end.
These are hard gates: desktop work does not start until the keyboard review is approved, because desktop
components mirror keyboard ones. The design work that produced this spec carries the images to the owner and
the feedback back; expect one revision round per gate.

Done means:
* `tools/gen_tokens.py --check` passes and all five built-in themes pass validation.
* Every component in §10 and screen in §11 has a spec, and every colour, size and radius in those specs is a
  token name that exists in `design/tokens/`.
* Reference PNGs exist for every keyboard screen at full and 15 % brightness in the default theme, and for
  Home, Stats and Quick Actions in all five themes.
* The theme contract has been reviewed by the maintainer.
* The owner has approved the keyboard and desktop review images.

Left to the builder: exact wording of component documents, file names within the folders above, how the
reference HTML is structured, the neutral-derivation lightness steps for user themes (must satisfy §6.4),
and the wallpaper artwork.

## 16. Approved after this spec

Designs the owner approved from review images after this spec was written. Where one of these disagrees with an
earlier section, the newer spec named here wins.

| What | Approved | Where it is specified |
|---|---|---|
| Start-up screen (the Gauge ring with real stage progress) | by the owner | `screens/keyboard/boot.md`, `components/keyboard/boot-ring.md` |
| Keyboard changes for the wave-3 contracts (Home forms, Stats, Quick Actions, Settings, safe mode) | by the owner, 2026-11-14 | `screens/keyboard/`, `components/keyboard/` |
| Desktop changes for the wave-3 contracts (Appearance: Home screen, Media, Add image; Quick Actions: imported state and activity log; choosing between two keyboards; the fixed page header) | by the owner, 2026-11-14 | `screens/desktop/`, `components/desktop/` |
| Sound controls: the speaker button and microphone mark on Home, the controls panel, the level bar, and the desktop Sound panel | by the owner, 2026-11-14 | `components/keyboard/sound-entry.md`, `sound-panel.md`, `level-bar.md`; `screens/desktop/appearance.md` |
| Media buttons the player cannot honour are drawn disabled, play or pause included | by the owner, 2026-11-14 | `components/keyboard/media-widget.md` |
| Enter flash mode on About with its confirmation, the flash mode screen, and About's Build and Built rows with the six facts as compact detail rows | by the owner, 2026-11-14 | `screens/keyboard/settings.md`, `screens/keyboard/system.md`, `components/keyboard/flash-mode-screen.md`, `components/keyboard/list-row.md` |
| Keyboard, for m80fw 0.2.0 and the clock contract: the safe-mode screen's USB line with ">99" for a long off time and the home-hold title; the hold cue on Home; "RESTARTING IN FLASH MODE"; "plug in, then hold" as the way into safe mode; the Keyboard page in Settings with About under it; the Screen off choices; time not set on Home and on the ambient clock | by the owner, 2026-11-15 (see the note below) | `components/keyboard/safe-mode-screen.md`, `hold-cue.md`, `clock.md`, `ambient-clock.md`, `list-row.md`; `screens/keyboard/settings.md`, `home.md`, `boot.md`, `system.md` |
| Desktop, for the same contracts: the Clock row marked "This keyboard"; the "Without a computer" panel on Display and sleep; the Device page's Clock fact and Safe mode caption; the reworded connection messages (lifecycle L-D9) and the banner for a finger held on Home | by the owner, 2026-11-15 (see the note below) | `screens/desktop/appearance.md`, `display-sleep.md`, `device.md`; `components/desktop/banner.md`, `status-pill.md`; `patterns/scope.md` |
| The app manages its service (lifecycle L-D1 to L-D8): the sidebar service row, one service body per state with its Start at login line, the What happened dialog, the Service panel, problem banners and notices, Recent rows for problems | covered by the same answer, which approved merging the design branch as a whole; not named by the owner (see the note below) | `screens/desktop/states.md`, `overview.md`, `device.md`; `components/desktop/sidebar.md`, `banner.md`, `dialog.md`, `empty-state.md`, `app-shell.md` |
| Toast reasons on the keyboard and how a long label gives way to them | wording only, no review image; merged under the same answer | `foundations/wording.md`, `components/keyboard/toast.md` |
| Quick Actions toolbar: the Page options button (`cog`) after the add tab, and the page tabs at 12 px padding so it leaves room for the Grid select | by the owner, 2026-11-15, for the Quick Actions toolbar board | `components/desktop/tabs.md`, `screens/desktop/quick-actions.md` |
| Firmware update from the app: the Flow dialog from the review to Done with its progress and no Cancel while writing, the two drawings for unplugging and plugging in, the problem states, the Device page's Keyboard panel head (the offer, "Update…", "More") and its form after an interrupted write | by the owner, 2026-11-18, in the design, from four review images (the update, the problem cases, Device with the offer, Device after an interrupted write) | `screens/desktop/firmware-update.md`, `components/desktop/progress-bar.md`, `dialog.md`; `screens/desktop/device.md`; `assets/illustrations/` |

**The approval of 2026-11-15.** The design boards that were still held were approved as a whole on 2026-11-15, and the
design branch was merged on that basis. The approval named the branch, not each board. The service designs were in the
branch and their review images had been sent earlier, but they were not listed individually in the approval, so the
lifecycle rows above record that they are covered by the approval of the branch as a whole.
