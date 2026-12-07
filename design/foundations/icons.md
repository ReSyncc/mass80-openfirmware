# Icons

## Library

One library for both surfaces and for the default Quick Actions icon pack: **Lucide** (ISC licence), version
1.72.0, vendored under `assets/icons/`: only the icons the design uses, with the licence (and its Feather-derived
MIT notice) in `assets/icons/lucide/LICENSE`, and source, version and SHA-256 in `assets/icons/README.md`. The full
Quick Actions pack is taken from the same version.

* 24 px design grid, 2 px stroke, round caps and joins.
* No SF Symbols or other Apple-licensed assets.
* `assets/icons/map.json` maps every glyph name the reference pages use to its Lucide icon (tables below), and
  `assets/icons/lucide-icons.js`, generated from it, holds the real glyphs in the shape of
  `reference/keyboard/icons.js`. Shapes for code come from the Lucide SVGs only, never from the hand-drawn glyphs the
  reference pages were first drawn with.

## Sizes on the keyboard

| Size | Used for | Source |
|---|---|---|
| 20 px | Inline: header back arrow, chevrons, toast glyph, settings-row icon tiles, theme-card check | Chrome set, alpha-only bitmaps in the firmware |
| 28 px | Navigation strip, media transport (filled variant), network arrows on Stats, hero glyph of the empty state and the confirmation page, cover placeholder | Chrome set, alpha-only bitmaps in the firmware |
| 0.34 x cell side, rounded to even | Quick Actions tile glyph: 36 px at 4 x 4, 48 at 3 x 3, 24 at 6 x 6 | Rendered by the computer to an alpha-only bitmap at the needed size |

Sizes outside this list do not exist on the keyboard.

## Chrome set

The chrome icon list is the list in `reference/keyboard/icons.js`; each name maps to the Lucide icon in the second
column. Names marked QA appear in the reference only as Quick Actions sample icons; they ship in the chrome set
too, so the keyboard can show them before the computer renders a pack.

| Name | Lucide | Used for |
|---|---|---|
| `home` | house | strip: Home |
| `chart` | activity | strip: Stats |
| `grid` | layout-grid | strip: Quick Actions |
| `plug` | plug | strip: plugin pages |
| `cog` | settings | strip: Settings |
| `back` | arrow-left | header back control, Back tile |
| `chevr` | chevron-right | rows that open a sub-page |
| `check` | check | finished toast, acknowledged ok, theme-card check |
| `x` | x | failed toast, acknowledged failed |
| `alert` | circle-alert | alerts (the information toast now uses `about`) |
| `arrup`, `arrdn` | arrow-up, arrow-down | network up and down on Stats |
| `prev`, `play`, `pause`, `next` | skip-back, play, pause, skip-forward | media transport; the filled variant fills the closed shapes (the bar of skip-back and skip-forward stays a stroke) |
| `note` | music | cover placeholder |
| `monitor`, `grid` | monitor, layout-grid | empty state hero (no computer; no Quick Actions yet) |
| `restart` | rotate-ccw | Restart row, restart confirmation, the desktop Restart button |
| `power` | power | anything that really means power (Restart controls use `restart`) |
| `sun`, `moon`, `awake`, `theme`, `about`, `ghosting` | sun, moon, coffee, palette, info, eraser | settings rows: Brightness, Sleep now, Keep awake, Theme, About, Clear ghosting (`awake` and `ghosting` also on the desktop controls) |
| `download` | download | Enter flash mode row and its confirmation (20 and 28 px); also the desktop's import and download |
| `refresh` | refresh-cw | refresh and sync |
| `eye`, `image`, `chip` | eye, image, cpu | kept in the chrome set for their other uses in the reference; no longer the Keep awake, Theme and About icons |
| `volu` | volume-2 | the sound entry point and unmuted output |
| `volx` | volume-x | output muted |
| `mic` | mic | microphone, live or in use |
| `micoff` | mic-off | muted microphone |
| `folder`, `video`, `shot`, `lock`, `vold`, `term`, `globe`, `code`, `mail`, `bulb`, `up` | folder, video, focus, lock, volume-1, square-terminal, globe, code, mail, lightbulb, arrow-up-from-line | QA |
| `deploy` | rocket | QA: the sample Deploy button |

## Desktop glyphs

The app uses the chrome names above plus these (`reference/desktop/pages.js`), at 14, 16, 20, 24 and 28 px.

| Name | Lucide | Used for |
|---|---|---|
| `kbd` | keyboard | device card, keyboard events, plugin "keyboard part" |
| `chev`, `chevl` | chevron-down, chevron-left | select and menu openers; page back control |
| `plus`, `minus` | plus, minus | stepper, Add button |
| `search` | search | icon search field |
| `shield` | shield | privacy note on an action |
| `playo` | play | Test, Start the service (outlined) |
| `upload`, `download` | upload, download | export, upload files; import, download |
| `fplus`, `dir` | folder-plus, folder | New folder, Install from folder; folder rows |
| `trash` | trash-2 | Delete |
| `grip` | grip-vertical | reorder handle |
| `about`, `warn` | info, triangle-alert | notes; warnings and the safe-mode banner |
| `info` | info | the same-version note in the firmware update's review (the same Lucide icon as `about`) |
| `refused` | ban | a refused run in the activity log |
| `file`, `fimg` | file-text, file-image | file rows, Open logs; picture rows |
| `usb` | usb | no keyboard found, Check USB ports |
| `ext` | external-link | link that leaves the app |
| `sd` | hard-drive | SD card breadcrumb |
| `pencil` | pencil | editable name field |
| `dash` | minus | a check that did not run |
| `book` | book | firmware restore guide |
| `clock`, `cloud`, `cal`, `timer` | clock, cloud, calendar, timer | sample plugin icons |

Matches to note: Lucide 1.72.0 has no SD or memory-card icon (memory-stick is a RAM module, card-sim reads as a
SIM card), so `sd` uses hard-drive, generic storage; it is the weakest match in the set. Lucide has no screenshot
icon; `shot` uses focus (frame corners round a lens), the shape the placeholder already had. `usb` is Lucide's USB
trident symbol, not the connector plug the placeholder drew; the meaning is the same.

## Alpha-only bitmaps, tinted at draw time

Library icons are stored as an alpha mask with no colour. The keyboard tints them at draw time: `hue` on a
`hue.fill` or `color.surface` tile, `hue.on` on a solid hue block, `color.hue-neutral` for hue 0, and the token
each component spec names for chrome (`color.text-2` for inactive strip glyphs and the back arrow,
`color.accent` for the current strip glyph, `color.muted` for chevrons). The icon files do not change when the
theme does.

## Quick Actions icon sizing rule

Glyph side = 0.34 x cell side, rounded to the nearest even number. Cell side comes from the grid formula in
`layout.md`.

| Grid per side | Cell px | Glyph px | Label |
|---|---|---|---|
| 1 | 448 | 152 | yes |
| 2 | 218 | 74 | yes |
| 3 | 141 | 48 | yes |
| 4 | 103 | 36 | yes |
| 5 | 83 | 28 | yes |
| 6 | 68 | 24 | no |

Cells under 80 px (6 per side) show no label; the glyph carries the meaning. On pages with different column and
row counts the shorter cell side sets the glyph.

## User-supplied images

A user or plugin image on a tile stays **full colour** and is not tinted. The computer crops and scales it to the
glyph size or the full tile and delivers a finished bitmap. Explicit `bg` and `fg` values on the item win over
hue-based colours.

## Do and don't

* Do use stroke icons, except the filled transport glyphs. Don't mix filled and outlined styles in one row.
* Do give every icon-only control a 56 px minimum touch target, whatever the glyph size.
* Don't recolour an icon with anything but a hue, `hue.on` or the token its component names.
* Don't ship raster icons with baked colour for library glyphs.
* Don't use an icon alone to carry a state; add a word or colour change (see `states.md`).

## Open points

* None for the reference: the keyboard and desktop reference pages and their renders draw the real Lucide glyphs
  from `assets/icons/lucide-icons.js`.
