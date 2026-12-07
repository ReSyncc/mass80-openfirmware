# Drop zone

## Purpose

A dashed panel that accepts a folder or files dragged from the computer, with one line on what it accepts and the
option that applies to the drop. On Plugins it installs a plugin folder.

## Anatomy

Full content width, under the list it adds to, 16 above the next block. 82 high with one line of detail.

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Zone | padding 20, gap 16, corners `radius.desktop-panel`, no fill | 1 px dashed rim `color.line` | |
| Icon tile | 0, 0, 40, 40 ([Icon tile](icon-tile.md)), 20 px glyph (`fplus` on Plugins) | the section's hue (Plugins: purple) | |
| Title | 56, 0, fills, 20, "Drop a plugin folder here" | `color.text` | `type.desktop-body`, `weight.medium` |
| Detail | under the title, wraps: "The folder must contain a manifest.json. Installing a plugin you already have upgrades it." | `color.muted` | `type.desktop-body` |
| Option | right end, vertically centred: a checkbox "Enable after install" ([Switch](switch.md), checkbox) | label `color.text-2` | `type.desktop-body` |

## Tokens used

`color.line`, `color.text`, `color.text-2`, `color.muted`, `color.off`, `color.accent`, `color.surface`,
`color.error`, `color.hue-purple`, `hue`, `hue.fill`, `hue.edge`, `radius.desktop-panel`, `type.desktop-body`,
`weight.medium`, `space.4`, `space.5`, `motion.desktop-hover`, `motion.desktop-ease-enter`,
`motion.desktop-ease-leave`.

## States

| State | What changes | Tokens |
|---|---|---|
| Default | as above | |
| Drag over the window (an item is being dragged anywhere over the app) | rim stays dashed, turns text-2 to show where to drop | `color.text-2` |
| Drag over the zone (a folder) | rim solid accent, fill one step above the page, title "Drop to install" | `color.accent`, `color.surface` |
| Drag over the zone (not acceptable: a file, several items) | rim dashed error, title "Drop one plugin folder", cursor `no-drop` | `color.error` |
| Installing | title "Installing <folder name>", detail "Checking the package, then copying it to the keyboard."; the zone ignores further drops | |
| Install failed | detail in error, the reason in words: "That folder has no manifest.json." (from `-32005`), "No keyboard connected." (`-32000`); the next drop clears it | `color.error` |
| Installed | the zone returns to default; a toast says "Installed Weather 1.2.0" and the row appears in the list | |
| Disabled (no keyboard) | title and detail in muted, icon glyph off, drops refused; detail "Connect the keyboard to install plugins." | `color.muted`, `color.off` |
| Hover, focus-visible, pressed | the zone is not a pointer target; the checkbox has its own states | |

## Behaviour

* **Keyboard.** The zone itself is not focusable; its action is the page header's primary button ("Install from
  folder", which opens the folder chooser). Tab reaches the checkbox.
* **Pointer.** Dropping one folder calls `plugins.install` with its absolute path and `enable` from the checkbox
  (default on). The checkbox state is remembered for the app session.
* **Timing.** Rim and fill changes use `motion.desktop-hover`, `motion.desktop-ease-enter` in and
  `motion.desktop-ease-leave` out; `prefers-reduced-motion: reduce` makes them instant.

## Accessibility

* The zone is a `region` named by its title, with its detail as the description. Drag and drop has the keyboard
  alternative above, so nothing depends on dragging.
* State changes ("Installing Weather", "Install failed: That folder has no manifest.json.") are announced in a polite
  live region.
* `color.muted` on `color.bg-app` is not validated; the title uses `color.text`.

## Variants by theme switch

| Switch | Effect |
|---|---|
| `radius` | zone corners `radius.desktop-panel`; the icon tile's corners |
| `tile-style` | the icon tile |
| `typeface` | words |
| `bar-style` | none |

## Do / Don't

* Do say exactly what the zone accepts.
* Do keep a button that does the same thing for keyboard users.
* Don't accept a drop the service will refuse; say why while the item is still over the zone.

## Reference

`plugins`, `plugins-empty`. Drag-over, installing and failure states are not rendered.
