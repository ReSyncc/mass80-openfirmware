# Stats

## Purpose

Shows the live values this computer sends to the keyboard, in the keyboard's order, hues, tile style and bar style,
and chooses which four the screen shows and how often they update. Values are this computer's own; there is no
scope. Labels follow the naming rule below, so a desktop card can read longer than the keyboard's.

## Layout

Reference window 1200 x 760; window coordinates.

| Region | x | y | w | h | When the window is resized |
|---|---|---|---|---|---|
| Page header | 268 | 24 | 900 | 56 | full content width; no right-hand controls |
| Left column | 268 | 104 | 552 | 632 | `1fr` |
| Live panel ("Live from Studio Mac") | 268 | 104 | 552 | 426 | height from content: four stat cards |
| CPU cores panel | 268 | 546 | 552 | 178 | height from content; cores share the width (10 columns, gap 12) |
| Shown on the keyboard panel | 836 | 104 | 332 | 632 | right column, fixed 332; fills the body height |

* Grid: `1fr` and 332, gap 16. Below a 1040 px window: one column, Live, CPU cores, then Shown on the keyboard.
* Stat cards stretch to the panel width; the bar keeps 24 segments and the gap `size.desktop-segment-gap` (3).
* The core strip keeps one column per core; with more than 16 cores it wraps into a second row of the same height.

## Components used

[Page header](../../components/desktop/page-header.md), [Panel](../../components/desktop/panel.md),
[Stat card](../../components/desktop/stat-card.md) (with the core strip), [Status pill](../../components/desktop/status-pill.md),
[List and table](../../components/desktop/list-and-table.md) (ordered list with drag handles),
[Switch](../../components/desktop/switch.md), [Segmented control](../../components/desktop/segmented-control.md),
[Banner](../../components/desktop/banner.md) (boxed note), [Icon tile](../../components/desktop/icon-tile.md) (hue
square), [Empty state](../../components/desktop/empty-state.md).

## Data and actions

| Shown or done | Service method or notification | Notes |
|---|---|---|
| Panel title "Live from <computer>" | `profile.get` `name` | "Live values" when the name is unknown |
| "Updating every 1 s" pill | `status` `stats_stream.active`, `interval_ms` | ok dot while active; the cadence in use, which follows "Update every" once the keyboard has applied the layout |
| CPU value, note | topic `stats` (`StatsSnapshot`), first value from `status.last_stats`: `cpu`, `cpu_mhz`, `cpu_temp` | "12" "%"; note "3.20 GHZ · 45°C"; percent and °C arrive x 10 |
| GPU active value, note | `gpu`, `gpu_temp` | note "TEMP —" when `gpu_temp` is absent |
| Memory value, note | `mem_used`, `mem_total` (MiB) | "7.9" "GB"; note "OF 32 GB" |
| Network up and down | `net_up`, `net_down` (bytes/s) | unit switches B/s, KB/s, MB/s, GB/s to keep at most 4 characters |
| CPU temperature value | `cpu_temp` | card "CPU TEMPERATURE": "45" "°C", no note, bar °C / 100; hue red |
| GPU memory value, note | `gpu_mem_used`, `gpu_mem_total` (MiB) | card "GPU MEMORY": "3.1" "GB", note "OF 8 GB", bar used / total; hue purple |
| GPU temperature value | `gpu_temp` | card "GPU TEMPERATURE": as CPU temperature; hue red |
| Core strip | `cpu_cores` | one column per core, same scale as CPU; the right note "10 cores · same scale as CPU" |
| Which stats the keyboard shows (1 to 4), their order | `stats.layout.get` → `shown`; `stats.layout.set {"shown"}` | stat ids `cpu`, `gpu`, `mem`, `net`, `cpu_temp`, `gpu_mem`, `gpu_temp`; drag, the switches and a refused fifth or last change it; saves at once; no notification, so the page re-reads after its own change and after `profile.import` |
| Update every 1 s, 2 s, 5 s | `stats.layout.set {"interval_ms"}`: 1000, 2000, 5000 | the keyboard asks for that cadence once it has the layout |

The Live panel shows the shown stats (`shown`) in the keyboard's order, so it always matches the keyboard screen.
Default order and hues: CPU blue, GPU active purple, Memory green, Network orange (up) and teal (down); CPU
temperature and GPU temperature red, GPU memory purple (the gaps1 contract's defaults for the three new ids,
confirmed here). Naming rule (settled): the desktop app uses the full stat names everywhere in its own interface, because it has the
room: a live card's label is the name in upper case ("CPU TEMPERATURE", "GPU MEMORY", "GPU TEMPERATURE"), and the
"Shown on the keyboard" list and the Home screen strip selects use the same names in sentence case. The keyboard's
short titles ("CPU TEMP", "GPU TEMP") appear on the desktop only where the app shows the keyboard screen itself (the
device previews) and as the right-hand caption of each item in the strip menus on Appearance. With a service that has no `stats.layout.*` (`-32601`) the panel is
read-only as before, its switches and handles disabled with the tooltip "Not available yet".

## States

| State | What shows |
|---|---|
| Live | values in `color.text`, bars lit in the stat's `hue` |
| Waiting for the first sample | the Live panel shows "Waiting for the first sample…" in `color.muted` |
| Stream not active (`stats_stream.active` false) | the Live panel shows "The keyboard has not asked for stats yet. They appear here when it does." |
| Stale (no sample for 3 × the interval, at least 3 s) | every stat keeps its last value in `color.muted`, bars lit in `color.muted`, note "NO DATA <n> S" with a `color.warn` dot; the pill reads "No data for <n> s" with a warn dot |
| Absent value | "—" in `color.muted`, unit hidden, track only, note "NOT AVAILABLE"; in "Not shown" the row ends with "Not available" instead of a switch |
| Part of a note absent | that part reads "—" ("TEMP —") |
| No keyboard | stats are sent only while linked: the Live and CPU cores panels show the compact empty line "Stats are sent while the keyboard is connected."; Shown on the keyboard stays editable (the layout reaches the keyboard with its profile) |
| Could not save | `stats.layout.set` refused (`-32602`) or not written (`-32004`): the list and the segmented control return to the stored layout; toast "Could not save Stats: <reason>" |
| Service not running | the body is the service body of its state ([App states](states.md)) |
| Safe mode | as no keyboard |

The honest-label note stays in every state: GPU active is time busy, not load. On a computer that reports a GPU
temperature, its last sentence is left out.

## Further states not rendered in the reference

* **No GPU at all** (every `gpu*` key absent): GPU active shows absent ("—", "NOT AVAILABLE"); the note's GPU
  sentences are replaced by "This computer reports no GPU values."
* **Dragging in Shown on the keyboard**: the lifted row follows the pointer with `shadow.desktop-float`; a 2 px
  `color.accent` line marks the drop position. Dropping a fifth stat into the shown section is refused: the row
  returns to where it was, with no animation, and the panel description already says "room for four".
* **Switching a stat off** moves it to the top of "Not shown"; switching one on when four are shown is refused with
  the tooltip "Turn another stat off first."; switching off the last shown stat is refused with the tooltip "Keep at
  least one stat" (the switch stays on; the keyboard needs at least one).
* **A new stat shown** (CPU temperature, GPU memory or GPU temperature): its card joins the Live panel at its
  position, in its hue, with the values in "Data and actions"; absent on this computer: "—", track only, "NOT
  AVAILABLE".
* **Saving**: changes save at once; the panel head shows "Saving…", then "Saved" for 2 s.
* **Core strip with no per-core data** (`cpu_cores` absent): the panel shows "This computer reports no per-core
  values." in `color.muted`.

## Copy

"Stats"; "Live values from this computer, in the order the keyboard’s Stats screen shows them."; "Live from Studio
Mac"; "Updating every 1 s"; "CPU", "GPU ACTIVE", "MEMORY", "NETWORK"; "3.20 GHZ · 45°C"; "TEMP —"; "OF 32 GB";
"KB/s", "MB/s"; "CPU cores"; "10 cores · same scale as CPU"; "Shown on the keyboard"; "The Stats screen has room for
four. Drag to change the order."; "CPU", "GPU active", "Memory", "Network"; "NOT SHOWN"; "CPU temperature", "GPU
memory", "GPU temperature"; "Not available"; "Update every"; "1 s", "2 s", "5 s"; "GPU active is the share of time
the GPU was busy. It is not load and not memory use. This Mac reports no GPU temperature, so the note reads TEMP
—."; "NO DATA 12 S"; "No data for 12 s"; "NOT AVAILABLE"; "Stats are sent while the keyboard is connected.";
"Waiting for the first sample…"; "Turn another stat off first."; "Keep at least one stat"; "CPU TEMPERATURE", "GPU
MEMORY", "GPU TEMPERATURE"; "°C"; "OF 8 GB"; "Could not save Stats: <reason>"; "Not available yet".

## Open points

* The note names "This Mac"; on Windows it reads "This computer reports no GPU temperature…".
