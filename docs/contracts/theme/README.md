# Contract: theming

> **Accepted with changes** (2026-11-13; see "Review record"). Written by the design-system
> work. Nothing here is built yet.

## Review record

Reviewed on 2026-11-13 and **accepted with changes**, all folded into this
text. Decided:
1. **Theme seam**: built first by the maintainer as its own lane (runtime token table indexed by `UI_TK_*`,
   apply call with one full repaint, explicit styling of every built-in widget, the UI-shell root hook, the
   fixed ambient colours in `protect`). `theme-fw` owns only `firmware/components/theme/**` and its tests.
2. **Several themes on the keyboard**: the five built-in themes are compiled into the firmware
   (`UI_BUILTIN_THEMES[]`, Graphite first); user themes travel in the optional section key `alt` (at most 8).
   A pick on the keyboard applies at once and is reported through the maintainer's
   settings-changed-on-keyboard contract; the service stays the source of truth.
3. **Wallpapers**: content-addressed cache `/cache/wallpapers/<sha256 hex>`, cleaned by the firmware. Wallpaper
   management IPC and the image pipeline move to the maintainer's imaging/wallpaper contract.
4. **Deck**: the `hue` amendment is accepted (plus an optional ACK `"reason"`); the maintainer applies it and
   points the Deck icon format at "Image files" below.
5. `dbg.theme`, and fixed colours for safe mode and the ambient clock, accepted.
6. Desktop CSS and sidebar accepted in principle (after the owner approves the desktop half); settings changed
   on the keyboard, media and Home widgets are maintainer contracts; scope lives in `theme.set`, as in power.

Changed in this pass: `theme.cbor` colours are little-endian; `theme.delete` added; theme sources carry
`"format": 1`; the reference matches colours and ids exactly; global scope per service install is accepted for
v1; generated fixture families for `alt`, invalid sources and images, and hand-written IPC fixtures; font sizes
are estimates until measured.

Second pass (maintainer, 2026-11-13): the `theme.cbor` limit is raised from 4096 to 8192 bytes; a built-in
theme picked on the keyboard with no computer attached is stored in NVS for the neutral profile; a source `name`
is capped at 48 bytes of UTF-8; the keyboard Settings page that hosts the picker belongs to the maintainer's
settings contract.

Third pass (maintainer, wave 2, 2026-11-13; the theme seam is built, `docs/EXTENDING.md` "Theme seam"):
1. **Wave 2 builds theme together with profiles**, six lanes in parallel; the seams between them are named,
   owned and stubbed in `docs/contracts/profiles/README.md` "Seams" (request 7, now decided) and
   `docs/contracts/settings-device/README.md` "Seams" (the keyboard Settings page and the report of a pick,
   request 8). "Seams this contract uses" below lists what each theme lane calls.
2. **`dbg.theme`** also returns `scheme` and `repaints`; a test apply with `SET dbg.theme` reports `source`
   `pick`; theme-fw supplies the provenance keys by defining the seam's weak `ui_theme_dbg_provenance()` and
   does **not** register `dbg.theme` itself.
3. The "poison theme" acceptance test is replaced by the seam's audit "every filled area is a theme token".
4. theme-fw's emulator tests are `tests/test_m80fw_theme_fw*.py`; the seam owns `tests/test_m80fw_theme_seam*.py`.
5. **Fonts** and the `typeface` switch are delivered by the separate lane `fonts-fw` (in progress): requests 4 and
   9 are decided and leave "Still requested".
6. **Wallpapers**: theme-fw parses and validates the wallpaper keys, selects and rotates and reports `wp`;
   drawing a wallpaper on Home, and producing image files on the computer, belong to the later imaging contract.
   Until it exists Home draws the theme's plain background ("Wallpaper keys").
7. The profile part of the theme for `profile.export` / `profile.import` is defined ("Profile part").

Still open after the third pass: the imaging/wallpaper contract (later wave), measured font sizes (fonts-fw), the
desktop requests 5 and 6 (after the owner's approval), and "Open points" (more than six themes on the keyboard's Theme page is decided: paging, see there).

---

Behaviour and rationale: `design/SPEC.md` §6 (normative for behaviour; this directory is normative for
interfaces). Feature id: `theme`. Device channel: **none**. The theme reaches the device as the profile section
`theme.cbor`, delivered by the profiles feature (`docs/contracts/profiles/`, channel 7) like `deck.cbor`. The
five built-in themes are compiled into the firmware from `firmware/components/ui/include/ui_tokens.h`
(`UI_BUILTIN_THEMES[]`, Graphite first as the default), which `tools/gen_tokens.py` generates. Service ↔ UI:
`ipc.md`. Fixtures: `fixtures/` (see `fixtures/README.md`).

Depends on: the theme seam (built), profiles (section activation in the firmware, section providers in the
service; `docs/contracts/profiles/` "Seams", stubbed before the lanes branch), settings-device (the keyboard
Settings page's row registry and the report of a pick; `docs/contracts/settings-device/` "Seams", stubbed), the
power feature's `power_core_state()` (built), fonts-fw (fonts and `typeface`, in progress), and later the imaging
contract (wallpaper drawing and uploads). The Deck contract depends on this one for the hue index and the image
file format.

A theme is data: 49 colours and four switches. It cannot change layout, spacing, type sizes, fonts or images.
Theme sources (JSON) are resolved and validated **on the computer** into a flat resolved theme, which is then
(a) encoded as `theme.cbor` into this computer's profile and applied by the device, and (b) applied to the
desktop app as CSS variables. The keyboard never mixes, derives or validates a colour: it reads RGB565 words.

## Lanes and ownership

| lane | branch | may touch |
|---|---|---|
| firmware | `theme-fw` | `firmware/components/theme/**` (new component: `theme.cbor` decoder with every fallback below — portable, host-tested in its `test_host/` —; the `PROFILE_SECTION` consumer that applies the theme on every activation through the theme seam; switch values; the built-in and `alt` theme list; the keyboard **Theme row and its sub-page** (theme cards, the picker) contributed to the Settings page with `SD_ROW`; the `theme` report key (`SD_KEY`) and the no-computer rules; the neutral-profile theme id in NVS; wallpaper key validation, selection, rotation, `wp` and cache clean-up — no drawing; the image-file header check; the `dbg.theme` provenance through `ui_theme_dbg_provenance()`; the test hook `dbg.theme_act`), `tests/test_m80fw_theme_fw*.py` |
| service | `theme-host` | `host/crates/m80d/src/features/theme/**` (resolver, validator, section encoder, theme store, scope slots, the `theme` `SectionProvider` with its profile part, the `theme` `DeviceSettingHandler`), `host/crates/m80-ipc/src/api/theme.rs`, `host/crates/m80ctl/src/cmd/theme.rs`, `host/tests/theme*.rs`, `host/docs/ipc/theme.md`. No channel, so no m80-proto or m80-sim module. |
| ui | `theme-ui` | `host/ui/src/features/theme/**` (client + mock slice, the runtime theme applier as the feature's `root` (the UI shell root hook, "Seams this contract uses"), route `appearance` (order 100 until the sidebar change): theme cards, scope control with this computer's name from its own client method `themeProfileName()` (`profile.get` → `name`, null on any error), import, export and delete with validation messages). The theme editor (SPEC §6.5) is a later lane. |
| design | `design-system` (design system) | `design/**`, `tools/gen_tokens.py`, `tools/test.d/21-design-tokens.sh`, and the generated files `firmware/components/ui/include/ui_tokens.h`, `host/ui/src/styles/tokens.css`, and in `docs/contracts/theme/fixtures/` every `source_`, `resolved_`, `section_`, `invalid_` and `image_` file. Lanes read these and **never hand-edit a generated file**: a token change is made in `design/tokens/` and regenerated with `tools/gen_tokens.py`; suite "design tokens" (`--check`) fails on any stale or hand-edited output. |
| integration | maintainer | the contract itself (including the hand-written `fixtures/ipc_theme_*.json`), the theme seam (built), `tests/crossstack/test_theme.py`, the registry lines, the amendments listed below |

Registry lines (m80d `features/mod.rs`, m80-ipc `api/mod.rs`, m80ctl `cmd/mod.rs`) are added once by
`tools/new-feature.sh theme --lanes firmware,service,ui,crossstack` (no `--chan`; the contract already exists)
before the lanes branch, after the profiles and settings-device scaffolds and their seam stubs, which the theme
lanes compile against. The firmware and the UI discover their parts without registry edits
(`docs/EXTENDING.md`).

## Seams this contract uses

| lane | calls | owned by | until that lane merges |
|---|---|---|---|
| theme-fw | `ui_theme_apply`, `ui_theme_apply_builtin`, `ui_theme_builtin`, `ui_theme_current`, `UI_ON_THEME`, and defines `ui_theme_dbg_provenance()` (`ui_theme.h`) | theme seam (built) | — |
| theme-fw | `PROFILE_SECTION(theme_section, .name = "theme", .max_bytes = 8192, …)` with `on_activate` and `on_store_changed`; `profile_each_section("theme", …)` for wallpaper clean-up (`profile.h`) | profiles-fw | the stub delivers only the boot (neutral) activation; every other source is tested through `dbg.theme_act` |
| theme-fw | `SD_ROW` (the Theme row with its sub-page), `SD_KEY(theme_key, .key = "theme", …)`, `sd_changed`, `sd_pending`, `sd_attached`, `sd_toast` (`sd_rows.h`, `settings_device.h`) | settings-device-fw | the stub shows no page and `sd_changed` returns false (no computer attached), so the no-computer rules are testable at once; the picker sub-page opens with `SET dbg.settings {"open": "<Theme row id>"}` (the stub builds it full screen) |
| theme-fw | `power_core_state()` (`power_core.h`) for rotation while ON or DIM | power (built) | — |
| theme-host | `profile::sections(h)` → `ProfileSections::register` / `changed`; implements `SectionProvider` (`build`, `export`, `check_import`, `apply_import`) | profiles-host | the stub stores the registration; tests call the provider's methods directly |
| theme-host | `settings_device::device_settings(h)` → `DeviceSettings::register`; implements `DeviceSettingHandler` for the key `theme` | settings-device-host | the stub stores the registration; tests call `apply` directly |
| theme-ui | its own client method `themeProfileName()` → `profile.get` | — (IPC only) | `profile.get` answers `{}` (scaffold): the pill reads "This computer only" |
| theme-ui | the **UI shell root hook**: an optional manifest field `root?: ComponentType` in `host/ui/src/features/feature.ts`, every feature's `root` rendered once inside the service provider for the app's lifetime (`host/ui/src/App.tsx`); the theme applier is theme-ui's `root` | maintainer (core UI files) — **built** by the maintainer's wave-2 scaffold (decided 2026-11-13) | in place before the lanes branch (a feature without `root` is unaffected) |

**`dbg.theme_act`** (theme-fw's test hook, control SET, any build): `{"source": "neutral" | "cache" | "sync",
"path": text | null}` calls theme-fw's own `on_activate` exactly as the profile component would, with the file at
`path` on the card as the section (status ABSENT for null or a missing file, TOO_LARGE above 8192 bytes,
UNREADABLE on an I/O error) and the source given; ERR 2 naming the key for anything else. It lets theme-fw's
emulator tests cover every activation without the profile feature.

## Acceptance tests

Firmware (host tests under ASan/UBSan; emulator with an SD image, virtual time; assert on `dbg.theme` and the
panel model's frame output; files `tests/test_m80fw_theme_fw*.py`):
* Each `fixtures/section_<id>.json` decodes to its `id`, `scheme`, four switch indexes and 49 little-endian
  RGB565 words equal to the `resolved_<id>.json` colours converted with the snap formula below, in `COLOR_KEYS`
  order. `section_alt_example.json` decodes to its `decoded` value, `alt` entries included.
* The colours and switches of every `UI_BUILTIN_THEMES[]` entry equal the decoded `section_<id>.json` of the
  same id; entry 0 is Graphite (compiled built-ins and fixtures cannot drift).
* Every row of "Device behaviour when reading the section", as host tests: empty file, truncated CBOR, top level
  not a map, 8193 bytes, `v` absent / 0 / 2 / `"1"`, `c` absent / a text string / 0, 90, 97, 98, 128 and 200
  bytes, `sw` absent / 3 entries / 6 entries / an entry 7 / an entry `"x"`, `scheme` 5, unknown top-level keys,
  `wp` with a 31-byte entry and with 70 entries; `alt` not an array, an entry that is not a map, entries without
  `id`, `name` or `c`, a 49-byte `name`, a duplicated id, 9 entries. Never a crash; the result is what the table
  says. The activation statuses map as "Applying a theme on the device" says (NONE, ABSENT, PRESENT, TOO_LARGE,
  UNREADABLE).
* Image header host tests from `fixtures/image_fmt0.json`, `image_fmt1.json`, `image_fmt2.json`: `hex` decodes
  to `w`, `h`, `fmt` and the pixel values `rgb888` and `alpha`; wrong magic, wrong size, fmt 3, `w` 0 and `w` 481
  are rejected.
* Emulator, through `dbg.theme_act`: with nothing stored in NVS, no SD card, the neutral profile, and a profile
  without `theme.cbor` each give the default theme (`dbg.theme` `source` `default`, `id` `graphite`); a section
  holding `section_paper` gives paper for `cache` and for `sync` (`source` `section`, `colors` 49); switching from
  that to a profile without a section returns to the default theme; a malformed section gives the default theme
  with `why` `malformed`, and the device keeps running with the link up.
* `dbg.theme` carries `scheme` and `repaints` from the seam and the six provenance keys from theme-fw; after
  `SET dbg.theme {"id": "slate"}` it reports `source` `pick`, `why` null, `id` `slate`.
* Picker (the Theme sub-page, opened with `SET dbg.settings {"open": …}`, full screen from the stub until
  settings-device merges, inside the Settings page afterwards): with no SD card and no computer it lists the five built-ins, and picking one applies it with one full
  repaint (`dbg.theme` `source` `pick`); with `section_alt_example` active its two `alt` themes follow the
  built-ins; the active theme is ringed.
* Neutral-profile theme: with no computer attached, picking slate and restarting starts in slate (`dbg.theme`
  `id` `slate`, `stored` `slate`); a stored id that is not a built-in (written by the test through a test-build
  hook) starts in graphite (`stored` reports the unknown id); picking an `alt` theme with no computer attached
  (`section_alt_example` active, no link) applies it but leaves `stored` unchanged, and after a restart it is not
  in effect.
* With a computer attached (host tests with fakes of `sd_changed` returning true and `sd_pending`): a pick leaves
  `stored` unchanged and calls `sd_changed("theme")`; the key's `encode` writes the picked id; while pending an
  activation is held back; `rejected` applies the held-back activation (or the current one again); `ok` with a
  held-back activation of the picked id applies it (`source` `section`), with another id keeps the pick; `dropped`
  applies the held-back activation; nothing is ever stored in NVS on these paths. (The toast itself is
  settings-device's; it is checked at integration.)
* Applying a section or a pick that changes any token flushes exactly one full-frame redraw; re-applying an
  identical theme flushes none.
* Goldens of Home, Stats and the Theme sub-page (opened with `dbg.settings`; full screen from the stub, so the
  goldens are retaken inside the Settings page at integration) (and Deck once `deck-fw` is merged) in graphite
  (no section) and paper (section from the fixture), stored with the lane's tests and reviewed against
  `design/reference/png/keyboard/`. Goldens depend on the fonts: take them after `fonts-fw` has merged, or retake
  them then.
* Explicit styling, the seam's audit (`check_all_filled_areas_are_tokens` in `tests/test_m80fw_theme_seam.py`):
  every filled area of every frame of Home, Stats, the dock and the Theme sub-page (and Deck) is one of the active
  theme's token colours, in graphite and in paper; theme cards are checked against their own theme's tokens. (The
  rest of the Settings page is settings-device-fw's audit.)
* The safe-mode screen and the ambient clock render identical pixels with paper active, with graphite active
  and with no SD card.
* Pixel shift at offset (3, 3): every revealed edge pixel equals the active theme's `bg` (graphite and paper).
* Wallpaper: `dbg.theme` `wp` starts at the first usable entry, advances once per `wp_rotate_s` of virtual time
  while `power_core_state()` is ON or DIM, skips missing or invalid images, never advances with `wp_rotate_s` 0,
  treats 1–59 as 60, and is null with no usable entry; Home shows the theme's plain `bg` whatever `wp` says (no
  frame changes when the index advances); files in `/cache/wallpapers/` that no cached profile references are
  removed after a COMMIT or FORGET (`on_store_changed`; host tests with a fake `profile_each_section`).

Service (`cargo test`; against `m80-sim` where a device is involved):
* Resolver conformance: for each of the five ids, `fixtures/source_<id>.json` resolves to a value equal to
  `resolved_<id>.json` (compared as JSON values) and encodes to `section_<id>.json` `cbor_hex` byte for byte;
  encoding the themes in `section_alt_example.json` `decoded` gives its `cbor_hex` byte for byte.
* The embedded built-in sources (`design/tokens/themes/<id>.json`) equal `fixtures/source_<id>.json`.
* Every `fixtures/invalid_<case>.json`: a `findings` case resolves and validates to exactly those findings
  (same rules and keys, same order); an `error` case is rejected by the structural check naming `error.key`.
  Further structural cases: each required member missing, unknown members at each level, malformed colours
  (`#F1F2F4`, `#fff`, `#ff5f5`, `"#ffffff\n"`, `255`, `null`), `format` absent / 2 / `"1"`, bad ids
  (`Graphite`, `""`, 33 characters, `"graphite\n"`), a blank `name`, a `name` of 49 bytes (e.g. 24 two-byte
  characters plus one ASCII letter), a duplicated member in an imported file →
  one `source` problem naming the member; nothing stored.
* IPC: for every `fixtures/ipc_theme_*.json` with `params` and `result`, the call with those `params` against a
  service holding the fixture's themes returns a value equal to `result`; `ipc_theme_delete_builtin_error.json`
  gives that `error`; `ipc_theme_notification.json` is the `active` notification after `ipc_theme_set.json`.
  The resolved themes embedded in these files equal `resolved_<id>.json` for the built-ins.
* Built-ins can be neither replaced nor deleted; deleting the active user theme falls back to graphite; `theme`
  notifications on change and on subscribe.
* Scope as in power: `theme.set {"id": "paper", "scope": "this_computer"}` changes the effective theme and
  leaves the global slot; `theme.set {"scope": "global"}` restores the global slot's theme; slots and scope
  survive a service restart.
* Section provider (called directly): with no user theme and `<id>` effective, `build()` returns exactly the bytes
  of `section_<id>.json` (no assets); with user themes, the encoding of the effective theme with them in `alt`
  (by id, the first 8); with more than 8, the ninth is left out and reported `on_keyboard` false; `theme.set`,
  `theme.import` and `theme.delete` each call `changed("theme")` exactly when the section bytes change (setting
  the effective theme again does not); registration happens at start through `profile::sections`. A failed config
  write → `-32004`, nothing changed, no notification, no `changed`.
* Profile part: `export()` gives `docs/contracts/profiles/fixtures/archive_example.json` `parts.theme` for the state
  "dusk in the this-computer scope"; `check_import` refuses a part with an invalid user theme, an unknown member or
  a bad scope and changes nothing; `apply_import` of that part, then of none, gives the states "Profile part"
  describes.
* Keyboard picks (the `theme` `DeviceSettingHandler`, `apply` called directly): `"paper"` acts exactly like
  `theme.set {"id": "paper"}` on the active scope (slot, notification, `changed`); an unknown id is a rejection
  with reason `unknown theme`, a stored theme that fails validation `theme needs fixing`, a value that is not a
  text `not a theme id`; nothing changes on a rejection. *Amended on 2026-11-15 (design hand-off,
  `design/foundations/wording.md` "Toast reasons (keyboard)"; built by the follow-up lane `wording-host`):* a value
  that is not a text is rejected with **`unknown theme`** too (the design's reasons for Theme are `unknown theme`,
  `theme needs fixing`, `could not save`, `not accepted`, `no reply`, `not supported`); `not a theme id` is no longer
  sent.

UI (vitest, mock client answering with the `ipc_theme_*.json` results):
* Applying a theme sets all 49 custom properties `--m80-<key>` on `document.documentElement` to the
  `colors` of `resolved_graphite.json` and `resolved_paper.json` respectively, and the attributes
  `data-theme`, `data-tile`, `data-radius`, `data-bar`, `data-typeface` from `id` and `switches`.
* Service down (mock): the app renders with the built-in default — no inline `--m80-*` property, and the switch
  attributes are absent or carry graphite's values — and shows the app's usual service-down state.
* `ipc_theme_notification.json` delivered as a `theme` notification updates the variables without a reload.
* Appearance page from `ipc_theme_list.json`: built-ins first, the active one marked; choosing a theme calls
  `theme.set {"id"}`; the scope control (a menu: "All computers" / "<this computer> only", naming this computer
  from `themeProfileName()`, "This computer only" when null) changes only the view and calls nothing; the scope is
  written by the first theme chosen in the "<this computer> only" view (`theme.set {"id", "scope":
  "this_computer"}`) and by "Use all computers" (`theme.set {"scope": "global"}`), as in the owner-approved design
  (`design/screens/desktop/appearance.md`); built-ins offer export only, user themes also delete
  (`theme.delete`); `ipc_theme_validate_invalid.json` and a rejected import show every problem's `message` and
  `keys`; a user theme with `on_keyboard` false reads "Not on the keyboard".
* No colour literal in `src/features/theme/**` outside test fixtures.

Design (suite "design tokens", from Task 1): pytest over `design/tools/tests`, `tools/gen_tokens.py --check`,
`--lint`.

Cross-stack (integration, once profiles and settings-device are merged): `m80ctl theme set paper` → after the
profile sync the emulated device's `dbg.theme` reports `paper` with `source` `section`; `m80ctl theme set graphite`
→ back; a service restart keeps the choice; a pick of slate on the emulated keyboard's Theme page with m80d
attached → `theme.get` reports `slate` in the active scope, the section syncs back, and `dbg.theme` ends with
`source` `section`, `id` `slate`, `stored` unchanged; a pick of an id the service lacks (a cached `alt` theme
deleted on the desktop while the keyboard was away) → the toast "Theme failed: unknown theme" and the section's
theme again; the Settings page goldens and audit with the Theme sub-page inside it.

## Tokens

### Colour keys (`COLOR_KEYS`)

A colour's **token id** is its index in this list. The list is append-only: tokens are added at the end, never
inserted, renamed or removed; at most 64 ever (SPEC §6.1).

| id | key | id | key | id | key |
|---|---|---|---|---|---|
| 0 | `bg` | 6 | `line` | 12 | `accent` |
| 1 | `bg-app` | 7 | `track` | 13 | `on-accent` |
| 2 | `bg-side` | 8 | `text` | 14 | `ok` |
| 3 | `surface` | 9 | `text-2` | 15 | `warn` |
| 4 | `surface-2` | 10 | `muted` | 16 | `error` |
| 5 | `raise` | 11 | `off` | | |

Then, for hue index `h` = 1..8 with name `<n>` (table below): `13+4h` `hue-<n>`, `14+4h` `hue-<n>-fill`,
`15+4h` `hue-<n>-edge`, `16+4h` `hue-<n>-on` (red 17–20, orange 21–24, … pink 45–48). 49 tokens.

Names in code: C `UI_TK_<KEY>` (upper case, `-` → `_`; `UI_TK_HUE_RED_FILL` = 18, `UI_TK_COUNT` = 49), CSS
`--m80-<key>` (`--m80-hue-red-fill`). `bg-app` and `bg-side` are used only by the desktop app; the keyboard
receives and ignores them.

### Hue index

Quick Actions buttons, stat rows and sidebar items store a hue **index**, never a colour, so a theme change
recolours them (SPEC §6.3). Every consumer treats an index above 8 as 0.

| index | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 |
|---|---|---|---|---|---|---|---|---|---|
| name | neutral | red | orange | yellow | green | teal | blue | purple | pink |

Index `h` ≥ 1 selects the four tokens `hue-<name>`, `hue-<name>-fill`, `hue-<name>-edge`, `hue-<name>-on`
(ids `13+4h` … `16+4h`). Index 0 (neutral) has no tokens of its own: `core.json` `hue-neutral` maps its four
parts to existing tokens — `hue-neutral` = `text-2`, `hue-neutral-fill` = `raise`, `hue-neutral-edge` = `line`,
`hue-neutral-on` = `bg` (C `UI_TK_HUE_NEUTRAL*`, CSS `--m80-hue-neutral*` as aliases). These aliases are not
entries of `COLOR_KEYS` and are not carried in `theme.cbor`; validation checks them like the other hues.

Roles: `hue-<n>` = icon, glyph and bar colour, and the background of a solid block (a toggle that is on);
`hue-<n>-fill` = tinted tile background (tile style `tinted`); `hue-<n>-edge` = tinted tile border;
`hue-<n>-on` = content placed on a solid `hue-<n>` block. Which state uses which token is fixed by the
component specs in `design/components/keyboard/`.

### Switches

| switch | values (wire index) | default | where in `theme.cbor` |
|---|---|---|---|
| `tile-style` | `glyph` 0, `tinted` 1 | `tinted` | `sw[0]` |
| `radius` | `sharp` 0, `soft` 1, `round` 2 | `soft` | `sw[1]` |
| `bar-style` | `segmented` 0, `solid` 1 | `segmented` | `sw[2]` |
| `typeface` | `geist` 0, `alexandria` 1 | `geist` | `sw[3]` |
| `scheme` | `dark` 0, `light` 1 | `dark` | `scheme` |

Defaults are Graphite's values (`UI_THEME_DEFAULT_*` in `ui_tokens.h`). Value lists are append-only. The theme
carries the radius **set name** only; the px values of each set are core tokens (`design/tokens/core.json`
`radius`, `radius-desktop`). `typeface` chooses between two compiled-in families for words; numerals are Geist
Mono in every theme (SPEC §6.8, §7).

## Theme source (JSON)

What people and the app write, import and export; one JSON object. The built-in sources are
`design/tokens/themes/<id>.json` (copies: `fixtures/source_<id>.json`). Members, all required unless marked:

| member | type | rule |
|---|---|---|
| `format` | uint | `1`. Absent, or any other value, is a structural error naming `format`. Changes only for an incompatible change to the source. |
| `id` | text | matches `[a-z][a-z0-9-]{0,31}` exactly (1–32 characters, starts with a letter) |
| `name` | text | not empty, not only whitespace, at most 48 bytes of UTF-8 (the same cap as `alt` names); otherwise a structural error naming `name` |
| `scheme` | text | `dark` \| `light` |
| `switches` | object | exactly `tile-style`, `radius`, `bar-style`, `typeface`, each one of its values above |
| `neutrals` | object | exactly the 12 keys `bg`, `bg-app`, `bg-side`, `surface`, `surface-2`, `raise`, `line`, `track`, `text`, `text-2`, `muted`, `off`; each a colour |
| `accent`, `on-accent` | colour | |
| `status` | object | exactly `ok`, `warn`, `error`; each a colour |
| `hues` | object | exactly `red`, `orange`, `yellow`, `green`, `teal`, `blue`, `purple`, `pink`; each a colour |
| `overrides` (optional) | object | keys: any of the 49 `COLOR_KEYS`; each a colour |
| `default-wallpaper` (optional) | text \| null | a non-empty string (the name of a starter wallpaper; its use is defined by the imaging/wallpaper contract), or null |

A **colour** is a JSON string of exactly 7 characters, `#` and six lowercase hex digits (`#ffb02e`). `#FFB02E`,
`#fff`, `ffb02e`, `"#ffb02e\n"` and non-strings are errors. Any member not listed, at any level, is an error;
so is a member name that occurs twice in one object of an imported file. A source with any such problem is
rejected as a whole: no partial theme is ever produced.

## Resolution (normative)

Input: a source that passed every rule above. Output: the resolved theme. Implementations must reproduce the
reference (`design/tools/m80design/resolve.py`, `color.py`) exactly; `fixtures/` is the conformance test:
`source_<id>.json` must resolve to `resolved_<id>.json` and encode to `section_<id>.json`'s `cbor_hex`, and every
`invalid_<case>.json` must give its findings or error.

1. Parse every colour into `(r, g, b)`, 8-bit integers.
2. Start the table: the 12 neutrals, `accent`, `on-accent`, `ok`/`warn`/`error` from `status`, and
   `hue-<n>` = `hues.<n>`.
3. Derive, for each hue `n`, with `H` = `hues.<n>`, `S` = `neutrals.surface`, `B` = `neutrals.bg`,
   `T` = `neutrals.text` (all as written in the source):
   * `hue-<n>-fill` = `mix(H, S, 19)`, `hue-<n>-edge` = `mix(H, S, 36)`, where per channel
     `mix(a, b, p) = (a·p + b·(100 − p) + 50) div 100` (integer division: `p` percent of `a` into `b`, rounded
     half up; the same as CSS `color-mix(in srgb, …)`).
   * `hue-<n>-on` = `T` if `contrast(T, H) > contrast(B, H)`, else `B` (strictly greater; a tie gives `B`).
4. Apply `overrides`: for each member `k`, the table's `k` = its value. Overrides replace values after step 3;
   nothing is re-derived (overriding `surface` changes no `-fill`, overriding `bg` changes no `-on`).
5. Snap all 49 colours to RGB565 and expand back to 8 bits:
   `r5 = (62·r + 255) div 510`, `g6 = (126·g + 255) div 510`, `b5 = (62·b + 255) div 510` (that is,
   `round(v·31/255)` and `round(v·63/255)`; no 8-bit value is a tie);
   `r8 = (r5 << 3) | (r5 >> 2)`, `g8 = (g6 << 2) | (g6 >> 4)`, `b8 = (b5 << 3) | (b5 >> 2)`.
   The RGB565 word is `(r5 << 11) | (g6 << 5) | b5`.
6. Emit the resolved theme (below), then validate it. A theme that fails validation is never applied, stored
   as active, encoded into a profile or shipped.

**Contrast** (WCAG 2), in IEEE 754 double precision, computed exactly in this order:
`lin(v) = v/255/12.92` if `v/255 ≤ 0.03928`, else `((v/255 + 0.055)/1.055)^2.4`;
`Y = 0.2126·lin(r) + 0.7152·lin(g) + 0.0722·lin(b)` (summed left to right);
`contrast(a, b) = (max(Ya, Yb) + 0.05) / (min(Ya, Yb) + 0.05)`, never rounded before a comparison. (The newer
threshold 0.04045 gives identical results: no 8-bit value lies between the two.) Implementations may tabulate
`lin` for the 256 values.

**Lightness** (CIE L\*, D65), from the same `Y`: `f = Y^(1/3)` if `Y > 216/24389`, else
`(24389/27·Y + 16)/116`; `L* = 116·f − 16`. Use `pow(Y, 1/3)` as written, not `cbrt`.

## Validation (normative)

Run on the resolved colours, snapped again (a no-op for a resolved theme). Thresholds are `core.json`
`validate`: text 7.0, muted 4.5, hue 3.0, on 4.5, surface-step 1.5, line-step 5.0. A check fails when the value
is **below** its threshold. Every failing check is one finding; the theme is valid when there is none. Findings
come in this order (the reference's), each with its rule id and the two keys:

| order | rule | checks (first key against second) | passes when |
|---|---|---|---|
| 1 | `text-contrast` | `text` on `bg`, `surface`, `surface-2`, `raise` (pressed and selected states use `raise`) | contrast ≥ 7.0 |
| 2 | `muted-contrast` | `muted` on `bg`, `surface`, `surface-2` | contrast ≥ 4.5 |
| 3 | `hue-contrast` | for each hue in hue order, then neutral: `hue-<n>` on `surface`, then `hue-<n>` on `hue-<n>-fill` (neutral: `text-2` on `surface`, `text-2` on `raise`) | contrast ≥ 3.0 |
| 4 | `on-contrast` | `on-accent` on `accent`; then for each hue, then neutral: `hue-<n>-on` on `hue-<n>` (neutral: `bg` on `text-2`) | contrast ≥ 4.5 |
| 5 | `distinct-surfaces` | every pair of `bg`, `surface`, `surface-2`, `raise` (bg–surface, bg–surface-2, bg–raise, surface–surface-2, surface–raise, surface-2–raise) | the two colours differ |
| 6 | `surface-step` | `bg`–`surface`, `surface`–`surface-2`, `surface-2`–`raise` | \|ΔL\*\| ≥ 1.5 |
| 7 | `line-step` | `line`–`surface`, `line`–`bg` | \|ΔL\*\| ≥ 5.0 |

A finding's keys name the colours as checked; for the neutral hue these are the alias names (`hue-neutral`,
`hue-neutral-fill`, `hue-neutral-on`), and its message names the token each stands for. No other token is checked
(`off`, `track`, status colours, `-edge`, `bg-app`, `bg-side` are unconstrained). The 15 % backlight case is
covered by the 7:1 text rule (SPEC §6.4). How findings reach the UI: `ipc.md` (`theme.validate`); exact finding
text: `fixtures/invalid_<case>.json`.

## Resolved theme (JSON)

What both surfaces consume; `fixtures/resolved_<id>.json`.

```json
{"format": 1, "id": "graphite", "name": "Graphite", "scheme": "dark",
 "switches": {"tile-style": "tinted", "radius": "soft", "bar-style": "segmented", "typeface": "geist"},
 "colors": {"bg": "#080808", "bg-app": "…", "…": "…", "hue-pink-on": "…"},
 "default-wallpaper": "contour"}
```

Members in this order; `switches` in the order shown; `colors` holds all 49 keys in `COLOR_KEYS` order, every
value a snapped lowercase `#rrggbb`; `default-wallpaper` is the source's value or null. `format` changes only for
an incompatible change. Consumers ignore members and `colors` keys they do not know.

## Profile section `theme.cbor`

Path on the device: `/hosts/<host_id hex>/theme.cbor`, a section of the profile (profiles contract), written by
the service as part of this computer's profile and swapped in atomically by the profile COMMIT. At most **8192
bytes** (decided by the maintainer: the earlier 4 KB figure existed only so a section could fit one link frame,
but sections travel as files, and 4050 of 4096 bytes left no room to add tokens). Byte-exact examples:
`fixtures/section_<id>.json` (`cbor_hex`) and `fixtures/section_alt_example.json`.

| key | type | content |
|---|---|---|
| `v` | uint | layout version, **1**. Additive changes (new keys, more tokens, more enum values) do not change it. |
| `id` | text | the active theme's `id` (≤ 32 bytes) |
| `scheme` | uint | 0 dark, 1 light |
| `sw` | [uint × 4] | `[tile-style, radius, bar-style, typeface]` wire indexes (Switches table) |
| `c` | bytes | the colours as RGB565 words, **little-endian**, in `COLOR_KEYS` order: token `i` = `c[2i] \| c[2i+1] << 8`. 98 bytes for 49 tokens. Same byte order as the image files, the link protocol and the device. |
| `alt` (optional) | [map] | user themes for the keyboard picker, 0–8 entries `{"id", "name", "scheme", "sw", "c"}` (below) |
| `wp` (optional) | [bytes(32)] | wallpaper images, SHA-256 each, in rotation order; 0–64 entries (below) |
| `wp_rotate_s` (optional) | uint | rotation interval in seconds; 0 = no rotation |

The top-level `id`, `scheme`, `sw` and `c` are the **active** theme. Encoding by the service: canonical CBOR
(RFC 8949 §4.2.1 core deterministic encoding; for these keys identical to RFC 7049 canonical and to
`cbor2.dumps(…, canonical=True)`): definite lengths, shortest integer and length forms, no tags. Map keys of a
section carrying every optional key come in the order `c`, `v`, `id`, `sw`, `wp`, `alt`, `scheme`,
`wp_rotate_s` (absent keys are skipped); inside each `alt` entry `c`, `id`, `sw`, `name`, `scheme`. The same
themes therefore always give the same bytes and the same profile hash, so an unchanged section is never re-sent.
The device's decoder accepts any valid CBOR encoding.

Size: with every key at its maximum (32-byte ids, 8 `alt` entries with 48-byte names, 64 wallpapers) a section is
4050 bytes for 49 tokens. Each further token adds up to 18 bytes (nine colour lists), so even at the 64-token cap
the worst case is 4320 bytes, well within 8192.

### User themes in the section (`alt`)

The five built-in themes are compiled into the firmware; `alt` carries this computer's user themes so the
keyboard picker can offer them. The service writes every valid user theme, ordered by `id`, at most the first 8;
each entry has the same member shapes as the top level (`id`, `scheme`, `sw`, `c`) plus `name`, the theme's name
(at most 48 bytes of UTF-8, as the source rule guarantees). `alt` is omitted when there is no user theme. Adding,
replacing or deleting a user theme therefore changes the section and the profile rev. The section fixtures for
the built-ins carry no `alt`; `section_alt_example.json` does.

### Wallpaper keys

The wallpaper is not part of a theme (SPEC §6.7); it travels in the same section as separate keys and has the
same scope. Wallpaper management (IPC for adding, removing and ordering wallpapers and the rotation interval)
and the image pipeline (crop, darken, dither, contrast check) belong to the maintainer's **imaging/wallpaper
contract**, shared with Deck icon rendering and media artwork. `wp` and `wp_rotate_s` are specified here as the
device sees them; the service writes them only once that contract exists, and until then they are absent from
sections and fixtures. A theme's `default-wallpaper` is resolved by the service under that contract; the device
never sees it.

* Each `wp` entry names a file `/cache/wallpapers/<sha256, 64 lowercase hex>` in the image format below,
  480 x 480, fmt 0, content-addressed like Deck icons. The service uploads every referenced image (files
  channel, which verifies the SHA-256) before the profile COMMIT that references it. The firmware removes files
  in `/cache/wallpapers/` that no cached profile's `theme.cbor` references (after a profile COMMIT or FORGET).
* The device selects `wp[0]` after activation and, when `wp_rotate_s` > 0, advances to the next entry
  (wrapping) at most once per `wp_rotate_s` seconds while the display is ON or DIM (`power_core_state()`);
  values 1–59 act as 60. Entries that are not 32-byte strings, whose file is missing, or whose file is not a valid
  480 x 480 fmt 0 image are skipped; with none usable, nothing is selected (`dbg.theme` `wp` null). Entries beyond
  64 are ignored. Once the imaging contract adds drawing, Home shows the selected image and a change of image is
  one full repaint, never continuous.
* **Until the imaging contract exists (wave 2)**: theme-fw parses and validates these keys, keeps the selection
  and rotation running and reports the selected index in `dbg.theme` `wp`, and cleans the cache; it draws
  nothing. Home draws the theme's plain `bg` and normal theme tokens whatever the section names, so a section
  naming wallpapers looks exactly like one without; a rotation step changes no pixel. The service writes no `wp`
  keys before that contract either; theme-fw's tests use sections written by the tests.
* Text and controls over an image use the fixed on-image set (`core.json` `image`, `UI_IMAGE_*`), including the
  fixed on-image hues `image.hue-<n>`; over an image the theme supplies only the accent and the bar style
  (SPEC §6.7, `design/patterns/home-widgets.md`).

### Device behaviour when reading the section

Reading a section never fails start-up, never blocks the UI and never affects safe mode. In every case the
device ends up with a complete token table and four switch values. The **default theme** is Graphite,
`UI_BUILTIN_THEMES[UI_BUILTIN_THEME_DEFAULT]` (index 0). The **neutral-profile theme** is the built-in whose id is
stored in NVS ("Themes on the keyboard"), or the default theme when none is stored or the stored id is not a
built-in. The first six rows are checked in order and the first that applies decides; the remaining rows apply
key by key.

| situation | device does |
|---|---|
| neutral profile (no host profile active: before any HELLO, or when none can be activated, e.g. no SD card) | neutral-profile theme (`dbg.theme` `why` `no_section`) |
| the active host profile has no `theme.cbor` | default theme (`no_section`) |
| read error, file larger than 8192 bytes, not valid CBOR, or top level not a map | default theme (`unreadable` for I/O and size, `malformed` otherwise) |
| `v` absent or not an unsigned integer | default theme (`malformed`) |
| `v` is an unsigned integer other than 1 | whole section ignored, `alt` and wallpaper keys included: default theme (`version`) |
| `c` absent or not a byte string | default theme (`malformed`) |
| `c` holds fewer words than the firmware knows (`n = len div 2 < UI_TK_COUNT`) | tokens `0 … n−1` from the section, the rest from the default theme |
| `c` holds more words than the firmware knows, or an odd number of bytes | the first `UI_TK_COUNT` words are used; the rest and a trailing odd byte are ignored |
| `sw` absent or not an array | every switch at its default |
| `sw` shorter than 4 / longer | missing positions at their defaults / extra entries ignored |
| an `sw` entry not an unsigned integer, or a value this firmware does not know or cannot render (e.g. `alexandria` before its fonts exist) | that switch at its default; the others as given |
| `scheme` absent or not 0/1 | `dark` |
| `id` absent, not text or longer than 32 bytes | theme applied; `dbg.theme` reports `id` `""` |
| `alt` absent or not an array | no user themes in the picker |
| `alt` with more than 8 entries | only the first 8 are considered |
| an `alt` entry that is not a map; whose `id` is absent, not text or not 1–32 bytes; whose `name` is absent, not text, empty or over 48 bytes; whose `c` is absent or not a byte string; or whose `id` equals an earlier entry's | that entry ignored, the others kept |
| inside a usable `alt` entry: short or long `c`, `sw`, `scheme` | as for the top level (missing colours from the default theme, unknown switch values at their defaults) |
| any other key, at any level | ignored |

Words are expanded to 8 bits with the bit replication of resolution step 5, so the device draws exactly the
resolved `#rrggbb` values. The device never uses `scheme` to pick a colour; it is carried for diagnostics and
future use.

## Themes on the keyboard

* **Built-in**: the five built-in themes are compiled into the firmware (`UI_BUILTIN_THEMES[]` in
  `ui_tokens.h`, in the order graphite, slate, midnight, ember, paper; Graphite is the default). They need no
  computer and no SD card.
* **Picker** (keyboard Settings → Theme, design in `design/screens/keyboard/settings.md` and
  `design/components/keyboard/theme-card.md`): theme-fw contributes the **Theme row** (value: the active theme's
  name; chevron) and its **sub-page** to the Settings page that the settings-device contract owns, through
  `SD_ROW` (`docs/contracts/settings-device/README.md` "Seams"). The sub-page lists the built-ins, then the usable
  `alt` entries of the active profile in section order, then — only if the active theme's id is in neither
  list — the active theme itself, each card drawn in its own theme. The ring goes to the card whose theme
  id equals the active theme's id; only if no card has that id, to the first card, in that order, whose colours
  and switches equal the table in effect; if none does, no card is ringed (design decision, 2026-11-13: a
  person who picks Tide sees Tide ringed even when another theme looks the same).
* **Names on the keyboard.** The section's top level carries no name, so the name shown for the active theme
  (the Theme row's value, the extra card) is: the built-in's name if the id is a built-in's, else the name of the
  first usable `alt` entry with that id, else the id itself (e.g. a ninth user theme, which is not in `alt`).
* An `alt` entry whose id equals a built-in's (the service never writes one, since user theme ids exclude
  built-in ids, and no fixture contains one any more: `section_alt_example.json` carries `tide` and `dawn`) is
  still listed as its own card after the built-ins; a pick of that card follows the `alt` rules (applied, not stored).
* **A pick applies at once** (one full repaint), and the sub-page stays open: ring and check move to the picked card
  inside that same repaint (design `theme-card.md` "Applied"; a person sees what they picked ringed). The picker does
  not call `sd_subpage_close` after a pick (integration decision, 2026-11-13: the seam's "e.g. right after a pick"
  is an option the design does not take); Back leaves the page. What happens next depends on whether a computer is
  attached:
  theme-fw calls `sd_changed("theme")`, which returns true exactly when a computer whose service accepts
  reports is attached (settings-device "Computer attached").
  * **Computer attached**: the pick is reported (settings-device: the key `theme`, value the picked id as text;
    delivery, retry and last-write-wins are that contract's). The service stays the source of truth: it applies
    the pick to its active scope as `theme.set {"id"}` would and the resulting section comes back by the normal
    path (a profile sync, ACTIVE `sync`), from then on the section's top-level theme is the active one again.
    Nothing is stored on the device. While the report is pending (`sd_pending("theme")`), an activation does not
    replace the pick on screen: theme-fw **holds it back** (keeps the latest such activation) and keeps showing
    the pick. When the answer comes:
    * `rejected` (with a reason such as `unknown theme`): theme-fw applies the held-back activation, or else the
      current profile's theme again (the neutral-profile theme for neutral); settings-device shows the toast
      "Theme failed: <reason>" (`design/components/keyboard/theme-card.md` "Refused").
    * `ok`: if the held-back activation's top-level theme has the picked id, theme-fw applies it (no visible
      change; `source` becomes `section` — this covers a pick whose first answer was lost and whose sync arrived
      before the retry's answer); otherwise it keeps the pick and applies the next activation as usual (a
      held-back activation that differs predates the pick: settings-device "Applying a report", ordering
      guarantee).
    * `dropped` (the report will not reach this computer: an old service, or the link moved to another computer):
      theme-fw applies the held-back activation if there is one, else keeps the pick until the next activation.
      A dropped pick is never stored in NVS (it was made with a computer attached). Reports for another
      computer are dropped in settings-device's HELLO hook, before that computer's profile activation, so that
      activation is never held back.
  * **No computer attached, built-in theme picked**: the device stores the theme's id in NVS as the
    neutral-profile theme. The neutral profile — including every start-up, until a host profile becomes active —
    then uses it; a stored id that is not a built-in gives Graphite.
  * **No computer attached, `alt` (user) theme picked**: it stays in effect until the next profile activation or
    restart and is not stored, because its data lives in a profile section.
* This refines `design/SPEC.md` §6.2: Graphite remains the fallback for a missing or failed theme (a host profile
  without a section, an unreadable, malformed or unknown-version section, an unknown stored id), but it is no
  longer the only theme the neutral profile can show.

## Applying a theme on the device

* The theme is (re)read on every profile activation — theme-fw's `PROFILE_SECTION` `on_activate`, called for
  sources `neutral`, `cache` and `sync` (`docs/contracts/profiles/README.md` "Seams") — and applies to every screen
  at once. What theme-fw does with the section status it is handed: NONE (neutral profile) → the neutral-profile
  theme; ABSENT → the default theme (`no_section`); TOO_LARGE or UNREADABLE → the default theme (`unreadable`);
  PRESENT → decode as "Device behaviour when reading the section". `cache` and `sync` are treated alike. A
  change of any token or switch is **one full repaint**; an identical table and switches cause none (the seam's
  `ui_theme_apply` no-op), so the repeated activations of an unchanged profile cost nothing.
* Every component is styled explicitly from tokens, through the maintainer's theme seam. LVGL's built-in
  default theme is dark (`CONFIG_LV_THEME_DEFAULT_DARK=y`), so any property left to it would stay dark under a
  light theme; component specs list every colour a component uses (SPEC §6.2).
* The pixel-shift margin revealed at the screen edges (up to 3 px, `ui_display_set_offset`) is the theme's `bg`,
  also when Home shows an image.
* **Fixed surfaces:** the safe-mode screen and the ambient clock use the fixed colours (`core.json` `fixed`,
  snapped; macros `UI_FIXED_*` in `ui_tokens.h`): bg `0x000000`, text `0xFFFFFF`, muted `0x8C92A5`, ambient clock
  `UI_FIXED_AMBIENT_CLOCK_RGB888` as generated. They never read a theme, the profile or the SD card. The refresh
  pass (power feature) keeps its own fixed full-screen patterns and is not themed either.
* Diagnostics: control GET `dbg.theme` →
  `{"id": text, "scheme": "dark" | "light", "sw": [uint × 4], "repaints": uint, "source": "section" | "pick" | "default", "why": null | "no_section" | "unreadable" | "malformed" | "version", "colors": uint, "alt": uint, "stored": text | null, "wp": uint | null}`.
  The key is registered by the theme seam (`ui_theme.c`), which writes `id`, `scheme`, `sw` (switches in effect)
  and `repaints` (full repaints caused by applying themes since boot). **theme-fw writes the six provenance keys**
  by defining the seam's weak `bool ui_theme_dbg_provenance(m80_cbor_writer_t *w)` (write exactly `source`, `why`,
  `colors`, `alt`, `stored`, `wp`, return true; link task, so read theme-fw's state under its own lock); it does
  not register `dbg.theme`. `source`: `section` = the section's top-level theme, `pick` = a keyboard pick not yet
  confirmed by a section, **or any table theme-fw did not apply itself** — in particular a test apply with
  `SET dbg.theme {"id"}` (theme-fw compares `ui_theme_current()`'s colours and switches with the last table it
  applied; `why` null, `colors` 0 then) —, `default` = a compiled built-in (the default or the neutral-profile
  theme, `id` says which); `colors`: tokens taken from the section; `alt`: usable `alt` entries; `stored`: the
  neutral-profile theme id in NVS, as stored, or null; `wp`: index of the selected wallpaper, or null.

## Profile part

The theme's part of a profile export (`docs/contracts/profiles/README.md` "Export archive"; `SectionProvider`
`export` / `check_import` / `apply_import`), a JSON object with exactly these members:

| member | type | meaning |
|---|---|---|
| `scope` | `"global"` \| `"this_computer"` | the active scope |
| `this_computer` | text \| null | the "this computer" slot's theme id; null = never used |
| `user_themes` | [ThemeSource] | every stored user theme's source, by `id` |

* Export writes the current values. The global slot is not exported (it is each service install's own, "Global is
  per service install").
* Import of a part (all or nothing): `check_import` runs the `theme.import` checks on every user theme (a built-in
  id or any problem refuses the whole part, naming the theme) and checks `scope` and `this_computer` (a known id
  once the part's user themes are counted); `apply_import` stores the user themes (replacing those with the same
  id; others stay), sets the slot and the scope, then notifies and calls `changed("theme")` as `theme.set` would.
* Import without a part (the archive has none): scope `global`, the "this computer" slot cleared (it is copied
  from the global slot again the first time it is used); user themes stay.
* Example: `docs/contracts/profiles/fixtures/archive_example.json` (`parts.theme`: `dusk` in the this-computer
  scope).

## Image files (icons and wallpapers)

The device's native image file, used for Quick Actions icons (`/cache/icons/<first two hex digits>/<sha256 hex>`, Deck contract) and
wallpapers. This is the final format; it **supersedes the provisional header in the Deck contract**, which the
maintainer points here. Examples: `fixtures/image_fmt0.json`, `image_fmt1.json`, `image_fmt2.json` (4 x 4).

| offset | size | field |
|---|---|---|
| 0 | 4 | magic `"M80I"` (`4d 38 30 49`) |
| 4 | 2 | `w`, u16 little-endian, 1–480 |
| 6 | 2 | `h`, u16 little-endian, 1–480 |
| 8 | 1 | `fmt` |
| 9 | 1 | reserved, written 0, ignored |
| 10 | 2 | reserved, written 0, ignored |
| 12 | … | pixel data, rows top to bottom, no padding |

| fmt | pixel data | size after the header | LVGL 9 format | use |
|---|---|---|---|---|
| 0 | RGB565, 16-bit little-endian words | `w·h·2` | `LV_COLOR_FORMAT_RGB565` | full-colour images without transparency; wallpapers (480 x 480) |
| 1 | the fmt 0 plane, then one alpha byte per pixel | `w·h·3` | `LV_COLOR_FORMAT_RGB565A8` | full-colour images with transparency (user art) |
| 2 | one alpha byte per pixel | `w·h` | `LV_COLOR_FORMAT_A8` | library icons: **tinted on the device** |

* A file whose length is not exactly 12 + the size above, whose magic differs, whose `w` or `h` is out of range
  or whose `fmt` is not 0–2 is treated as absent (a button shows no icon, a wallpaper entry is skipped).
* fmt 2 pixels are drawn in the button's content colour at the alpha given: the button's hue colour
  (`hue-<n>`; `hue-neutral` = `text-2` for hue 0), or `hue-<n>-on` where the tile is drawn as a solid block of
  its hue; a button's `fg`, when present, wins. fmt 0 and 1 images are never tinted (SPEC §8).
* All multi-byte values are little-endian, the same byte order as `theme.cbor` `c`.

## Desktop app

* The UI applies the resolved theme at runtime: the 49 colours as inline custom properties `--m80-<key>` on
  `document.documentElement`, and on the same element the attributes `data-theme` (`id`), `data-tile`,
  `data-radius`, `data-bar`, `data-typeface` (the values of `tile-style`, `radius`, `bar-style`, `typeface`).
  Radius px values, font families and the `--m80-hue-neutral*` aliases come from the generated
  `host/ui/src/styles/tokens.css`. The applier is mounted through the shell's root hook (seam lane).
* Until a theme has been received from the service in this app session, the UI renders the built-in default:
  `tokens.css` `:root` carries the core tokens and graphite's colours. Once received, a theme stays applied until
  a newer one arrives. The UI draws no colour from anywhere else; the `prefers-color-scheme` behaviour is
  removed (SPEC §6.2; request 5).

## Amendments in other contracts and shared files

### Decided by the maintainer (2026-11-13)

| request | decision |
|---|---|
| 1. Deck `hue` | Accepted: optional `hue` 0–8 on `Button` and in STATE_SET, `bg`/`fg` win when present; ACK also gains an optional `"reason"` (text, ≤ 48 bytes). **Applied** to the Deck contract (wave 2); the wording below is the record. |
| 2. Icon file format | Accepted: the Deck contract points to "Image files" above (fmt 2 = alpha only, tinted). **Applied** (wave 2). |
| 3. Firmware theme seam | Built by the maintainer as its own lane: runtime token table indexed by `UI_TK_*` replacing the `UI_C_*` macros, an apply call with one full repaint, explicit token styling of every built-in widget (`docs/EXTENDING.md` "Theme seam"). |
| 4. Firmware fonts (Geist, Geist Mono) | Decided (wave 2): delivered by the separate lane `fonts-fw` (in progress), with the measured sizes checked by suite "design tokens" against the 600 KB ceiling. Not a theme lane's work. |
| 7. Profiles `theme` section | Decided (wave 2): the section `theme` (≤ 8192 bytes) is allocated in the profiles contract; the firmware activation notification `PROFILE_SECTION` and the service trait `SectionProvider` are defined there ("Seams"), with stubs before the lanes branch; "Seams this contract uses" above. |
| 9. Firmware fonts (Alexandria, `typeface`) | Decided (wave 2): delivered by `fonts-fw` with request 4; until it lands the seam applies `alexandria` as `geist` (`UI_THEME_HAVE_ALEXANDRIA`). |
| 5. Desktop CSS (`global.css` → `tokens.css` and runtime variables, no `prefers-color-scheme`, Geist bundled) | Accepted in principle; dispatched after the owner approves the desktop half. |
| 6. Desktop sidebar (SPEC §11) | Accepted in principle; dispatched after the owner approves the desktop half. |
| 8. Settings changed on the keyboard | Written (wave 2): `docs/contracts/settings-device/`. It owns the keyboard Settings page (theme-fw contributes the Theme row and sub-page) and the report of a pick to the service. |
| 10. Media | A contract the maintainer owns. Media stays unproven on macOS; Home must degrade cleanly without it (SPEC §11). |
| 11. Home widgets | A contract the maintainer owns. |
| 12. Image processing on the computer | Moves to the maintainer's imaging/wallpaper contract, with wallpaper management IPC. |
| 13. Ambient colours in `protect` | Part of the seam lane: the ambient overlay uses `UI_FIXED_BG_RGB888` and `UI_FIXED_AMBIENT_CLOCK_RGB888`. |
| 14. Safe mode on fixed colours | Accepted: the safe-mode screen uses only `UI_FIXED_*`. |
| 15. UI shell root hook | Part of the seam lane: a feature-manifest hook that runs for the app's lifetime. |
| 16. Scope authority | The feature's own method is authoritative (`theme.set {"scope"}`, as in power); the maintainer removes `profile.settings_scope` from the profiles contract. |

### Deck contract (`docs/contracts/deck/README.md`), wording (record; applied in wave 2)

LAYOUT_SET was retired by the Deck wave; "until the next LAYOUT_SET" now reads "until the next profile activation" (`docs/contracts/deck/channel.md`).

In the channel table, row 2 becomes:

```markdown
| 2 | STATE_SET | host→dev EVT | `{"button": text, "on"?: bool, "label"?: text, "icon"?: bytes(32), "hue"?: uint 0–8, "badge"?: text, "progress"?: uint 0–100}` |
```

The `Button` definition becomes:

```markdown
`Button` = `{"id": text, "x": uint, "y": uint, "w"?: uint, "h"?: uint, "label"?: text, "icon"?: bytes(32), "hue"?: uint 0–8, "bg"?: uint 0xRRGGBB, "fg"?: uint, "kind": "push" | "toggle" | "folder", "target"?: page id}`.
```

Added after the `Button` definition:

```markdown
`hue` names a theme colour by index (0 neutral, 1 red, 2 orange, 3 yellow, 4 green, 5 teal, 6 blue, 7 purple,
8 pink; `docs/contracts/theme/README.md` "Hue index"); absent means 0, above 8 is treated as 0. The tile takes
its colours from the active theme's tokens for that hue and the theme's tile style, so a theme change recolours
it without a new LAYOUT_SET. `bg` and `fg`, when present, win over the hue-derived background and content
colour respectively (for full-colour user art). STATE_SET `hue` changes a button's hue until the next
LAYOUT_SET.
```

The sentence on icon files (from "Icon files are the device's native image format" to "1 = RGB565 + A8).") is
replaced by:

```markdown
Icon files are the device's native image format at the rendered size, defined in
`docs/contracts/theme/README.md` "Image files": a 12-byte header `"M80I" w:u16 h:u16 fmt:u8 rsv:u8 rsv:u16`
(little-endian), fmt 0 = RGB565, 1 = RGB565 + A8, 2 = A8 only, tinted on the device with the button's content
colour.
```

`PageCfg` in `deck.get`/`deck.set` inherits `hue` from `Button`; `deck.set` rejects a `hue` outside 0–8 with
`-32602`. The fixtures `layout_set.json` and `state_set.json` gain a `hue` example. (The ACK `"reason"` text is
the maintainer's addition and is worded in the Deck contract.)

### Amended on 2026-11-14 (Home wave)

Requested by the imaging contract (`docs/contracts/imaging/README.md` "Requests to other contracts", T1 to T3, which
carry the exact text) and accepted; the code side is the maintainer's pre-commit W3 of the Home
wave's scaffold (`docs/contracts/imaging/README.md` "The Home wave's scaffold"). Nothing here changes built behaviour;
it states what the Home wave's lanes will add.

* **T1 — "Wallpaper keys", the service half.** The sentence beginning "`wp` and `wp_rotate_s` are specified here as
  the device sees them; the service writes them only once that contract exists" and the bullet "**Until the imaging
  contract exists (wave 2)**: …" (service half) are replaced by the imaging contract's text: the theme feature's
  `SectionProvider::build` adds the keys of `imaging::wallpapers(h)` for the active scope and the effective theme's
  `default-wallpaper`, and their files as `SectionContent.assets`; with no wallpaper the section is unchanged; the
  imaging feature calls `changed("theme")` when its keys change. "Acceptance tests", Service, "Section provider"
  gains the stub and test-`WallpaperSource` cases; the device half ("Home shows the theme's plain `bg` … whatever
  `wp` says") becomes "Home shows the selected image (imaging contract, 'On the device')".
* **T2 — "Lanes and ownership".** The theme component gains the public header `include/theme_wallpaper.h`
  (`theme_wallpaper_selected`, `theme_wallpaper_gen`; imaging contract "Seams this contract uses"), implemented in
  `theme_core.c` from its selection state, added by the maintainer; acceptance: `theme_wallpaper_selected` reports
  the entry `dbg.theme` `wp` names, and `theme_wallpaper_gen` changes exactly when `wp` changes.
* **T3 — "Device behaviour".** The bullet "Text and controls over an image use the fixed on-image set" gains "which
  Home draws through `imaging_bg_on_image()` (imaging contract)"; the seam's audit
  (`check_all_filled_areas_are_tokens`, `tests/test_m80fw_theme_seam.py`) audits Home only while `dbg.imaging`
  `on_image` is false.

The home contract (`docs/contracts/home/`) asks nothing of this contract; the media contract reaches it only through
imaging.

### Still requested

None after the third pass (requests 4, 7 and 9 are decided above).

## Open points

1. **Simple theme editor** (SPEC §6.5): the neutral-derivation steps from a background tint are left to the
   builder and not part of this contract.
2. **More than six themes on the keyboard: decided (design, 2026-11-13) — paging, never scrolling.** The rules
   are normative in `design/screens/keyboard/settings.md` and `design/components/keyboard/theme-card.md`
   (reference screen `settings-theme-more`). In short: the grid keeps six slots (2 × 3). Up to five themes: the
   themes, then the "ADD MORE THEMES IN THE APP" hint card. Exactly six: six cards and no hint card. Seven or
   more (the picker can list up to 14: 5 built-ins, 8 `alt`, the active one): five theme cards per page and a
   More tile in slot 6 showing "<page> OF <pages>", `ceil(n / 5)` pages, unused slots on the last page empty.
   The page containing the current theme opens first; More shows the next page and wraps from the last to the
   first. A page change repaints the grid box plus the 6 px ring margin (460 × 408) exactly once and nothing
   else. theme-fw acceptance: with 6, 7, 10 and 14 listed themes the cards per page, the More tile's text, the
   first page shown and the wrap are as stated, and a page change causes one flush pass confined to that box.
