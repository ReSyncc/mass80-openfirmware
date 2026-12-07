# Stats

## Purpose

The computer's live load at a glance: up to four stats the computer chooses, one per row (CPU, GPU active, memory
and network unless it chooses others). The second page of the pager.

## Layout

| Region | x | y | w | h |
|---|---|---|---|---|
| Header row: "SYSTEM" left, chip right | 16 | 16 | 448 | 24 |
| Position 1 (`glyph` row / `tinted` card) | 16 | 48 / 48 | 448 | 102 / 96 |
| Position 2 | 16 | 150 / 152 | 448 | 102 / 96 |
| Position 3 | 16 | 252 / 256 | 448 | 102 / 96 |
| Position 4 | 16 | 354 / 360 | 448 | 102 / 96 |
| Page indicator (when visible) | 196 | 460 | 88 | 4 |
| Navigation strip (when open) | 16 | 400 | 448 | 64 |

Both forms end at y 456. The rows use the 16 px screen margin, so content is 448 wide. Every card has the same
anatomy in every position ([Stat row and stat card](../../components/keyboard/stat.md)); network is the one card
without a bar.

## Components used

* [Screen scaffold](../../components/keyboard/screen-scaffold.md), [Chip](../../components/keyboard/chip.md)
* [Stat row and stat card](../../components/keyboard/stat.md), [Bar](../../components/keyboard/bar.md),
  [Hue square](../../components/keyboard/hue-square.md)
* [Empty state](../../components/keyboard/empty-state.md)
* [Page indicator](../../components/keyboard/page-indicator.md),
  [Navigation strip](../../components/keyboard/navigation-strip.md)

## Data shown and its source

All values come from STATS (`docs/protocol/chan-1-system.md`, default cadence 1 s). Every key is optional; a
missing key is absent, never zero.

**Which stats, in which order.** The computer chooses up to four of the seven stat ids below, in any order;
position 1 is the top row (`docs/contracts/gaps1/` "Rows 10 and 11", the profile section `stats`). A position with
no stat is empty: no card and no hairline. Without a choice (the neutral profile, or a computer that never chose)
the screen shows `cpu`, `gpu`, `mem` and `net`, in that order.

| Id | Hue | Label | Value and unit | Note | Bar |
|---|---|---|---|---|---|
| `cpu` | blue | "CPU" | `cpu` in %, "12" "%" | `cpu_mhz` in GHz and `cpu_temp`: "3.20 GHZ · 45°C" | `cpu` / 100 |
| `gpu` | purple | "GPU ACTIVE" | `gpu` in %, "31" "%" | `gpu_temp`: "TEMP 52°C", "TEMP —" when absent | `gpu` / 100 |
| `mem` | green | "MEMORY" | `mem_used` in GB, "7.9" "GB" | `mem_total`: "OF 32 GB" | used / total |
| `net` | orange (up), teal (down) | "NETWORK" | `net_up` and `net_down`, unit scaled to keep 4 characters | none | none |
| `cpu_temp` | red | "CPU TEMP" | `cpu_temp` in whole °C, "45" "°C" | none | °C / 100 |
| `gpu_mem` | purple | "GPU MEMORY" | `gpu_mem_used` in GB, "3.1" "GB" (as `mem`) | `gpu_mem_total`: "OF 8 GB" | used / total |
| `gpu_temp` | red | "GPU TEMP" | `gpu_temp` in whole °C, "52" "°C" | none | °C / 100 |

* A temperature bar is held between empty (0 °C or less) and full (100 °C or more).
* `mem` or `gpu_mem` without its total: the note reads "OF — GB" and the bar shows only its track.
* **Absent** (all seven alike): the value is "—" (U+2014) in `type.num-l` in `color.muted`, the unit is hidden, the
  bar shows only its track and the note reads "NOT AVAILABLE"; the label, hue and position stay. On a computer
  without the sensor or the GPU this is the normal look of `cpu_temp`, `gpu_mem` and `gpu_temp`.

Hues are the Stats defaults and belong to this screen, not to the theme; the user may change them on the desktop.

## States

| State | What shows | Reference |
|---|---|---|
| Live, default choice | four stats as above: CPU, GPU active, memory, network | `stats` |
| Live, another choice | any four of the seven, in the computer's order; the reference shows CPU TEMP, GPU MEMORY, GPU TEMP, MEMORY | `stats-more` |
| Fewer than four chosen | the chosen stats from position 1; the positions after them are empty | |
| Absent (GPU not reported) | "—", empty track, note "NOT AVAILABLE"; the row stays | `stats-absent` |
| Stale (no update for 3 times the update interval, at least 3 s; 3 s at the default 1 s) | last value in muted, warn dot and "NO DATA <n> S" in the note | `stats-absent` (network) |
| No computer (15 s of silence, or never linked) | header with chip "NO COMPUTER"; the empty state "No computer connected" / "STATS COME FROM THE COMPUTER" replaces the rows | |
| Syncing | chip text "SYNCING <NAME>" only | |
| Strip open | the strip covers y 400 to 464; a network card in position 4 ends its value line at 456 under it, whole glyphs; for a card with a bar in position 4, see the open points | `nav-strip` |
| Dimmed | unchanged at 15 % backlight | `stats-dim` |

## Repaint budget

| What changes | How often | Area px | % of 230,400 |
|---|---|---|---|
| One value (any card with a bar) | up to 1 per second | about 5,720 | 2.5 |
| One network value | up to 1 per second | 9,152 | 4.0 |
| Bar step | when the lit count changes | about 120 per segment | 0.05 |
| Stale counter | 1 per second while stale | about 2,800 | 1.2 |
| Live to stale or absent, and back | per change | 39,424 per row | 17.1 |
| All values in one second, worst case (with network) | 1 per second | 3 x 5,720 + 2 x 9,152 + 3 x 3,584 = 46,216 | 20.1 |
| All values in one second, four cards with bars | 1 per second | 4 x 5,720 + 4 x 3,584 = 37,216 | 16.2 |
| Choice or order of stats changes | on a profile activation | 230,400 | 100, one-off full repaint |
| Live to no computer, and back | on link change | 186,368 (content area) | 80.9, one-off |
| Page change into Stats | on a swipe | 230,400 | 100, one-off full repaint |
| Pixel-shift step | every 60 s | 230,400 | 100, one-off full repaint (`system.md`) |

A typical second changes two or three digits and no bar segment: about 10,000 px (4 %).

## Open points

* The no-computer look (header plus empty state) is a proposal; the reference renders no Stats screen without a
  computer.
* Strip over position 4: the network card was placed so the strip covers whole glyphs, but any card can now sit in
  position 4. A card with a bar there shows the top 3 to 5 px of its digits above the strip (y 395 to 400 in
  `glyph`, 397 to 400 in `tinted`). Proposal: while the strip is open, position 4 hides its value and bar and keeps
  its label row. Not decided.
* More than four stats at once (a second page, per-core CPU) is not designed.
