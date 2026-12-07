# MASS80 design system

Start here. This folder is the single visual language for two surfaces of one product:

* the 480 x 480 touchscreen on the keyboard (firmware `m80fw`, LVGL, no GPU, 16-bit colour);
* the desktop manager app (Tauri and React).

An implementer should be able to build any screen from this folder without asking a designer.
The approved design is `SPEC.md`. If a document here seems to disagree with `SPEC.md`, `SPEC.md` wins and the
disagreement is a bug to report.

## The Graphite language: five principles

In priority order when they conflict:

1. **Glanceable.** The keyboard screen is read in peripheral vision from 50 to 70 cm. Big numerals, few words.
2. **Flat and honest.** Surfaces are solid fills separated by luminance steps and 1 px hairlines. No shadows,
   gradients, blur or translucency on the keyboard. The desktop follows the same rule, except for one shadow on
   floating menus and dialogs.
3. **Colour means something.** Neutral chrome. Colour is reserved for identity (which button, which stat),
   state (on, ok, warning, error) and one accent for the primary action or selection.
4. **Numbers are instruments.** Changing values are set in the monospaced face with tabular digits, so nothing
   jitters when a value updates.
5. **One product.** A desktop component that mirrors a keyboard one (a tile, a stat row) uses the same tokens
   and proportions.

## How to use it

1. Find the **screen spec** in `screens/keyboard/` or `screens/desktop/`. It says what is on the screen, in
   what order, in which states, and what each change costs to repaint.
2. Read the **component specs** it names in `components/keyboard/` or `components/desktop/`. They give exact px,
   every token, every state. Every keyboard component file follows one template: Purpose, Anatomy, Tokens used,
   States, Behaviour, Variants by theme switch, Repaint cost, Do / Don't, Reference. Every desktop component file
   follows another: Purpose, Anatomy, Tokens used, States, Behaviour, Accessibility, Variants by theme switch,
   Do / Don't, Reference. Start desktop work with `components/desktop/app-shell.md`, which states the shared rules
   (focus ring, hover, press, disabled, motion, type roles, resizing) once.
3. Read the **foundations** for the rules behind them, and the **patterns** for behaviour that spans screens.
   Desktop page specs follow one template: Purpose, Layout (regions at 1200 x 760 and how they resize), Components
   used, Data and actions (each mapped to its service method, or "no contract yet"), States, Further states not
   rendered in the reference, Copy, Open points.
4. Look up every colour, size and radius as a **token** in `tokens/`. Never copy a value from a mockup.
5. Compare with the **reference** screens (`reference/keyboard/`, `reference/desktop/`, PNGs in `reference/png/`).
   They are the approved pixels; the specs quote their px. Each component spec names the screen or page ids that
   show it. Where a spec deliberately differs from the reference, the spec says so and wins.

Rules for implementers:

* Use token names, never raw values. Colours come from the theme, so the same code works in all five themes.
* A component spec lists every colour it uses. If a state is not listed, ask; do not inherit a default.
* Every screen and component covers the states in `foundations/states.md`.
* Use the user-facing words in `foundations/wording.md`.
* Where a document has an "Open points" list, the point is undecided. Do not guess; report it.

## Map of the folder

| Path | Content |
|---|---|
| `SPEC.md` | The approved design and the decisions behind it |
| `tokens/core.json` | Spacing, radius sets, type scale, sizes, motion, on-image and fixed colours |
| `tokens/themes/*.json` | Theme sources: graphite, slate, midnight, ember, paper |
| `tokens/schema/` | JSON Schemas for a theme source and a resolved theme |
| `foundations/` | Colour, themes, type, icons, layout, motion, states, wording |
| `components/keyboard/` | One spec per keyboard component (30 files) |
| `components/desktop/` | One spec per desktop component (33 files), starting with `app-shell.md` |
| `patterns/` | Navigation, scope, absent data, trust, plugin kit, Home widgets |
| `screens/keyboard/` | Home, Stats, Quick Actions, Settings, navigation, system screens; each with a repaint budget |
| `screens/desktop/` | Overview, Appearance, Theme editor, Stats, Quick Actions, Plugins, Display & Sleep, Files, Computers, Device, the firmware update flow, and the app states (one per MASS80 service state, connecting, no keyboard, safe mode) |
| `reference/` | HTML reference implementations driven by the generated tokens, a render script, PNG renders |
| `explorations/` | The mockups the owner chose from. History, not specification |
| `assets/` | Fonts, icons, wallpapers, app icon |

Outside this folder: `docs/contracts/theme/` holds the theme contract (resolution algorithm, file layouts,
fixtures). `tools/gen_tokens.py` generates code from the tokens.

## Tokens and the generator

The JSON files in `tokens/` are the source of truth. The generator turns them into a C header for the firmware, a
CSS file for the desktop and fixtures for the theme contract. It is deterministic and offline.

```
.venv/bin/python tools/gen_tokens.py           # write all generated files
.venv/bin/python tools/gen_tokens.py --check   # exit 1 and name any generated file that is stale
.venv/bin/python tools/gen_tokens.py --lint    # check every token name in design/**/*.md and reference CSS
```

**Generated files are never edited by hand.** Change the JSON, run the generator, commit both. A hand edit is
overwritten and `--check` fails.

Token syntax in these documents is always in backticks, for example `color.surface-2`, `color.hue-red-fill`,
`color.hue-neutral`, `hue`, `hue.fill`, `radius.tile`, `space.3`, `type.num-l`, `motion.flash`, `size.margin`,
`image.text`, `image.hue-blue`, `fixed.bg`. `hue`, `hue.fill`, `hue.edge` and `hue.on` mean the element's own
hue. A keyboard type token carries its size, weight, line and tracking. Desktop-only tokens: `type.desktop-body`
(size, line and tracking; the weight is separate, `weight.regular`, `weight.medium`, `weight.semibold`,
`weight.bold`), `size.desktop-sidebar`, `size.desktop-control`, `size.desktop-row`, `radius.desktop-control`,
`radius.desktop-panel`, `motion.desktop-hover`, `motion.desktop-ease-enter`, `shadow.desktop-float`, `desktop.scrim`
and the alias `color.on-error`. The linter rejects any name that does not exist. A value that should be a token but
has none is written as a number and marked MISSING TOKEN.

## Presenting designs for review

Designs are reviewed as **PNG images**, not as web pages or files to open. Keyboard
screens are rendered at true 480 x 480 and again at 15 % backlight. Review boards are 2x. Review happens after
the keyboard work, after the desktop work and at the end. Desktop work does not start until the keyboard review
is approved.
