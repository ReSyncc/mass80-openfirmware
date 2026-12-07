# App icon and menu-bar icon

**The MASS80 Manager icon is B, Gauge** (the owner's decision, 2026-11-13): the segmented bar bent around the
square screen, nine of twelve segments lit in amber on a near-black plate. The finished files are in `final/`.
A and C stay here as recorded alternates.

`icons-sheet.png` shows the final icon at every size on dark and light (the small sizes also enlarged), the tray
glyph on Windows taskbars and the macOS menu bar, and below that the three concepts as they were proposed.

## final/

| File | For |
|---|---|
| `app-icon.svg` | The macOS source: a full-bleed 1024 x 1024 square, byte-for-byte `icon-b.svg`. macOS applies its own rounded-rectangle mask; everything that matters sits inside the central 80 %. |
| `app-icon-full-1024.png`, `app-icon-full-512.png` | Full-bleed renders of it, no corners, for the macOS icon set (Icon Composer, or `icon.icns` at 512 and 512@2x). |
| `app-icon-rounded.svg` | The same artwork with the plate's corners drawn in (radius 22.5 % of the side, transparent outside), for Windows, Linux and the web. |
| `app-icon-rounded-16.svg`, `-24`, `-32`, `-48`, `-64` | The icon drawn for small pixel grids (see below): the sources of the five smallest PNGs. |
| `app-icon-rounded-16.png` ... `-1024.png` | The rounded icon at 16, 24, 32, 48, 64, 128, 256, 512 and 1024 px. A Windows `.ico` takes 16, 24, 32, 48, 64 and 256; 128, 512 and 1024 serve Linux, the web and store listings. |
| `menubar.svg` | The menu-bar glyph, byte-for-byte `menubar-b.svg`: pure black on transparent, a 22 x 22 canvas with the glyph in the central 16 x 16, on whole pixels. Six segments are filled (lit), two outlined (unlit). |
| `menubar-22.png`, `menubar-44.png` | macOS menu bar at 1x and 2x. Load both as one template image so the system tints it for light and dark menu bars and for the highlighted state. |
| `menubar-16.png`, `-24`, `-32` | Windows tray at 100, 150 and 200 %, black, for a light taskbar. The glyph fills the canvas (no 22 px padding) and is redrawn for each size so segments and outlines stay on whole pixels. |
| `menubar-white-16.png`, `-24`, `-32` | The same in white, for a dark taskbar. Windows does not tint tray icons, so the app picks black or white from the taskbar theme. |

**Small sizes.** Scaled down from 1024, the 28-unit gaps between segments blur at 64 px and below, and at 16 and 24
px the segments run together into one ring. So 16, 24, 32, 48 and 64 are drawn again for their own pixel grid:
whole-pixel segments and gaps, square segment corners up to 32 px. At 16 and 24 the ring has three segments a
side (eight, six lit) in place of four (twelve, nine lit), so each segment is 3 to 6 px with a clean 1 px gap.
From 128 px up the PNGs are the large artwork, scaled.

**The app's icons have been replaced.** `host/ui/src-tauri/icons/` holds the chosen Gauge icon: its `32x32.png`,
`64x64.png`, `128x128.png`, `128x128@2x.png` and `icon.png` are byte-identical to `final/app-icon-rounded-32.png`,
`-64`, `-128`, `-256` and `-512`, and `source.png` to `final/app-icon-full-1024.png` (compared by SHA-256). The
`icon.icns`, `icon.ico` and the Windows Store logos were not compared with the files here.
The app has no tray icon yet; when it gets one, it uses the `menubar-*`
files above.

## The three concepts

| Concept | Idea |
|---|---|
| A, Tiles | Four Quick Actions tiles, one switched on: the solid amber block a toggle shows when it is on. Reads best at 16 px. Kept as an alternate. |
| B, Gauge | The segmented bar bent around the square screen, nine of twelve segments lit: a square instrument. **Chosen.** |
| C, Keycap | An amber keycap seen from above, its top face set high on the skirt, with one highlight edge. Kept as an alternate. |

Why B: it is built from the system's own signature (the segmented bar) and the product's defining part (the square
screen), so it belongs to this app and no other. A is a common icon shape; C says "a key", not this keyboard.

Files per concept (x = a, b, c), as proposed:

| File | What it is |
|---|---|
| `icon-x.svg` | A full-bleed 1024 x 1024 square, content inside the central 80 % (x and y 102 to 922). |
| `icon-x-1024.png`, `-128`, `-64`, `-32`, `-16` | Renders with rounded corners drawn in, all scaled from the 1024 artwork. |
| `menubar-x.svg` | Menu-bar glyph: pure black on transparent, 22 x 22, glyph in the central 16 x 16 on whole pixels; "on" parts filled, "off" parts outlined with a 1 px line. |
| `menubar-x-22.png`, `menubar-x-44.png` | The glyph at 1x and 2x. |

## Regenerating

Everything here, `final/` included, is written by `design/tools/artwork.py`; rendering needs headless Chrome.

    .venv/bin/python design/tools/artwork.py --only icons
