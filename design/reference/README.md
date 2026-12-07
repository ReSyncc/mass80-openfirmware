# Reference screens

HTML reference implementations of the keyboard screens and the desktop app pages, driven only by the generated
tokens (`host/ui/src/styles/tokens.css`), and the script that renders them to PNG. The keyboard pages are the pixel
design the firmware reproduces in LVGL; the desktop pages are the design the React app reproduces; the PNGs are what
the owner reviews.

```
keyboard/index.html   entry page: one screen, or a review board
keyboard/kb.css       all component CSS; the exact px the component and screen specs quote
keyboard/screens.js   one function per screen, sample data, the theme switch table, the board lists
keyboard/icons.js     superseded placeholder glyphs, unused (the pages load design/assets/icons/lucide-icons.js)
keyboard/board.css    the neutral page around a review board (not part of the keyboard)
desktop/index.html    entry page: one desktop window, or a review board
desktop/desktop.css   the app shell and every desktop component; the exact px the desktop specs quote
desktop/pages.js      one function per page, the shared shell, sample data, the page list and render policy
desktop/board.css     the neutral page around a desktop review board (not part of the app)
render.py             headless Chrome renderer
png/keyboard/<theme>/<screen>.png, <screen>-dim.png
png/desktop/<theme>/<page>.png
png/review/keyboard-<theme>-<board>.png (2x boards for the owner; not committed)
png/review/desktop-<theme>-<page>.png   (2x boards for the owner; not committed)
```

## Open a screen

Open `keyboard/index.html` in Chrome from the file system with a query string:

* `index.html?screen=deck&theme=graphite`: one 480 x 480 screen at the top left, no margin, page background
  equal to the screen background.
* `index.html?board=home&theme=slate`: a review board, four (or six) screens with captions.
* `index.html?manifest=1`: the screen, board and theme lists as JSON.
* An unknown id shows the lists.

Screens: `home-idle`, `home-media`, `home-two`, `home-noart`, `home-media-noart`, `home-transport`,
`home-media-limited` (previous and next disabled), `home-media-disabled` (all three disabled), `home-none`,
`home-time-unknown` and `home-time-unknown-image` (the time not set: "--:--"), `home-hold-cue` and
`home-hold-cue-widgets` (the home hold's cue, 4 and 7 of 8 lit), `home-sound-idle` and `home-sound-widgets` (the
sound entry point), `sound-panel`, `sound-panel-muted`, `sound-panel-rows`, `sound-panel-fixed` (the sound panel
open), `level-bar` (over Stats), `syncing`, `stats`, `stats-absent`, `stats-more` (CPU TEMP, GPU MEMORY, GPU TEMP,
MEMORY), `deck`, `deck-3x3`, `deck-6x6`, `deck-folder`, `deck-away` (no computer, this computer's layout: buttons
Unavailable), `deck-none` (no layout, no computer), `deck-empty` (computer attached, no Quick Actions), `toast-ok`,
`toast-error`, `toast-info`, `nav-strip`, `settings`, `settings-theme`, `settings-theme-more`, `settings-keyboard`,
`settings-keyboard-unset` (nothing set, no computer), `settings-screen-off`, `settings-screen-off-custom` (a value a
computer set: none checked), `settings-about`, `restart`, `flash-confirm`, `flash-mode`, `flash-mode-plain`,
`safe-mode`, `safe-mode-panel`, `safe-mode-home-hold`, `ambient`, `ambient-2`, `ambient-unknown`, `boot-start`,
`boot-progress`, `boot-slow`, `boot-done`, `boot-long`, `boot-restart`, `boot-restart-flash`.

Boards: `home`, `home-states` (2 x 3, with the two disabled-button screens), `stats-deck`, `grids-overlays`,
`settings`, `system` (2 x 3: the three safe-mode screens, flash mode and two others), `flash`, `clock` (the Keyboard
settings), `clock-unknown` (the time not set), `safe-hold` (the home hold's cue, its safe-mode screen, the restart
into flash mode), `boot` (2 x 3, the six start-up screens), `boot-themes` (start-up in Slate and Paper; a board
item may name its own theme), `wave3` (2 x 3, Graphite only: `deck-away`, `toast-info`, `deck-empty`, `stats-more`,
`home-media-limited`, and `deck` for comparison), `sound` (2 x 4, Graphite with a Paper last cell: the seven sound
screens and `sound-panel-rows` in Paper). The Stats and Quick Actions screens beyond the `stats-deck` board are
`stats-more`, `deck-away`, `deck-empty` and `toast-info`.

Themes: `graphite` (default), `slate`, `midnight`, `ember`, `paper`. The screen root carries `data-theme` and the
four switches, `data-tile`, `data-radius`, `data-bar`, `data-typeface`, from the `THEMES` table in `screens.js`,
which mirrors `design/tokens/themes/<id>.json`. Safe mode and the ambient clock use only the fixed colours and
ignore the theme.

## Open a desktop page

Open `desktop/index.html` in Chrome from the file system:

* `index.html?page=quick-actions&theme=graphite`: one 1200 x 760 window at the top left, no margin, page background
  equal to `bg-app`.
* `index.html?page=files-delete&theme=paper&board=1`: the review board, the window with 32 px of dark margin and a
  caption line.
* `index.html?manifest=1`: the page and theme lists and the render policy as JSON.
* An unknown id shows the lists.

Pages: `overview`, `appearance`, `appearance-home` (Appearance scrolled to the Home screen and Media panels, the
Preview in place), `appearance-sound` (scrolled to the end: Media and Sound), `appearance-add` (the Add image menu:
a picture or a starter), `theme-editor`, `stats`, `quick-actions`, `quick-actions-log`, `quick-actions-imported` (a
button from an imported profile, and the "Sending to the keyboard…" caption), `plugins`, `plugins-empty`,
`display-sleep`, `display-sleep-scope`, `display-sleep-unlinked` (scrolled to the end: Without a computer, the
keyboard's own timer), `files`, `files-delete`, `computers`, `device`, `device-service-notes`
(the Service panel with the Start at login and update notes), `device-fw-update` (the Keyboard panel head offers
m80fw 0.3.0: "Update…" and "More"), `device-fw-recovery` (an update interrupted while writing: the `fw.recovery`
banner, the keyboard not connected, "Write it again" in the Keyboard panel head), the firmware update flow over
Device: `fw-review` (the bundled image, by command), `fw-review-older` (an older file, by the catch, with both caution
notes), `fw-writing` (43%, the progress line and bar), `fw-unplug` and `fw-plug-in` (the catch and its two pictures,
`design/assets/illustrations/`), `fw-lost-race`, `fw-interrupted` (with "Copy details"), `fw-unconfirmed`,
`fw-done`, `overview-notices` (problem banners and the first-run
notice), `overview-incident` (the service quit and was restarted), `state-service-starting`,
`state-service-stopped`, `state-service-failed` (a configuration mistake, with the service's message),
`state-service-details` (the "What happened" dialog), `state-service-crashed`, `state-service-wrong-version`,
`state-port-busy` (another program holds the keyboard's port), `state-no-keyboard`, `state-two-keyboards` (no
keyboard linked, two on USB, the port list with "Use this one"), `state-safe-mode`.

A page entry in `PAGES` may name `scroll` (a selector): the body is then scrolled so that element's top sits at the
body's top edge, as on `appearance-home`, `appearance-sound` and `state-two-keyboards`. The Appearance preview's
Home is `desktop-home-appearance`, a screen `pages.js` composes from the keyboard reference's own parts (media, one
strip, the speaker) and adds to its screen table in the desktop page only.

The root element carries `data-theme` and the four switches exactly as the keyboard screens do, so every theme and
switch works on the desktop too. Keyboard screens inside the app (device previews, theme cards) are not redrawn:
`pages.js` calls the keyboard reference (`keyboard/screens.js`) and renders the screen in a shadow root with
`keyboard/kb.css`, scaled from 480 px with a CSS transform, so the two stylesheets never meet. The sample user theme
"Tide" is Midnight's tokens with Teal as the accent, set as token overrides on the preview root (the same way the app
applies a resolved theme: inline `--m80-*` properties).

## Render

```
.venv/bin/python design/reference/render.py --all
.venv/bin/python design/reference/render.py --screen deck --theme slate      # repeat --screen / --theme
.venv/bin/python design/reference/render.py --board settings --theme paper
.venv/bin/python design/reference/render.py --desktop                        # every desktop page + review boards
.venv/bin/python design/reference/render.py --desktop --page stats --theme paper --no-review
```

* Screens are rendered at true 480 x 480 and quantised to RGB565 with a 4 x 4 ordered dither (a colour already on
  an RGB565 level, which every token colour is, stays flat). `-dim` is the same image at 15 % backlight:
  linear light (gamma 2.2) times 0.15.
* Boards are rendered at device scale 2, not quantised, cropped to their content, and written to `png/review/`,
  which git ignores: they are for the owner, not the record. The committed keyboard renders are the 480 x 480
  screens and their `-dim` versions.
* `--all` renders every screen and board in Graphite, and the `home`, `stats-deck` and `settings` boards, their
  screens and `RENDER.allThemesScreens` (`home-media-noart`) in the other four themes, plus
  `RENDER.themeScreens` per theme (`boot-progress`, `boot-done`, `sound-panel` and `sound-panel-rows` in Slate and
  Paper; `deck-away`, `stats-more` and `home-media-disabled` in Paper, to prove the light theme). The lists come from
  `screens.js`, so a new screen needs no change here. Keyboard rendering needs no network. Use `-j 2` on a busy
  machine.
* `--desktop` renders every desktop page in Graphite and `overview`, `appearance`, `appearance-home`,
  `appearance-sound` and `quick-actions` in Slate and Paper (the policy is `RENDER_POLICY` in `pages.js`): `png/desktop/<theme>/<page>.png` at device scale 1, exactly
  1200 x 760, not quantised, and the 2x review boards in `png/review/` (`--no-review` skips them). `--page` and
  `--theme` pick exact pages and themes: `render.py --desktop --page files --theme paper`.
* Chrome comes from `$CHROME`, else the default macOS location. Without Chrome the script exits 77.
* After editing `kb.css`, run `.venv/bin/python tools/gen_tokens.py --lint`: every `var(--m80-*)` must exist and
  every keyboard font size must be on the type scale.

## Fonts, icons and stand-ins

* **Fonts** (keyboard and desktop): the vendored variable files in `design/assets/fonts/`, declared with
  `@font-face` in `kb.css` and `desktop/desktop.css` (`font-weight: 100 900`). Every numeral uses tabular figures,
  except the keyboard clocks, which use proportional figures. Nothing is fetched from the network.
* **Icons** (keyboard and desktop): the real Lucide glyphs from `design/assets/icons/lucide-icons.js`, generated from
  `design/assets/icons/map.json`; both reference pages load it, and the specs name glyphs by their reference names in
  that map. `keyboard/icons.js` is superseded and unused.
* **macOS traffic lights** are drawn by the OS in the app; the desktop reference stands them in with the fixed
  on-image hues.
* **Wallpaper and cover art** are generated SVG stand-ins. The wallpaper is darkened and the artwork blurred
  and darkened with CSS filters here, standing in for the finished image the computer delivers; the keyboard
  never blurs or darkens anything. Their colours are picture content, not tokens.

## Rules the CSS follows

Flat fills only. The only blur, filter or opacity are the image stand-ins above and the on-image set
(`--m80-image-*`) for panels and controls over an image. In `kb.css`, `box-shadow` appears only as an inset 1 px
(safe mode: 2 px) line drawn inside a box, i.e. a border that does not move the content. In `desktop/desktop.css`, hairlines
are real borders and `box-shadow` is used for exactly one thing, the float shadow of menus, tooltips, toasts and
dialogs; the dialog scrim is the only translucent fill. Literals with no token are marked `MISSING TOKEN` in both
files. After editing either, run `.venv/bin/python tools/gen_tokens.py --lint`.
