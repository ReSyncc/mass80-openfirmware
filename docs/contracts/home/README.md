# Contract: Home (the lock screen and its widgets)

> **Draft** by the Home-wave contract author (2026-11-14), for review. Nothing here is built.
> Every point marked **Decided by the author, to be confirmed** is listed again in "Decisions".
>
> **Amended on 2026-11-14 (sound contract R2)**, five edits for `docs/contracts/sound/`: the seam
> H3 (`home_corner.h`, "Seams") with its rules and stub; the idle chip cut at 288 px while the corner item shows and the
> "sound panel open" state ("States and layout", "Chip"); `HomeLayout.sound` and `.sound_level` (H2); `[home] sound` /
> `sound_level`, the `home.get` / `home.set` members and the `m80ctl home set` flags ("On the computer"); the
> acceptance tests. `home.cbor` and its fixtures do not change; the IPC fixtures carry both new members true.
>
> **Amended on 2026-11-14 (clock contract N1, N2)**, for `docs/contracts/clock/`: 12- or 24-hour
> time is the keyboard's own setting `clock.h12`, the same with every computer, not this computer's (decision H6
> replaced); home-fw formats the time with `clock_format_hm(…, clock_h12())` and ignores the section's `h12`, which
> stays readable in older files and is never written by a new service (the section's keys are `v`, `media`,
> `widgets`); `clock_12h` leaves `[home]`, `Home`, `home.set`, the profile part, `HomeLayout` and `m80ctl home set`
> (an older config's, archive's or client's `clock_12h` is accepted and ignored); the app's Clock row reads and writes
> `clock.h12` through `settings.get` / `settings.set`. While the time is not known Home shows `--:--` in its time box
> and no date (the owner's decision; the clock glyph set gains the hyphen); `dbg.home` `h12` reports `clock_h12()`. Edits: "Decisions" H5 and H6, "States and
> layout", "Clock", "The profile section", "On the computer", "The app", "Seams" H2, the acceptance tests, the
> cross-stack scenario. The fixtures that still carry `h12` / `clock_12h` are regenerated before the home lanes branch
> (clock contract pre-commit P5); until then readers ignore those members.

Behaviour: `design/SPEC.md` §11 ("Layout rules already fixed by the approved mockups"), `design/screens/keyboard/home.md`,
`design/patterns/home-widgets.md`, `design/components/keyboard/{widget-panel,stats-strip,clock,chip,image-background}.md`.
This directory is normative for interfaces. Feature id **`home`**. Device channel: **none**: the Home layout reaches
the device as the profile section **`home.cbor`** (profiles contract), per computer. Service ↔ UI: `ipc.md`.
Fixtures: `fixtures/` (`fixtures/README.md`).

This contract owns:
1. **The Home screen on the device** (it moves out of the `ui` component into `firmware/components/home/`): the idle
   and widget layouts, the clock, the date, the computer chip, the **widget registry** and the design's stacking
   rules, the **stats strip** widget, and the choice of Home's background (none, wallpaper, artwork), which the
   imaging contract draws.
2. **The profile section `home.cbor`**: whether the media widget may show (the per-computer media on/off, which is
   also the privacy switch of `docs/contracts/media/`), 12- or 24-hour time, and the strips with their values, with
   the neutral profile's default.
3. **IPC** `home.get` / `home.set` and topic `home`, and the app's "Home screen" panel.

The media widget itself (its forms, its content, its commands) is the media contract's; it plugs into the widget
registry here. The wallpaper and artwork images and their drawing are the imaging contract's. Which four stats the
**Stats page** shows and their cadence (GAPS rows 10 and 11) are another contract's (the profile section `stats`);
the names do not collide.

## Decisions

Decided by the author, to be confirmed:

Confirmed (2026-11-14).

| # | decision | where |
|---|---|---|
| H1 | Home moves from `firmware/components/ui/screen_home.c` to the new component `firmware/components/home/screen_home.c` (same `UI_SCREEN` name `home`, order `UI_ORDER_HOME`); the maintainer moves the file unchanged as home-fw's stub, in one scaffold commit with the gaps1 contract's move of the Stats screen (its pre-commit S3). | "Seams" |
| H2 | Widgets other than media are **strips** listed in `home.cbor` in order; media is not a list entry: it is always first (design) and on or off with the `media` key. Unknown kinds are skipped, so later strip kinds (timer, next event, a row of quick actions, plugins) need no new layout version. | "The profile section" |
| H3 | The service accepts at most 3 strips (all that fit without media); with media showing, the strips that would end below y 464 are left out, in order. | "Layout" |
| H4 | Strip values use the gaps1 contract's stat ids (`docs/contracts/gaps1/` "Stat ids": `cpu`, `gpu`, `mem`, `net`, `cpu_temp`, `gpu_mem`, `gpu_temp`); a strip offers the six percentage and temperature ones, not `net`, because `type.num-m` has no letters for a rate's unit. Label and hue are fixed per id (the Stats page's hues; the strip's labels are the design's short ones). **Confirmed by design (2026-11-14)**: network rates are not offered in a Home stats strip in v1. | "Stats strip" |
| H5 | Defaults: media on, no strips (Home stays a lock screen with the large clock until something plays or a strip is added). The neutral profile and a profile without `home.cbor` use the same defaults. | "The profile section" |
| H6 | **Replaced (2026-11-14, clock contract N1)**: the 12/24-hour choice is the keyboard's own setting `clock.h12` (`docs/contracts/clock/`), the same with every computer, set on the keyboard or in the app; `home.cbor` no longer carries it, and an older section's `h12` is read and ignored. | "Clock" |
| H7 | The "SYNCING <NAME>" chip and the sync bar are not in this wave: no seam reports a sync in progress on the device (open point 1). | "Chip" |
| H8 | Home with a background image changes its layout and its image in one LVGL call; if the image takes more than 1 s to load, the layout goes first and the image follows with one more full repaint. | "Repaint" |
| H9 | The app's "Home screen" panel (media switch, clock, strips) is the author's layout, contributed to the Appearance page through the UI panel slot (imaging contract); no design exists for it yet. | "The app" |

## On the device: Home (home-fw)

### States and layout

Coordinates are screen pixels (`design/screens/keyboard/home.md`).

| state | when | what shows |
|---|---|---|
| **no computer** | `appstate_linked()` false (15 s without a frame, or never linked) | `color.bg`, no image, no widget; chip "NO COMPUTER" with the off dot; large time and date (if the time is known) |
| **idle** | linked, no widget shown | the background (wallpaper or `color.bg`); chip centred at y 16–40, cut with "..." at 288 px while the corner item shows (H3); large time box 16, 140, 448 x 136 (`type.clock-l`, proportional figures); large date centred at y 288–308 (`type.mono-s`, upper case, tracking 1, `THURSDAY 12 NOVEMBER`) |
| **widgets** | linked, at least one widget shown | the background (artwork, wallpaper or `color.bg`); compact time box 16, 16, 448 x 78 (`type.clock-s`); date line at y 100–120: the date `THU 12 NOV`, a 16 px gap, the chip (20 high), the pair centred on x 240; widget panels from y 132, 448 wide, 12 apart |
| time unknown | the clock is not known (`appstate_time_valid()` false: not set since the keyboard was last unplugged, `docs/contracts/clock/`) | `--:--` in the time box of the layout in use (large or compact), no date; the chip and the rest as above |
| link silent | linked, but no STATS for the stale time (below) | strip values in muted (their stale state); media keeps advancing its elapsed time (media contract) |
| dimmed | power DIM | no change (backlight only) |
| **sound panel open** | linked, the corner item's panel open (H3) | the widgets layout with the panel in place of every widget (16, 132, 448 x 200 or 272); the background as when it opened; the target's open box filled |

**Widgets shown** (each refresh, `UI_REFRESH_MS`): in the no-computer state none. Otherwise, in order: the media
widget if the section's `media` is true and it wants a height above 0; then each `widgets` entry of the section, in
order, whose `kind` has a registered widget that wants a height above 0. Panels are placed from y 132, 12 px apart;
the first one that would end below y 464 is left out, **and every one after it** (decision H3). With the v1 sizes this
gives exactly the design's table (`design/components/keyboard/widget-panel.md`):

| widgets | screen y ranges |
|---|---|
| media | 132–352 |
| media, transport only | 132–320 |
| media and a strip | 132–352, 364–448 |
| media, transport only, and a strip | 132–320, 332–416 |
| one / two / three strips | 132–216 / + 228–312 / + 324–408 |
| media and three strips configured | media, then the first strip only |

**Background** (asked from imaging-fw, `docs/contracts/imaging/` S3): no computer → `IMAGING_BG_NONE`; the media widget
shown and its `background()` names a file → `IMAGING_BG_ARTWORK` with that hash; otherwise `IMAGING_BG_WALLPAPER`
(theme-fw's selection; none selected = no image). Over an image every colour home-fw draws comes from the on-image set
(`UI_IMAGE_TEXT` for the clock and strip values, `UI_IMAGE_TEXT_2` for the date and chip, `UI_IMAGE_MUTED` for labels
and stale values, `UI_IMAGE_PANEL` at its 46 % and `UI_IMAGE_LINE` for panels, `UI_IMAGE_HUE_*` for hue squares) and
the theme gives only `accent`, `on-accent`, `ok` (chip dot) and the bar style. With no image: theme tokens (`text`,
`text-2`, `muted`, `surface` + `line` for panels, `hue-<n>`).

**Panels** (`widget-panel.md`): home-fw draws each panel — fill (`color.surface` or `image.panel`), 1 px rim
(`color.line` or `image.line`), corners `radius.frame` of the theme's radius set — once, when the layout is built; the
widget fills it. Panels never animate and are never redrawn by home-fw after that.

### Repaint

* A **layout change** — the set of widgets shown, a widget's height or `layout_gen`, the background, idle ↔ widgets,
  linked ↔ no computer — is **one full repaint**: home-fw asks imaging-fw for the background, waits until its status is
  READY or FAILED, then in one LVGL call commits the background (`imaging_bg_commit`), deletes the old panels
  (calling `release`), sets the clock, date and chip for the new layout and look, draws the panels and calls each
  widget's `build`. If the image is still PENDING after 1 s, the layout is built with the current background and the
  image is committed when it is ready, with a restyle in the same call: one more full repaint (decision H8).
* Otherwise each shown widget's `refresh` runs, and only its own boxes change (the design's repaint budget).
* The minute: the whole clock box once (60,928 px large, 34,944 px compact). The date: once a day. The chip: on a
  name or link change.
* A theme change is the theme seam's one repaint; home-fw restyles nothing by hand except colours it set as local
  styles (`UI_ON_THEME`).
* `dbg.home` `repaints` counts home-fw's full layout repaints since boot.

### Clock

In the keyboard's 12- or 24-hour setting (`clock_h12()`, `docs/contracts/clock/` seam CK1; 24-hour by default),
formatted with `clock_format_hm()`: `09:41` or `9:41` (no leading zero, no AM or PM, the clock glyph set has digits,
the colon and the hyphen only); `--:--` while the time is not known. The section's `h12` is not read. The time and the
time zone come from the computer (TIME_SET); the keyboard keeps time between updates and across restarts other than
unplugging (clock contract). Dates in English upper case: large `THURSDAY 12 NOVEMBER`, compact `THU 12 NOV` (no leading zero on
the day).

### Chip

`design/components/keyboard/chip.md`: dot (`color.ok` linked, `color.off` no computer) and the computer's name in upper
case — the active profile's name (`profile_active_name`), else the HELLO `host_name`, else `COMPUTER` — cut with `...`
to the room left (448 idle, 288 while the corner item shows; 448 minus the date's width minus 16 in the date line). ASCII letters are upper-cased, other
bytes kept (as settings-device does; names the mono set cannot draw are GAPS row 28). No computer: `NO COMPUTER` in
`color.muted`. The "SYNCING <NAME>" text and the sync bar are not in this wave (decision H7).

### Stats strip

A strip widget, kind `"stats"`, registered by home-fw itself (`HOME_WIDGET(stats, .kind = "stats", …)`), height 84
whenever the entry is usable; its values are named by the gaps1 contract's stat ids (`docs/contracts/gaps1/` "Stat
ids"). Anatomy (`design/components/keyboard/stats-strip.md`): three columns at panel x 16, 154,
293 (widths 138, 139, 139); per column an 8 x 8 hue square at y 18, the label (`type.mono-s`, upper case, tracking 1)
at x + 16, y 12, the value (`type.num-m`) at y 36.

| key | label | hue (index) | value | from STATS (`docs/protocol/chan-1-system.md`) |
|---|---|---|---|---|
| `cpu` | `CPU` | blue (6) | percent | `cpu` (×10): `min(100, (v + 5) div 10)` `%` |
| `gpu` | `GPU` | purple (7) | percent | `gpu` (×10), as `cpu` |
| `mem` | `MEM` | green (4) | percent | `mem_used`, `mem_total` (MiB): `min(100, (200·used + total) div (2·total))` `%`; absent when `mem_total` is 0 or missing |
| `gpu_mem` | `GPU MEM` | purple (7) | percent | `gpu_mem_used`, `gpu_mem_total`, as `mem` |
| `cpu_temp` | `TEMP` | red (1) | degrees | `cpu_temp` (°C ×10): `floor((v + 5) / 10)`, clamped to −99…999, then `°` |
| `gpu_temp` | `GPU TEMP` | red (1) | degrees | `gpu_temp`, as `cpu_temp` |
| `net` | — | — | not offered in a strip (H4) | a section naming it leaves that column empty |

Values have at most four characters. A value the last STATS lacks is `—` (U+2014) in muted; all values turn muted when
no STATS arrived for the **stale time** — the gaps1 contract's rule for the Stats screen, 3 × the layout's
`interval_ms`, never less than 3 s, read through `stats_layout_interval_ms()` (request G1) — and return when one
arrives. Each value repaints only its own box, at most once per STATS. Conformance: `fixtures/strip_format.json`. The
strip shows whatever STATS carry: the gaps1 contract's SUBSCRIBE names no `keys`, so the host keeps sending every key
(request G2 keeps it so).

### Diagnostics and test hooks

* GET **`dbg.home`** →
  `{"state": "none" | "idle" | "widgets", "section": "none" | "absent" | "present" | "unreadable" | "malformed" | "version", "media": bool, "h12": bool, "widgets": [{"kind": text, "y": uint, "h": uint}], "bg": "none" | "wallpaper" | "artwork", "on_image": bool, "repaints": uint}`.
* SET **`dbg.home_act`** `{"path": text | null}`: calls home-fw's own section activation with the file at `path` on the
  card as `home.cbor` (status ABSENT for null or a missing file, TOO_LARGE above 1024 bytes, UNREADABLE on an I/O error),
  exactly as the profile component would; ERR 2 naming the key otherwise. Lets home-fw's tests cover every section
  without a profile sync (as theme-fw's `dbg.theme_act`).
* SET **`dbg.home`** `{"widget": "<kind>", "on_image"?: bool, "entry"?: hex}` / `{"close": true}`: builds that one
  widget alone in a panel at x 16, y 132 on a full-screen container on `lv_layer_top()` (`color.bg`, or a black
  backdrop with `on_image`), refreshed every `UI_REFRESH_MS`; ERR 4 for an unregistered kind. This is part of the seam
  (stubbed before the lanes branch) so that media-fw can test its widget before home-fw merges.
* The published label keys `clock` and `date` (`ui_label_update`, `GET dbg.ui`) and `dbg.clock` keep their meaning;
  the chip publishes `link`.

## The profile section `home.cbor`

Path on the device: `/hosts/<host_id hex>/home.cbor`, a section of this computer's profile (profiles contract),
written by the service and swapped in by the profile COMMIT. At most **1024 bytes**. Byte-exact examples:
`fixtures/section_default.json`, `section_strip.json`, `section_three_strips.json`.

| key | type | content |
|---|---|---|
| `v` | uint | layout version, **1**; additive changes (keys, kinds, stat keys) do not change it |
| `media` | bool | the media widget may show on this computer (and media is read at all: media contract) |
| `h12` | bool | **not written** since the clock contract (N1); a section that still has it is read with the key ignored |
| `widgets` | [map] | the strips, in order: `{"kind": "stats", "keys": [text, text, text]}` |

**Encoding** (service): canonical CBOR as everywhere (RFC 8949 §4.2.1; key order `v`, `media`, `widgets`; inside
an entry `keys`, `kind`), **every key written**, `widgets` possibly empty. The same layout always gives the same bytes,
so an unchanged section never changes the profile rev.

**Reading** (device): reading the section never fails start-up and never blocks the UI. The first four rows are checked
in order and the first that applies decides; the others apply key by key. The **defaults** are media on, no strips
(decision H5).

| situation | device does |
|---|---|
| neutral profile (status NONE), or no `home.cbor` (ABSENT) | defaults (`dbg.home` `section` `none` / `absent`) |
| TOO_LARGE, UNREADABLE | defaults (`unreadable`) |
| not CBOR, top level not a map, `v` absent or not an unsigned integer | defaults (`malformed`) |
| `v` an unsigned integer other than 1 | defaults (`version`) |
| `media` absent or not a bool | true |
| `h12`, any value or absent | ignored (the format is the keyboard's `clock.h12`) |
| `widgets` absent or not an array | no strips |
| more than 8 entries | the first 8 are considered (at most 3 can show) |
| an entry that is not a map, or whose `kind` is absent, not text or not a registered kind | skipped (takes no room) |
| a `stats` entry whose `keys` is absent or not an array | skipped |
| `keys` shorter than 3 / longer | the missing columns empty / the extra keys ignored |
| a key that is not text or not one of the six strip ids (`net` included) | that column empty (no square, label or value) |
| any other key, at any level | ignored |

Conformance for the forward-compatible rows: `fixtures/section_future.json` (`device` says what shows).

The section is (re)read on every profile activation (`PROFILE_SECTION(home_section, .name = "home", .max_bytes = 1024,
.order = 200, .on_activate = …)`, after the theme's 100); `cache` and `sync` are treated alike; an identical layout
causes no repaint.

## On the computer (home-host)

* **State**: `[home]` in `config.toml`, written through the service's one config writer (`crate::config::edit_section`):

  ```toml
  [home]
  media = true            # the media widget (and reading media) on this computer
  sound = true            # the sound controls on Home and reading the computer's sound (docs/contracts/sound/)
  sound_level = true      # the keyboard's level bar for volume changes made elsewhere
  widgets = [ { kind = "stats", keys = ["cpu", "mem", "cpu_temp"] } ]
  ```

  Absent keys take the defaults (decision H5); an invalid section is reported at load and the defaults are used. A
  `clock_12h` left in an older config is accepted and ignored (clock contract N1).
  Per computer, no scope (like Quick Actions).
* **Section provider** `home` (`ProfileSections::register` at start, `max_bytes` 1024): `build()` encodes the current
  state (always a section: `Some`, no assets). Every `home.set` that changes the state calls `changed("home")`.
* **Profile part** (`SectionProvider::export` / `check_import` / `apply_import`): `{"media": bool, "widgets":
  [Widget], "sound": bool, "sound_level": bool}` with `home.set`'s rules (an archive's `clock_12h` is ignored); an archive without a part resets
  to the defaults. Neither `sound` nor `sound_level` is written to `home.cbor` (the keyboard gets them over channel 9,
  `docs/contracts/sound/`).
* **IPC for the two sound switches** (`ipc.md`, sound contract R2): `Home` gains `"sound": bool, "sound_level": bool`;
  `home.set` accepts `"sound"?: bool, "sound_level"?: bool` (ill-typed → `-32602` `data.key`); `m80ctl home set` gains
  `--sound on|off` and `--sound-level on|off`; the IPC fixtures carry both members true.
* **The layout seam** for media-host ("Seams" H2): a watch of the current layout.
* **Stat keys the stream must carry**: the keys of the strips (H2's `stat_keys()`), for the stats layout contract
  (request G2).
* Registering the `home` provider changes the list of section providers: the wave-2 seam test's exact lists
  (`host/tests/seams.rs`) must already be subset checks (the gaps1 contract's pre-commit S6 does that).

## The app (home-ui)

A **"Home screen"** panel contributed to the Appearance page through the UI panel slot (`docs/contracts/imaging/`
"Seams this contract uses"; slot `appearance`, order 200), the author's layout (decision H9), built from existing
desktop components (`design/components/desktop/`: panel, list rows, switch, segmented control, field select, button):

* Panel head "Home screen" with the fixed note "<Computer> only" (per computer, like Quick Actions; `profile.get`
  `name`, "This computer only" when unknown).
* Row "Media" with a switch (`home.set {"media"}`) and a caption: on — "What plays on this computer shows on Home. Track
  titles go only to the keyboard."; off — "Nothing about media is read or sent." The media capability itself is shown by
  the media panel (media contract).
* Row "Clock" with a segmented control "24-hour" / "12-hour", reading and writing the keyboard's setting
  (`settings.get` / `settings.set {"key": "clock.h12"}`, `docs/contracts/clock/`; not part of `home.set`), with the
  note "Set on the keyboard, for every computer" (copy proposed, clock contract C-D5).
* "Strips": one row per strip with three selects of the six stat keys (labels from `stat_keys`), "Move up", "Move down",
  "Remove"; "Add strip" (disabled at three, tooltip "Home has room for three strips."). Each change sends the whole list
  (`home.set {"widgets"}`). A note: "While media plays, only the first strip shows."
* `home` notifications update the panel without a reload. No colour literal in `src/features/home/**`.

## Seams

Stubs are committed by the maintainer with the scaffold, before the lanes branch; the owning lane keeps the
signatures (`docs/contracts/README.md` "Seams between lanes").

### H1. Widget registry (owner **home-fw**; consumer media-fw; later strip kinds and plugins)

`firmware/components/home/include/home_widget.h` (the consumer component `REQUIRES home` and is linked whole-archive):

```c
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "lvgl.h"
#include "m80_reg.h"

#define HOME_PANEL_W 448
#define HOME_LARGE_H 220   /* media; 188 transport only */
#define HOME_STRIP_H 84

typedef struct {
    bool on_image;          /* the background is an image: draw with UI_IMAGE_* (theme: accent, on-accent, ok, bar style) */
} home_look_t;

typedef struct home_widget {
    struct home_widget *next;   /* registry use */
    const char *id;             /* set by the macro */
    const char *kind;           /* "media" (pinned first, not a list entry), "stats", later kinds */
    /** LVGL task, every refresh: the panel height wanted now, 0 = not shown. entry/len: the widget's home.cbor map
     *  (valid during the call; NULL / 0 for media). */
    int (*height)(void *ctx, const uint8_t *entry, size_t len);
    /** LVGL task: changes when the widget must be rebuilt (another form); NULL = never. Content changes are the
     *  widget's own, in refresh(). */
    uint32_t (*layout_gen)(void *ctx);
    /** LVGL task: the artwork this widget wants behind Home while shown: true and its SHA-256 (/cache/media/<hex>);
     *  NULL or false = none (Home shows the wallpaper). Asked of the first widget only. */
    bool (*background)(void *ctx, uint8_t sha[32]);
    /** LVGL task: fill `panel` (HOME_PANEL_W x height, at its place; fill, rim and corners are home-fw's). */
    void (*build)(void *ctx, lv_obj_t *panel, const uint8_t *entry, size_t len, const home_look_t *look);
    /** LVGL task, every UI_REFRESH_MS while built: update inner boxes only. */
    void (*refresh)(void *ctx, const home_look_t *look);
    /** LVGL task: the panel and its children are about to be deleted. Optional. */
    void (*release)(void *ctx);
    void *ctx;
} home_widget_t;

/*   HOME_WIDGET(media_widget, .kind = "media", .height = mw_height, .layout_gen = mw_gen, .background = mw_bg,
 *               .build = mw_build, .refresh = mw_refresh, .release = mw_release);                            */
#define HOME_WIDGET(id_, ...)                                                                           \
    static home_widget_t home_widget_##id_;                                                            \
    M80_REG_CTOR(home_widget_##id_##_ctor) { home_widget_register(&home_widget_##id_); }               \
    static home_widget_t home_widget_##id_ = { .id = #id_, __VA_ARGS__ }

void home_widget_register(home_widget_t *w);

/** The active section's `media` (true for the defaults). Any task. */
bool home_media_enabled(void);
```

Rules: kinds are unique (a second registration of a kind is reported as a registry conflict and ignored); callbacks run
on the LVGL task with the LVGL lock held and must not block (a widget reads its data from its own thread-safe state).
**Stub**: the header; `home_widget_register` keeps the list; `home_media_enabled` returns true; the moved
`screen_home.c` (H1, unchanged) shows no widget; `dbg.home` SET `{"widget"}` / `{"close"}` works as specified above
(so media-fw tests its widget), GET reports `state` `idle` and the registered kinds in `widgets` with `y` 0.

### H2. The layout for media-host (owner **home-host**; consumer media-host; the stats layout contract)

`host/crates/m80d/src/features/home/layout.rs`, re-exported from the feature module:

```rust
/// One strip (v1: kind "stats").
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Widget { pub kind: String, pub keys: Vec<String> }

/// This computer's Home layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeLayout { pub media: bool, pub widgets: Vec<Widget>, pub sound: bool, pub sound_level: bool }

impl Default for HomeLayout { /* media true, no widgets, sound true, sound_level true */ }
// consumers build it with `..Default::default()`

impl HomeLayout {
    /// The distinct stat keys the strips show, in first-use order (e.g. ["cpu", "mem", "cpu_temp"]).
    pub fn stat_keys(&self) -> Vec<String>;
}

/// The current layout, updated on every change; None if the home feature is not part of this service.
pub fn layout(h: &crate::service::ServiceHandle) -> Option<tokio::sync::watch::Receiver<HomeLayout>>;
```

**Stub**: the types; the scaffolded `HomeFeature` holds a `watch::Sender<HomeLayout>` with the default and `layout(h)`
returns a receiver. media-host tests inject layouts through its own fake of the receiver.

### H3. Home corner item and its panel (owner **home-fw**; consumer sound-fw)

`firmware/components/home/include/home_corner.h` (the consumer component `REQUIRES home` and is linked
whole-archive):

```c
#pragma once
#include <stdbool.h>
#include <stdint.h>
#include "lvgl.h"
#include "m80_reg.h"
#include "home_widget.h"            /* home_look_t, HOME_PANEL_W */

/* The corner item's target, screen pixels, the same in both Home layouts (design sound-entry.md). */
#define HOME_CORNER_X 392
#define HOME_CORNER_Y 10
#define HOME_CORNER_W 72
#define HOME_CORNER_H 56
/* Nothing else of Home's enters x HOME_CORNER_CLEAR_X..463, y 10..65 (the target plus an 8 px gap). */
#define HOME_CORNER_CLEAR_X 384
/* While the corner item is visible, the idle layout's chip is cut with "..." at this width (centred: x 96..383). */
#define HOME_CHIP_IDLE_MAX_W_CORNER 288
/* The corner item's panel replaces every widget, from this y (x 16, HOME_PANEL_W wide). */
#define HOME_CORNER_PANEL_Y 132

typedef struct home_corner {
    struct home_corner *next;   /* registry use */
    const char *id;             /* set by the macro */
    /** LVGL task, every UI_REFRESH_MS: show the target now? Never shown in Home's no-computer state. */
    bool (*visible)(void *ctx);
    /** LVGL task: fill `target` (HOME_CORNER_W x HOME_CORNER_H at its place; transparent, clickable, LV_STATE_PRESSED
     *  while a finger is on it); at every build of Home's layout or look. */
    void (*build)(void *ctx, lv_obj_t *target, const home_look_t *look);
    /** LVGL task, every UI_REFRESH_MS while built: update inner parts only. */
    void (*refresh)(void *ctx, const home_look_t *look, bool panel_open);
    /** LVGL task: the target and its children are about to be deleted. Optional. */
    void (*release)(void *ctx);
    /** LVGL task, when the panel opens: its height (it must end by y 464). */
    int (*panel_height)(void *ctx);
    /** LVGL task: fill `panel` (HOME_PANEL_W x height at 16, HOME_CORNER_PANEL_Y; fill, rim, corners are home-fw's). */
    void (*panel_build)(void *ctx, lv_obj_t *panel, const home_look_t *look);
    /** LVGL task, every UI_REFRESH_MS while open: update inner boxes only. */
    void (*panel_refresh)(void *ctx, const home_look_t *look);
    /** LVGL task: the panel is closing; it and its children are about to be deleted. Optional. */
    void (*panel_release)(void *ctx);
    /** No touch on the panel for this long closes it (sound: UI_MOTION_SOUND_CLOSE_MS); 0 = never. */
    uint32_t panel_close_ms;
    void *ctx;
} home_corner_t;

/*   HOME_CORNER(sound_entry, .visible = se_visible, .build = se_build, .refresh = se_refresh,
 *               .panel_height = sp_height, .panel_build = sp_build, .panel_refresh = sp_refresh,
 *               .panel_release = sp_release, .panel_close_ms = UI_MOTION_SOUND_CLOSE_MS);           */
#define HOME_CORNER(id_, ...)                                                                          \
    static home_corner_t home_corner_##id_;                                                           \
    M80_REG_CTOR(home_corner_##id_##_ctor) { home_corner_register(&home_corner_##id_); }              \
    static home_corner_t home_corner_##id_ = { .id = #id_, __VA_ARGS__ }

void home_corner_register(home_corner_t *c);
/** The corner item's panel is open now. Any task. */
bool home_corner_panel_open(void);
/** Close the panel if it is open (one full repaint). LVGL task. */
void home_corner_panel_close(void);
```

Rules (normative for home-fw):
1. **One corner item** (a second registration is reported as a registry conflict and ignored). Callbacks run on the
   LVGL task with the LVGL lock held and must not block.
2. **The target** exists in the idle and widgets states while `visible()` is true, above every other Home object; never
   in the no-computer state. Showing or hiding it repaints the target only (and the idle chip, rule 3), never the
   layout. Pixel shift moves it with Home.
3. **Clear zone**: while the target is visible the idle chip is cut with "..." at 288 px (centred, it ends at x 384);
   nothing of Home's (chip, clock run, date line) enters x 384–463, y 10–65 in either layout.
4. **A tap** (press and release inside the target) opens the panel when it is closed and closes it when it is open.
5. **Open**: Home uses its widgets layout (an idle Home switches to it: compact clock, date line with the chip); no
   widget is built (their `release` is called) and the panel body is drawn at 16, 132, `HOME_PANEL_W` x
   `panel_height()`, with the widget-panel look of the current look (`color.surface` + `color.line`, or `image.panel`
   + `image.line`), then `panel_build`; the background stays what it was when the panel opened (a background change
   asked meanwhile applies at closing). One full repaint.
6. **While open**: every press, drag and release on the panel restarts the `panel_close_ms` timer; a press anywhere
   else on the screen (the target excepted, rule 4) closes the panel and is not delivered (no button presses, the pager
   does not move); `panel_refresh` and the minute clock keep running.
7. **Closes** on: a tap on the target; a press outside (rule 6); `panel_close_ms` without a touch; the display leaving
   ON (`power_core_state()`: dimming, off, ambient); the no-computer state; `visible()` false; Home no longer the page
   shown; `home_corner_panel_close()`. Closing calls `panel_release` and rebuilds the layout Home had, with its widgets
   and the current background, in one full repaint.
8. GET `dbg.home` gains `"corner": {"id": text, "visible": bool, "panel": bool} | null`.

**Stub** (maintainer, with the scaffold, in `firmware/components/home/`): the header; `home_corner_register` keeps the
item (conflicts as rule 1); `home_corner_panel_open` returns false; `home_corner_panel_close` does nothing; Home builds
no target (nothing observable changes). sound-fw tests its item through its own `dbg.sound` hooks.

### Seams this contract uses

| lane | calls | owned by | until that lane merges |
|---|---|---|---|
| home-fw | `imaging_bg_create`, `imaging_bg_request`, `imaging_bg_status`, `imaging_bg_commit`, `imaging_bg_on_image` (`imaging.h`) | imaging-fw (`docs/contracts/imaging/` S3) | the stub: every request FAILED, so Home lays out over `color.bg` |
| home-fw | `PROFILE_SECTION(home_section, .name = "home", …)`, `profile_active_name` (`profile.h`) | profiles-fw (merging in wave 2) | if not merged, its stub: the neutral activation only; other sections through `dbg.home_act` |
| home-fw | `appstate_linked`, `appstate_time_valid`, `appstate_get_stats`, `appstate_get_host_name`; theme tokens, `ui_font`, `UI_IMAGE_*` | built | — |
| home-fw | `stats_layout_interval_ms()` (`firmware/components/stats/include/stats_layout.h`, request G1) | gaps1-stats-fw | the stub returns 1000 (the stale time is then 3 s, as today) |
| home-host | `profile::sections(h)` (`SectionProvider`, `changed`), `crate::config::edit_section` | built | — |
| home-ui | the UI panel slot | maintainer (imaging contract) | in place before the lanes branch |
| home-ui | its own client method `homeComputerName()` → `profile.get` → `name` (null on any error) | — (IPC only) | — |

**Moving Home** (maintainer, with the scaffold, **in one commit with the gaps1 contract's pre-commit S3**, which moves
the Stats screen to `firmware/components/stats/`): `git mv firmware/components/ui/screen_home.c
firmware/components/home/screen_home.c` (unchanged, with `dbg.clock`); `firmware/components/ui/CMakeLists.txt` drops
`screen_home.c` from `SRCS` (`ui/test_host/host.mk` does not list it); `UI_ORDER_HOME` stays in `ui_screen.h`; the home
component's `CMakeLists.txt` is `m80_component(SRC_DIRS . INCLUDE_DIRS include REQUIRES ui appstate imaging profile
stats …)`. Nothing observable changes until home-fw replaces it; afterwards everything under `firmware/components/home/`
is home-fw's.

## Lanes and ownership

| lane | branch | may touch |
|---|---|---|
| firmware | `home-fw` | `firmware/components/home/**` (the Home screen, layouts, clock, date, chip, the widget registry, stacking, the stats strip, the section decoder — portable and host-tested in `test_host/` —, `dbg.home`, `dbg.home_act`), `tests/test_m80fw_home*.py`; and, because the design changes Home's look, only these Home expectations in existing tests: `tests/golden/m80fw_home.png`, `tests/golden/m80fw_home_paper.png`, the `date` and `link` entries of `LABEL_ROLES` and the two `('home', …)` rows in `tests/test_m80fw_type.py` (every such change listed in the lane's report) |
| service | `home-host` | `host/crates/m80d/src/features/home/**`, `host/crates/m80-ipc/src/api/home.rs`, `host/crates/m80ctl/src/cmd/home.rs`, `host/tests/home*.rs`, `host/docs/ipc/home.md`. No channel |
| ui | `home-ui` | `host/ui/src/features/home/**` (client + mock slice, the Home screen panel in the `appearance` slot) |
| integration | maintainer | this contract, the stubs H1 and H2, moving `screen_home.c` (with gaps1 S3), the profiles amendment (section `home`), `tests/crossstack/test_home.py`, the registry lines (`features/mod.rs`, `api/mod.rs`, `cmd/mod.rs`: `home,`) |

Registry lines and stubs: `tools/new-feature.sh home --lanes firmware,service,ui,crossstack` (no `--chan`), then the
stubs and the move, before the lanes branch. The whole wave's scaffold, in order: `docs/contracts/imaging/README.md`
"The Home wave's scaffold". Paths do not overlap with the imaging and media lanes or the Deck wave.

## Acceptance tests

Firmware (host tests under ASan/UBSan; emulator with an SD image, virtual time; `tests/test_m80fw_home*.py`):
* Section host tests: each `fixtures/section_*.json` `cbor_hex` decodes to its `decoded` (and `section_future.json` to
  its `device`); every row of "Reading" (empty file, truncated CBOR, an array at the top, 1025 bytes, `v` absent / 0 /
  2 / `"1"`, `media` `1`, `h12` `"yes"`, `widgets` a map, 9 entries, an entry `7`, a `kind` `3`, a `kind` `"timer"`,
  `keys` a text, 2 keys, 4 keys, a key `5`, a key `"net_up"`): never a crash, the result as the table says.
* Layout host tests (fake widgets with heights 0, 84, 188, 220): every row of the stacking table, including media and
  three strips → media plus the first strip; a 0 height takes no room; an unregistered kind takes no room.
* Strip formatting host tests: every case of `fixtures/strip_format.json`.
* Emulator: no computer → `dbg.home` `state` `none`, `bg` `none`, the large clock, chip `NO COMPUTER`; linked with the
  default section → `idle`; `dbg.home_act` with `section_strip.json` → `widgets`, one strip at y 132–216, the compact
  clock, the date line with the chip; values from STATS (`dbg.ui` keys of the strip); 3 s without STATS → muted values
  (with a test-build `stats_layout_interval_ms` of 5000: not before 15 s);
  15 s without a frame → `none`; with `section_three_strips.json` three strips at their y ranges and the time in the
  keyboard's format (`SET clock.h12 true`: `9:41`-style; the section's `h12` changes nothing); no TIME_SET since
  power-on → `--:--` in the large and in the compact time box, no date.
* Emulator, repaint: idle ↔ widgets and a widget set change each flush exactly one full frame (`repaints` + 1); a strip
  value change flushes only its value box (≤ 64 x 36 px area per value); the minute flushes only the clock box.
* Emulator, background: with imaging-fw merged and a wallpaper selected, Home draws over it with the on-image set
  (clock pixels `UI_IMAGE_TEXT`, panel pixels blended at 46 %); with the imaging stub every frame is the theme `bg`.
  A fake large widget (test build) that asks for artwork switches `bg` to `artwork` and changes background and layout in
  one flush.
* The media widget appears through the registry in its design positions (with media-fw merged; before that a test-build
  fake of kind `media`).
* Goldens of Home (`home-idle`, `home-none`, `home-two`, `home-noart`, `home-transport` states that need no media are
  taken by home-fw; the media ones at integration) in graphite and paper, reviewed against
  `design/reference/png/keyboard/`; the seam's audit (every filled area a theme token) on Home with no image.
* With a test-build corner item: the target at 392, 10 in both layouts and never in the no-computer state; the idle chip
  cut at 288 while it shows; a tap opens the panel (one full repaint, idle switches to the widgets layout, widgets
  released, background unchanged) and a second tap closes it (one full repaint, widgets back); a press outside closes
  and is not delivered (a media button under it is not pressed, the pager does not move); `panel_close_ms` without a
  touch closes, a touch on the panel restarts it; dimming, link loss and `visible()` false close it.
* `dbg.home` SET `{"widget": "stats", "entry": <hex of a stats entry>}` builds a strip on the layer top, `{"close"}`
  removes it; an unknown kind → ERR 4.

Service (`cargo test`):
* `build()` of the default state, of one strip and of `section_three_strips.json`'s state gives each fixture's `cbor_hex`
  byte for byte; `changed("home")` exactly when the bytes change.
* IPC: every `fixtures/ipc_home_*.json` (result or error); `home` notifications on subscribe and on change; a failed
  config write → `-32004`, nothing changed, no notification, no `changed`.
* Config: `[home]` with an unknown key, `media = 1`, a fourth widget, an unknown stat key → reported at load, defaults
  used; a restart keeps the state.
* Profile part: export → the state; `check_import` refuses an invalid part naming it and changes nothing; import without
  a part → defaults.
* `home.set {"sound": false}` notifies `home` and `layout(h)` with `sound` false; `home.cbor`'s bytes do not change.
* `layout(h)` receives every change; `stat_keys()` of `[cpu, mem, cpu_temp]`, `[mem, cpu, gpu]` is `[cpu, mem, cpu_temp,
  gpu]`.

UI (vitest, mock client answering with `fixtures/ipc_home_*.json`):
* The Home screen panel is unchanged by the sound switches; they are the Sound panel's (sound contract).
* The Home screen panel renders in the `appearance` slot at order 200 with the fixed "<Computer> only" note; the Media
  switch sends `home.set {"media"}`; the Clock control `settings.set {"key": "clock.h12"}`; strip selects list the six keys by
  label; Add strip is disabled at three; Move up / down / Remove send the whole list; a `-32602` with `data.key` marks the
  offending select; `home` notifications update the panel.

## Cross-stack scenario (integration)

`tests/crossstack/test_home.py`, with profiles merged: `m80ctl home set --strip cpu,mem,cpu_temp` → after the profile
sync the emulated `dbg.home` reports one strip and Home's frame shows CPU, MEM and TEMP values from m80d's STATS;
`m80ctl set clock.h12 true` → `dbg.clock` shows the 12-hour form; `m80ctl home set --media off` → `media.get`
`enabled` false (media contract) and no media widget; a second m80d (another `host_id`) with no strips handshaking with
the same device → its profile's Home has none; the first one again → the strip returns.

## Requests to other contracts

* **Profiles (`docs/contracts/profiles/README.md` "Sections")**: add the row
  `| \`home\` | home contract (\`docs/contracts/home/\`, "The profile section \`home.cbor\`") | 1024 bytes | Home wave |`.
* **G1 — the gaps1 contract (`docs/contracts/gaps1/`, "Rows 10 and 11", lane gaps1-stats-fw)**: a public accessor in the
  stats component, `firmware/components/stats/include/stats_layout.h`:
  `uint32_t stats_layout_interval_ms(void); /* the active layout's interval_ms (1000 for the default); any task */`, so
  Home's strips go stale on the same rule as the Stats screen. Its stub (returning 1000) is committed with gaps1's S3 and
  this contract's move of Home, in the same commit.
* **G2 — the same contract**: keep SUBSCRIBE without `keys` (as written), or, if it ever names keys, include every key
  the Home strips need (`home::layout(h)` → `HomeLayout::stat_keys()`, mapped to STATS keys as "Stats strip" says).
* **Core UI files (maintainer)**: the UI panel slot (imaging contract) carries this contract's panel.
* **Design system**: the Home screen panel on Appearance (decision H9) and the 12/24-hour control (now the keyboard's
  `clock.h12`: clock contract C-D5).

## Open points

1. **Syncing on Home** (H7): "SYNCING <NAME>" and the sync bar need a profile-component seam on the device (e.g.
   `bool profile_syncing(void)` and a byte count); the bar also needs the total, which the device does not know.
2. **More widget kinds** (timer, next event, a row of quick actions, plugin strips): the registry and the section already
   take them; their contracts define their entries.
3. **Names and titles the keyboard cannot draw** (GAPS row 28): the chip keeps bytes it cannot draw, like settings-device.
4. The design's "Time unknown" (time not drawn) is kept; a keyboard time source of its own is a later question.
