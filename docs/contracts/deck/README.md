# Contract: Quick Actions (the Deck)

Behaviour: `design/screens/keyboard/quick-actions.md`, `design/components/keyboard/tile.md` (with `badge.md`,
`toast.md`, `empty-state.md`), `design/screens/desktop/quick-actions.md`, `design/patterns/trust.md`;
`docs/DESIGN-profiles-and-deck.md` §2. This directory wins where they differ ("Requests to other contracts" lists the
design text to change). The person sees **"Quick Actions"**; code, contracts and the feature id keep **`deck`**.
Device channel **5** (`channel.md`): live button state, presses, the page shown, acknowledgements. The layout
reaches the keyboard only as the profile section **`deck.cbor`**. Service ↔ UI: `ipc.md`. Fixtures and golden frames:
`fixtures/` (`fixtures/README.md`). Not built yet.

Depends on, all built (the firmware halves of wave 2 in the wave-2 firmware integration, branch `wave2-fw-integ`):
profiles (section activation and section providers, `docs/contracts/profiles/` "Seams"), files (channel 2, used by
the profile sync for icons), theme (hue index, tile styles, the image file format "Image files", the theme seam),
settings-device (`sd_toast`), the UI core (`UI_SCREEN`, `ui_screen_t.no_dock`); and, not built, the **`m80-image`
crate of `docs/contracts/imaging/`** (Home wave, specified in parallel) for rendering icons on the computer.

## Review record

Deck-wave pass (2026-11-14), from the one-file draft of wave 2 (its `hue`, `bg`/`fg`, ACK `reason`, `deck.log` `ms`
and `result` and `deck.icons.search` `total` amendments are kept).

**Decided by the maintainer**, written in and checked against the built profiles feature:
1. **One path for the layout.** The layout reaches the keyboard only as the profile section `deck` (`deck.cbor`), its
   icon files as that section's assets in the content-addressed cache, through the built profile sync. Channel 5
   method 1 LAYOUT_SET is removed (the number stays reserved, unused). `deck.set` stores into this computer's profile
   and triggers a sync ("The layout's path to the keyboard"). **Checked: it fits.** The profiles contract leaves the
   `deck` limit to this contract; the built `SectionProvider` takes any `max_bytes()` and the sync has no other
   size cap; profiles-fw (in the wave-2 firmware integration) reads a section into a heap buffer of the file's size
   (`profile_store_read` with the component's allocator; the module has 32 MB of PSRAM). The worst-case layout
   (16 pages, 561 buttons, every key at its maximum) is **123,830 bytes**; the limit is **262,144 bytes** ("Size").
   No change to the profiles contract is required beyond filling in the number and one wording fix; one optional sync
   optimisation is requested ("Requests to other contracts" 1–3).
2. Channel 5 keeps STATE_SET, INPUT, PAGE and ACK. The device never receives what a button does. With no computer
   attached the Deck shows its layout and a press gives the design's "no computer" feedback ("Views").
3. Actions run only on the computer, in `m80d`, through an `Executor` per OS with a fake for tests; `command` runs a
   program directly with an argument vector, never through a shell ("Action types", "Safety rules").
4. GAPS rows 13 (`deck.log_clear`, `ipc.md`), 16 (how a toggle's on/off is decided: "Toggles and live state") and 17
   (imported buttons: "Import and export") are settled here.
5. Icons are rendered on the computer to the theme contract's M80I format through `m80-image` ("Icons", with the
   exact list of operations Deck needs from it).
6. Plugins add action types later through the plugin action registry ("Seams"); the plugin runtime is a later wave.

**Decided by the author, to be confirmed** (each is written where it applies and marked "(author)"):
A. The `deck.cbor` limit is 262,144 bytes. B. Icon files live in 256 subdirectories, `/cache/icons/<hh>/<sha256
hex>`. C. With a layout and no computer the tiles turn Unavailable; the empty states show only without a layout,
plus a new one, "No Quick Actions yet". D. Presses carry an id; a run longer than 2 s is acknowledged twice (ACK
`running`, then the final ACK); the keyboard says "no reply" after 5 s without any ACK; the "finished" toast appears
only for such long runs. E. A long press runs the button's one action at `long`. F. One run per button at a time.
G. STATE_SET `null` resets a property; every activation clears live state and the service sends it again after
ACTIVE. H. Every page after the first is a folder page with Back in cell (0, 0); a host PAGE never switches the pager.
I. Refused presses are acknowledged as failures with a reason; `deck.test` is never refused for a locked computer.
J. `delivery` tells the editor where the layout is. K. `command` programs are absolute paths. L. The log keeps 500
entries across restarts and lists tests too. M. Page names are not sent to the keyboard. N. A `record` executor for
the cross-stack suite. O. A toggle with own colours shows them when on.

Decisions A–O are confirmed (2026-11-14). Amended the same day: `deck-host` also records each run that ends through the activity seam
as kind `deck_run` (`docs/contracts/gaps1/README.md` "Activity kinds"): `title` = the button's label, `detail` = `"ok"`,
`"failed"` or `"refused"`, `data` = `{"button", "ms"}`; never the action's parameters, its output or typed text; with the
activity feature compiled out it records nothing, and its tests run against the activity seam's `recent(n)`. `deck.log` stays the page's own log, and Overview's "Recent" reads `activity.recent` only (this
replaces the `deck.log {"limit": 5}` source named in "Open points" 10).

**Amended on 2026-11-14, at design's request:** the service replaces every character of a button
label that is outside the keyboard's glyph set (`type.mono-s`, `ascii-plus`, defined in `design/tokens/core.json`)
with `?` when it builds `deck.cbor`; `deck.get` keeps the typed text; the same replacement applies to STATE_SET `label`
and `badge`; the ACK `reason`, shown in a toast, is replaced against the toast text's set (`type.text-m`, `latin1`) ("Profile section `deck.cbor`", Labels and the keyboard's glyph set; open point 5).

**Amended on 2026-11-15 (design hand-off: design-system e26eb6d, approved by the owner;
`design/foundations/wording.md` "Toast reasons (keyboard)", `design/components/keyboard/toast.md` "Room").**

> **For the integration of `deck-fw`, `deck-ui` and `deck-icons` (branched from 4f59bbc, before this amendment).**
> No interface, type, field, method, file format or fixture structure changes. What changes:
> * **deck-host** (not yet branched) sends the keyboard a short **ACK `reason`** ("The keyboard's reasons", under
>   "Action types") while `deck.log` / `deck.test` / the `result` notification keep the full `detail` as before ("exit
>   code 1", "step 2: …", the OS message). A failing command's ACK now reads `program error`, a refused imported
>   button's `not tested here`.
> * **Fixtures**: `fixtures/ack_reason.json`'s `reason` is now `program error` (was `exit code 1`), regenerated by
>   `gen_fixtures.py`. The golden frame `deck_ack_failed` in `fixtures/vectors.json` keeps its bytes (vectors are append
>   only): its `exit code 1` is still a valid ACK frame, but no longer what the service sends for that run. No other
>   fixture changed: the IPC fixtures' `detail` texts (`ipc_deck_log.json`, `ipc_deck_test_failed.json`,
>   `ipc_deck_notification_result.json`) are the app's and stay.
> * **deck-fw**: nothing to change in code: keep passing "<Label> failed: <reason>" to `sd_toast()`. The toast's room
>   rule (a long label is cut before the reason) is applied inside `sd_toast()` by the follow-up lane `polish-fw`; a
>   deck-fw test or golden that loads `ack_reason.json` now sees "Deploy failed: program error", and one of a toast
>   with a label longer than the room shows the label cut ("Open the project f... failed: computer locked") once
>   `polish-fw` is merged — whichever of the two merges second retakes that golden.
> * **deck-ui**, **deck-icons**: nothing (the desktop keeps "Failed: exit code 1", "Refused: computer locked").

## Scope

In: the Deck screen on the keyboard (grid, tiles, pages and folders, presses, feedback, live state, the empty and
unavailable states, the icon cache and its clean-up); channel 5; the `deck` profile section and its provider; the
action engine in `m80d` (built-in action types, per-OS executor, toggles, the run log, safety rules); icon rendering
and the icon library; the plugin action registry seam; the desktop Quick Actions page (editor, inspector, icon
picker, test, activity log); export and import of the configuration with a profile.

Out (later): the plugin runtime and plugin actions in use; a separate long-press action; full-tile images in the
editor (the wire and the service support `icon_fill`, the editor has no control for it yet); plugin-set icons through
STATE_SET (needs uploads outside the profile sync); marking values as secret; the design's navigation strip and page
indicator (UI core); the Appearance page's Quick Actions preview and Overview's "Recent" (theme-ui and overview
follow-ups that read `deck.get` and `deck.log`).

## The layout's path to the keyboard

The configuration lives in this computer's service. The keyboard gets only what it draws, as one file of this
computer's profile, so the layout switches with the computer (a KVM switch activates the session host's cached
profile at the handshake) and stays on the keyboard with no computer attached (a profile stays active after link
loss, `docs/contracts/profiles/README.md` "Activation").

```
deck.set ─▶ validate ─▶ import images ─▶ render icons ─▶ store (rev+1) ─▶ encode deck.cbor ─▶ changed("deck")
   ─▶ result to the editor            ┌──────────────── profile feature (built) ─────────────────┐
                                      200 ms ─▶ build ─▶ snapshot (new rev) ─▶ BEGIN ─▶ upload deck.cbor
                                      ─▶ STAT every icon, upload the missing ones ─▶ COMMIT ─▶ ACTIVE "sync"
                                      └───────────────────────────────────────────────────────────┘
   keyboard: on_activate(deck) ─▶ decode ─▶ one full repaint of the Deck page ─▶ PAGE (the page shown)
   service: ACTIVE seen ─▶ STATE_SET for every live state ─▶ delivery "delivered"
```

* **Latency.** `deck.set` returns after the local work: validation (milliseconds), each image imported and each icon
  rendered for the first time (milliseconds each; cached afterwards), one atomic file write. The sync then starts
  200 ms after the change (the profile feature's debounce, never sooner) and costs, in link round trips: BEGIN 1;
  `deck.cbor` 2 + ⌈size / chunk⌉ (one chunk at m80d's 4096-byte frames for a typical layout of 1–8 KB); one STAT per
  icon the section references; per icon the keyboard lacks about 6 (MKDIR of `/cache`, `/cache/icons`,
  `/cache/icons/<hh>`, then WRITE_BEGIN, one chunk, WRITE_END); COMMIT 1. The keyboard repaints the Deck once at the
  activation. A label change of a 16-button layout is therefore the 200 ms debounce plus about 20 round trips; a
  first sync of new icons adds about 6 per icon. Nothing is re-sent when only live state changes (that is channel 5).
* **While the sync runs** the keyboard keeps showing the previous layout complete (the COMMIT swaps whole profiles,
  icons are uploaded before it), and the editor shows `delivery` (`ipc.md`): `sending` while a keyboard that can show
  Quick Actions is linked and the change is not yet confirmed, `delivered` when the keyboard confirmed the profile that
  holds this `rev`'s section, `waiting` with no keyboard ("The keyboard gets these buttons when it connects.",
  `design/screens/desktop/quick-actions.md`), `unsupported` when the linked keyboard lacks `deck` or `profile`,
  `failed` with the profile feature's sync error. Wording for `sending`, `failed` and `unsupported` is requested from
  the design (request 10).
* **Delivery** (author) is computed by the deck feature from the profile feature's state (`ProfileFeature::get()`
  and `subscribe_notes()`, built, read-only): `delivered` when `synced` is true and the profile's current `deck`
  section hash equals the hash of this `rev`'s section bytes (both absent counts as equal); otherwise `failed` if
  `error` is set, else `unsupported`, `sending` or `waiting` from the link state and capabilities.

## Profile section `deck.cbor`

Path on the device: `/hosts/<host_id hex>/deck.cbor`, a section of the profile, written by the service as part of
this computer's profile and swapped in atomically by the profile COMMIT. At most **262,144 bytes** (author). Byte-exact
example: `fixtures/section_example.json` (`cbor_hex`, `sha256`, `decoded`).

| key | type | content |
|---|---|---|
| `v` | uint | layout version, **1**. Additive changes (new keys, new values) do not change it. |
| `pages` | [Page] | 1–16 pages in order. The first is the **Quick Actions page** (the root); every other page is a **folder page**. |

`Page`:

| key | type | content |
|---|---|---|
| `id` | text | 1–32 bytes matching `[A-Za-z0-9_-]+`, unique among the pages |
| `cols`, `rows` | uint | 1–6 each |
| `buttons` | [Button] | 0–36, in (`y`, `x`) order. A folder page's cell (0, 0) holds the Back tile and no button. |

`Button` (optional keys are absent at their default; the service never writes a default):

| key | type | content |
|---|---|---|
| `id` | text | 1–32 bytes matching `[A-Za-z0-9_-]+`, unique across the whole layout (STATE_SET and ACK name buttons by id only) |
| `x`, `y` | uint | the top-left cell, column and row from 0 |
| `w`, `h` (optional) | uint | the span in cells; absent = 1 |
| `kind` | text | `push`, `toggle` or `folder` |
| `label` (optional) | text | 1–48 bytes of UTF-8; absent = no label |
| `icon` (optional) | bytes(32) | SHA-256 of the icon file (`/cache/icons/<hh>/<hex>`, "Icons"); absent = no icon |
| `fill` (optional) | bool | true: the icon is an image that fills the tile body (no label drawn); absent = false: the icon has the glyph size |
| `hue` (optional) | uint | hue index 1–8 (`docs/contracts/theme/README.md` "Hue index"); absent = 0, neutral |
| `bg`, `fg` (optional) | uint | own colours `0xRRGGBB`: `bg` the body, `fg` the glyph and label; each one, when present, wins over the hue-derived colour; absent = from the hue |
| `target` (folders) | text | the id of the page the folder opens |

Page names, actions and anything else the editor holds are not in the section (author: the keyboard shows no page
names). The device never gets what a button does.

**Labels and the keyboard's glyph set** (amended on 2026-11-14, at design's request). When the
service builds `deck.cbor` it replaces every character of a button's `label` that is outside the keyboard's glyph set
with `?` (one `?` per Unicode code point; the replacement comes before the 48-byte limit is applied). The keyboard's
glyph set for tile labels is the glyph set of `type.mono-s`, `ascii-plus` (U+0020–007E, U+00B0, U+00B7, U+2014); its
one definition is `design/tokens/core.json` (`glyph-sets`, used by `type.mono-s` and read by
`firmware/components/ui/fonts/gen_fonts.py`), described in `design/foundations/type.md`
"Glyph sets". The service reads that definition's set and does not restate it. `deck.get` keeps returning the text
the user typed (the stored configuration is never changed). The same replacement applies to STATE_SET `label` and `badge`. The ACK
`reason` is drawn in the toast's text style (`type.text-m`, glyph set `latin1` of the same file), so it is replaced
against `latin1`, not `ascii-plus`. The device draws what it receives (upper-casing a–z as before). Conformance:
`fixtures/label_glyphs.json`.

**Encoding** by the service: canonical CBOR (RFC 8949 §4.2.1 core deterministic encoding; for these keys identical to
`cbor2.dumps(…, canonical=True)`): definite lengths, shortest forms, no tags. Map keys therefore come in the order
`v`, `pages` (top level); `id`, `cols`, `rows`, `buttons` (page); `h`, `w`, `x`, `y`, `bg`, `fg`, `id`, `hue`,
`fill`, `icon`, `kind`, `label`, `target` (button), absent keys skipped. Pages in the configuration's order, buttons
in (`y`, `x`) order. The same configuration therefore always gives the same bytes and the same profile rev, and an
unchanged section is never re-sent. The service writes **no section** (the provider's `build()` is `Ok(None)`) while
the configuration has no button on any page. The device's decoder accepts any valid CBOR encoding.

**Size.** Every key at its maximum: 16 pages of 6 × 6 with 32-byte ids; 36 buttons on the first page and 35 on each
other (cell (0, 0) is the Back tile), each a folder with a 32-byte id, a 48-byte label, an icon, `fill`, hue 8, `bg`
and `fg` 0xFFFFFF and a 32-byte target: **123,830 bytes** (`fixtures/section_worst_case.json`; the generating rule is
`worst_case()` in `fixtures/gen_fixtures.py`). The limit of 262,144 bytes leaves more than twice that for additive
keys. A typical 16-button layout is 1–2 KB (`section_example.json`: 12 buttons, 1,026 bytes).

### Device behaviour when reading the section

Reading never fails start-up, never blocks the UI and never affects safe mode. The section is decoded in the profile
activation callback (link task) into the Deck's own copy; the Deck page is rebuilt from it on the LVGL task. The first
six rows are checked in order and the first that applies decides; the rest apply item by item. `dbg.deck` `why` in
brackets.

| situation | device does |
|---|---|
| neutral profile (activation status NONE) | no layout (`neutral`) |
| the active host profile has no `deck.cbor` (ABSENT) | no layout (`no_section`) |
| TOO_LARGE or UNREADABLE | no layout (`unreadable`) |
| not valid CBOR, or the top level is not a map | no layout (`malformed`) |
| `v` absent or not an unsigned integer | no layout (`malformed`) |
| `v` an unsigned integer other than 1 | no layout (`version`) |
| `pages` absent, not an array, or no usable page | no layout (`malformed`) |
| more than 16 pages | only the first 16 are considered |
| a page that is not a map; whose `id` breaks the rule or repeats an earlier page's; whose `cols` or `rows` is not 1–6 | that page is skipped; the first usable page is the root |
| `buttons` absent or not an array | the page has no buttons |
| more than 36 buttons | only the first 36 are considered |
| a button that is not a map; whose `id` breaks the rule or repeats one anywhere earlier in the layout; whose `x`, `y`, `w`, `h` are not unsigned integers or put the footprint outside the grid; that overlaps an earlier button of its page; that covers cell (0, 0) of a folder page; whose `kind` is absent or not text | that button is skipped |
| `kind` text other than the three | drawn and pressed as `push` |
| `label` not text / longer than 48 bytes | no label / cut to 48 bytes at a character boundary |
| `icon` not a 32-byte string | no icon |
| `fill` not a bool | false |
| `hue` not an unsigned integer, or above 8 | 0 |
| `bg` or `fg` not an unsigned integer, or above 0xFFFFFF | that key absent |
| a folder whose `target` is absent, not a usable page, or the root | drawn as a folder; a tap does nothing |
| any other key, at any level | ignored |

## Icons

* **Files.** Every icon is a file in the theme contract's image format (`docs/contracts/theme/README.md` "Image
  files", 12-byte `M80I` header): **fmt 2** (alpha only, tinted on the device) for library icons, **fmt 0** for user
  images without transparency, **fmt 1** for user images with any pixel of alpha below 255. The name is the SHA-256 of
  the whole file, header included, as 64 lowercase hex digits.
* **Path** (author): `/cache/icons/<hh>/<sha256 hex>`, `<hh>` = the first two hex digits of the hash. Spreading the
  files over 256 directories keeps every FAT directory short (a flat directory of a few hundred 64-character names
  is scanned linearly on every open; the worst case is 16 profiles × 561 icons). The cache is shared by every profile
  and is not part of one.
* **Sizes.** An icon is rendered at exactly the size the keyboard draws it, so the device never scales: a library
  icon or a glyph-size image at **g × g**, g = the glyph side of the button's page (`fixtures/grid.json`
  `glyph_by_cell`: 152, 74, 48, 36, 28, 24 for 1 to 6 cells per side; on a page whose columns and rows differ, the
  shorter cell side decides); a `fill` image at the tile body's size (span included). The same source on pages of
  different sizes is two files.
* **Assets.** The `deck` provider's `SectionContent.assets` lists every distinct icon file the section references:
  `remote` `/cache/icons/<hh>/<hex>`, `sha256`, `size`, `local` (the service's rendered copy). The profile sync uploads
  the ones the device lacks before the COMMIT (built), so a committed layout always finds its icons. A local file that
  is missing or does not match is left out by the sync (built: logged); the device then draws that tile without its
  icon.
* **Drawing.** The device draws an icon at its own size centred on the tile's glyph box (`grid.json`), or, with `fill`,
  at the body's top-left clipped to the body and its `radius.tile` corners, with no label. fmt 2 is drawn in the
  tile's content colour (theme "Image files"; `hue-<n>` or `hue-<n>-on` on a solid block; `fg` when present); fmt 0
  and 1 are never tinted. A file that is missing or fails the header rules counts as no icon.
* **Clean-up on the device.** In its `on_store_changed` callback (after every COMMIT, FORGET and eviction) deck-fw
  collects every icon hash referenced by the `deck.cbor` of every cached profile (`profile_each_section("deck", …)`)
  and of every staged `/hosts/<id>/.incoming/deck.cbor` (a sync in progress uploads its icons after staging its
  section and before its COMMIT), then removes every other file under `/cache/icons/` and empty subdirectories. A file
  named by a STATE_SET only is not kept.
* **Rendering on the computer** (deck-host). Library icons come from the icon library (`host/assets/icons/`, Lucide
  1.72.0, ISC, `design/foundations/icons.md`). A user image is imported once (`deck.set` with a path): decoded,
  scaled so its longer side is at most 448 px (the largest tile body), stored as PNG under its SHA-256 (`img:<hex>`),
  then rendered per use. Rendered files are cached by (source, width, height, format) and rendered again only when
  missing; at start the service removes rendered files the configuration no longer references.

### What Deck needs from `m80-image`

For the imaging contract (`docs/contracts/imaging/`, `host/crates/m80-image`) to provide; Deck defines no API of that
crate and wraps it behind its own renderer so its tests run with a fake. The functions that serve each operation are
listed in `docs/contracts/imaging/README.md` "What serves Quick Actions".

| # | operation | Deck uses it for |
|---|---|---|
| 1 | Rasterise an SVG to an **alpha mask** of N × N (N 8–152): the viewBox scaled uniformly to fill N × N, anti-aliased, the shape's coverage as alpha, colour ignored (Lucide: 24 × 24 viewBox, `stroke="currentColor"`, stroke width 2 scaling with the size) | library icons (fmt 2), library previews |
| 2 | **Decode** a user image to RGBA8 with straight alpha: PNG, JPEG (EXIF orientation applied), SVG (rendered with its longer side at 448 px); refuse files over 20 MiB or 40 megapixels and anything undecodable with an error, never panic; SVG without external resources (no file or network access, no images by reference) | image import, image icons, previews |
| 3 | **Cover-resize**: scale RGBA8 so it covers W × H, crop the centre, good downsampling (area or Lanczos) | glyph-size image icons (square), `fill` images (the body's aspect), image previews |
| 4 | **Fit**: scale RGBA8 down (never up) so its longer side is at most L (448) | the normalised stored image |
| 5 | **Encode M80I** fmt 0, 1 and 2 exactly as the theme contract's "Image files": RGB565 little-endian by the theme's snap formula (rounding, **no dithering** for icons); fmt 1 = the fmt 0 plane then one alpha byte per pixel, colour straight (not premultiplied), 0 where alpha is 0; fmt 2 = the alpha bytes | every icon file |
| 6 | **Has transparency**: whether any pixel's alpha is below 255 | fmt 1 versus fmt 0 |
| 7 | **Encode PNG** from RGBA8, and from an alpha mask as white with that alpha | `deck.icons.preview`, the stored images |
| 8 | **Determinism**: identical input and parameters give byte-identical output on every run of the same crate version | stable icon hashes: no re-upload and no new profile rev after a restart |

Deck names files itself (SHA-256 over the encoded bytes with `sha2`, already a dependency); it needs no hashing from
the crate. Dithering, darkening and the contrast check are the wallpaper pipeline's, not Deck's.

## The Deck screen (firmware)

`UI_SCREEN(deck, .order = 300, .name = "deck", .title = "Quick Actions", .no_dock = true, .create = …, .refresh = …)`:
the third pager page (Home 100, Stats 200, plugin pages after it, Settings 900). The page has no header and no
reserved navigation height; the dock is not shown on it (`no_dock`, the same rule as Settings until the design's
navigation strip replaces the dock). Colours only from theme tokens, except a button's own `bg`/`fg` and the pixels of
fmt 0/1 images.

### Grid geometry

Per axis with n cells (`design/components/keyboard/tile.md` "Grid"): gap 12 for n ≤ 4, else 8; cell =
⌊(448 − (n − 1) · gap) / n⌋; spare = 448 − (n · cell + (n − 1) · gap); the grid starts at 16 + ⌈spare / 2⌉; cell c
starts at start + c · (cell + gap). Glyph side g = the nearest even integer to 0.34 × the shorter cell side
(`2 · ⌊(17 · side + 50) / 100⌋`). A label shows when the cell is 80 px or more on both axes; glyph, 8 px, then the
20 px label form one block centred in the tile body (an odd spare pixel above and to the left); the label is at most
cell − 16 wide, upper case in `type.mono-s`, cut with "..." when longer. A span keeps the single-cell glyph and
label, centred in the span. **`fixtures/grid.json`** holds the axes, the glyph sizes and worked cases (screen
coordinates) for every lane: the firmware draws them, the editor's preview draws them at 0.85, the service renders
icons at their glyph size.

### Views

| situation | the Deck page shows |
|---|---|
| a layout, computer attached (`appstate_linked()`) | the grid of the current page |
| a layout, no computer attached (15 s of silence) (author) | the grid; push and toggle tiles in the **Unavailable** look (`tile.md`), with no pressed look and no INPUT; a tap raises the information toast "<Label> needs the computer" (`sd_toast(SD_TOAST_INFO, …)`); folder and Back tiles work as usual |
| no layout, no computer attached | the empty state "No computer connected" / "QUICK ACTIONS COME FROM THE COMPUTER" (`design/components/keyboard/empty-state.md`, reference `deck-none`) |
| no layout, computer attached (author) | the empty state "No Quick Actions yet" / "ADD BUTTONS IN THE APP" (design request 8) |

"No layout": the neutral profile is active (before any handshake since start-up, this computer's profile not yet on
the keyboard, no SD card), or the active profile's section is absent or unusable ("Device behaviour when reading the
section"). Changing view is one repaint of the grid area (design: 87 %, one-off). A new layout (any activation whose
section differs) is one full repaint; an identical one repaints nothing.

### Tiles

Looks, layers and sizes are `design/components/keyboard/tile.md` (states, badge, progress, full-colour image, the
`tile-style` and `radius` switches) with these rules:
* Content colour (fmt 2 glyph, label): per state from that table. With own colours the body is `bg` and the glyph
  and label are `fg`, or `color.text` when only `bg` is given (`tile.md`); `fg` alone keeps the hue's body.
* Own colours (`bg`/`fg`) replace the **idle** look, and for a toggle the **on** look (author); off, pressed, long
  press, acknowledged and unavailable keep their standard looks.
* A toggle shows off until a STATE_SET says on. On and off follow STATE_SET only, never the press.
* Badge: STATE_SET `badge`, at most 3 characters drawn; progress: STATE_SET `progress` on push tiles; both hidden while
  pressed, acknowledged or unavailable.
* Labels: the live label (STATE_SET) or the layout's, upper case (ASCII a–z only); characters outside `type.mono-s`'s
  glyph set never reach the keyboard: the service has replaced them with `?` ("Profile section `deck.cbor`", Labels
  and the keyboard's glyph set).

### Pages and folders

* The first page is the Quick Actions page. Every other page is a **folder page** (author): its cell (0, 0) is the
  **Back** tile (`tile.md` "Back"), no page indicator, a swipe does nothing (deck-fw keeps the pager from scrolling
  while a folder page is shown, e.g. by not chaining horizontal scrolls from its page content to the pager).
* A folder tile opens its target on release inside the tile; Back returns to the page it was opened from. The Deck
  keeps a stack of open pages (at most 16; opening a 17th forgets the oldest above the root). Neither sends INPUT;
  each change sends PAGE.
* A host PAGE (the `page` action) opens the named page the same way (the first page closes every folder). It never
  switches the pager to the Deck and never wakes the display (author).
* After an activation the page shown stays if its id still exists, with the stack entries that still exist; else the
  first page. Leaving the Deck in the pager (from the first page) keeps its page.

### Touch and presses

| moment | tile | INPUT |
|---|---|---|
| touch down on a push or toggle tile | pressed look at once | `down` with a new `press` id (from 1 at boot, +1 per press) |
| held 500 ms, still inside | long-press look until release | `long` — the **run event** |
| released inside | the look of the current state | `up` — the run event if there was no `long` |
| moved off the tile before release, or the pager starts to scroll | the look of the current state | `cancel` |

The first touch on a dark or dimmed screen only wakes (power feature) and never presses a tile. Unavailable tiles
take no press. `t_ms` is the device's uptime at the event.

### Feedback on the keyboard

deck-fw waits for the ACK of each run event it sent (up to 8 at once; a ninth forgets the oldest silently):

| what arrives | the tile | toast (`sd_toast`) |
|---|---|---|
| ACK `ok` true, `running` true | the acknowledged-ok flash (300 ms, `motion.flash`), then the current look; keeps waiting with no time limit | — |
| final ACK `ok` true | the acknowledged-ok flash | only after a `running` ACK of that press: Finished, "<Label> finished" (author: quick runs flash only, `tile.md`) |
| final ACK `ok` false | the acknowledged-failed flash | Failed, "<Label> failed: <reason>", or "<Label> failed" without `reason` |
| no ACK of that press 5 s after its run event (author) | the acknowledged-failed flash | Failed, "<Label> failed: no reply" (`design/patterns/absent-data.md`); a later ACK of that press is ignored |

`<Label>` is the label as shown (live or layout), or "Button" when the tile has none. A `reason` longer than 48 bytes
is cut to 48 at a character boundary. An ACK whose press is not awaited is ignored. Waiting presses are forgotten at
every activation and when the link counts as lost. An ACK flash while the finger is still down returns to the pressed
or long-press look afterwards.

*Amended on 2026-11-15 (design hand-off):* the toast is one line of 384 px; when "<Label> failed: <reason>" does not
fit, `sd_toast()` cuts the **label** with "..." to the room " failed: " and the reason leave (never under 126 px), and
only then the line (`design/components/keyboard/toast.md` "Room"; `docs/contracts/settings-device/` "Amended on
2026-11-15"); "<Label> finished" and "<Label> needs the computer" cut the label the same way. deck-fw passes the
joined text as before; the reasons it receives are the keyboard's ("The keyboard's reasons", under "Action types").

### Live state, PAGE, theme

* STATE_SET (`channel.md`): per button id, each key set / reset to the layout's value with `null` / left unchanged
  when absent; ids the layout lacks are ignored; every activation clears all live values.
* PAGE to the host on every change of the page shown, and once after every activation with a layout.
* A theme change recolours every tile with no activation (theme seam, `UI_ON_THEME` for anything styled by hand).
* Repaint budget: `design/screens/keyboard/quick-actions.md` "Repaint budget" (one cell per press, release, flash,
  STATE_SET; badge and progress boxes only; full repaint for a folder change and a new layout).

### Diagnostics and test hooks

`dbg.deck` (control GET): `{"why": null | "neutral" | "no_section" | "unreadable" | "malformed" | "version",
"view": "grid" | "no_computer" | "no_layout", "attached": bool, "pages": uint, "page": text | null, "stack": [text],
"tiles": [Tile], "press": uint, "waiting": [{"press": uint, "button": text, "running": bool}], "inputs": uint,
"acks": uint, "icons_removed": uint}`; `Tile` = `{"id": text, "x": uint, "y": uint, "w": uint, "h": uint, "kind":
"push" | "toggle" | "folder" | "back", "look": "idle" | "pressed" | "long" | "on" | "off" | "back" | "ack_ok" |
"ack_failed" | "unavailable" | "custom", "label": text, "hue": uint, "icon": "none" | "glyph" | "image" | "fill" |
"missing", "badge": text | null, "progress": uint | null}`, the tiles of the page shown in (`y`, `x`) order (Back
included with id `""`). `why` is null with a layout. `press`: the last press id; `inputs`, `acks`: counted since boot;
`icons_removed`: files the clean-up removed since boot.

`dbg.deck_act` (control SET, any build; deck-fw's own test hook, like theme's `dbg.theme_act`):
`{"source": "neutral" | "cache" | "sync", "path": text | null}` calls deck-fw's `on_activate` exactly as the profile
component would, with the file at `path` on the card as the section (ABSENT for null or a missing file, TOO_LARGE
above 262,144 bytes, UNREADABLE on an I/O error); `{"gc": true}` runs the icon clean-up as `on_store_changed` would;
ERR 2 naming the key for anything else.

## Actions (service)

### Configuration and storage

The configuration (pages, buttons, actions, `imported` marks), the live states, the run log, imported images and
rendered icons are kept next to the config file, like the profile store: `<config dir>/deck/config.json` (`{"v": 1,
"rev": uint, "pages": [PageCfg]}`), `state.json`, `log.jsonl` (the last 500 entries), `images/<sha256>.png`,
`icons/<sha256>` (the assets' `local`). Files are replaced through a temporary file renamed into place. A service
without a config directory (the in-process test harness) keeps everything in memory and its files in a temporary
directory. An unreadable `config.json` at start gives the default configuration (one empty 4 × 4 page `main`, rev 0),
is logged and kept as `config.json.bad`.

`[deck]` in config.toml (validated at load): `executor = "system" | "record"` (default `system`); `record_file`
(absolute path, required with `record`). Tests inject an executor instead (`ServiceOptions::extensions`, `Box<dyn
Executor>`).

### Running a press

The deck feature handles INPUT EVTs (channel 5, method 3) of the current session only after that session's ACTIVE
(channel 7, built) named this computer's `host_id`; before that they are logged and ignored. Each INPUT is also sent
as the `deck` notification `input`. The button id is looked up in the **current stored configuration** (what the
editor shows), whatever layout the keyboard still shows.

| event | the service |
|---|---|
| `down` | remembers the press; passes it to a plugin type's `on_input` |
| `long` | runs the button's action (the run event) |
| `up` | runs it, unless this press had `long`; passes it to `on_input` |
| `cancel` | nothing beyond `on_input` (a run started at `long` goes on) |

A run event is refused, with no run, in this order of checks: the id is not a button of the configuration
(`not configured`); a folder (ignored: no ACK, the keyboard sends none); no action (`no action`); `imported`
(`not tested on this computer`); the computer is locked (`computer locked`, the executor's `session_locked()` sampled
now); a run of this button has not ended (`still running`, author); the action's type is not available
(`action not available`). A refusal is acknowledged at once (`ok` false, `reason` as quoted), logged with `result`
`refused` and `ms` null, and notified. *Amended on 2026-11-15 (design hand-off):* "as quoted" is the log's and the
app's `detail`; the ACK's `reason` is the keyboard's form of it ("The keyboard's reasons" under "Action types":
`not tested here` for `not tested on this computer`, `not available` for `action not available`, the others as
quoted).

A run: if it has not ended **2 s** after the run event, ACK `{"ok": true, "running": true}`; when it ends, first the
STATE_SET it caused (a toggle flip), then the final ACK (`ok`, and `reason` = the failure detail cut to 48 bytes at a
character boundary; *amended on 2026-11-15:* the keyboard's form of the detail, "The keyboard's reasons", then cut),
then the log entry (with the full `detail`) and the `result` notification. The service never stops a run it started: a
program keeps running after the service stops (its end is then not logged).

### Toggles and live state

GAPS row 16, decided: **a toggle's on/off is the service's**, per action type (`ActionType.state`, `ipc.md`):
* `press` (every built-in type): the service flips the toggle after every run that **ends ok** (a failed or refused
  run changes nothing, so a failed toggle never looks done); initial state off; kept in `state.json` across restarts.
* `reported` (plugin types): the type sets it with `DeckActions::set_state` ("Seams"); runs do not flip it.

Live state = a toggle's `on` and any `label`, `hue`, `badge`, `progress` a plugin type set. The service sends it as
STATE_SET (a) when it changes, before the ACK of the run that changed it, and (b) after every ACTIVE of the session
that names this computer, one STATE_SET per button with any live value (the device clears live state at every
activation). Never before the session's first such ACTIVE. `deck.set` drops the live state of buttons that are gone
or no longer toggles (their `on`). `deck.get` shows it per button (`state`); changes are notified (`state`).

### Action types

| type | params and rules (`deck.set` checks; `data.key` `…action.params.<member>`; "existing" is checked only for an action that is new or changed, `ipc.md`) | run | failure details |
|---|---|---|---|
| `command` | `program`: absolute path (`absolute`) of an existing file (`missing`), ≤ 1024 bytes (author); `args`: ≤ 64 texts of ≤ 4096 bytes, no NUL, default `[]`; `cwd`: absolute path of an existing directory, default the user's home; `env`: ≤ 32 names `[A-Za-z_][A-Za-z0-9_]{0,63}` → texts ≤ 4096 bytes, no NUL, added to the service's environment | executes `program` with exactly `args` as argv[1…], **no shell**; stdin empty; stdout and stderr into one pipe, drained, its last 4096 bytes kept (for `deck.test` `log`); ends when the process exits: code 0 ok | `exit code <n>`; `stopped by signal <n>`; `program not found`; `program not executable`; `argument cannot be passed safely` (Windows, a `.bat`/`.cmd` program, Rust std's refusal); other spawn errors: the OS message |
| `open` | `target`: 1–2048 bytes, an absolute path of an existing file, folder or app (`missing`), or a URL `<scheme>:<rest>` with a scheme of 2 or more characters `[A-Za-z][A-Za-z0-9+.-]+` | asks the OS to open it as a double-click would: macOS `/usr/bin/open` with `target` as its only argument (executed directly); Windows `ShellExecuteW` "open"; others `xdg-open` | `cannot open <target>` (cut) |
| `hotkey` | `keys`: 0–4 modifiers from `ctrl`, `alt` (Option), `shift`, `meta` (Command on macOS, the Windows key on Windows), each at most once, then exactly one key: `a`–`z`, `0`–`9`, `f1`–`f20`, `space`, `tab`, `enter`, `esc`, `backspace`, `delete`, `insert`, `home`, `end`, `pageup`, `pagedown`, `up`, `down`, `left`, `right`, `minus`, `equal`, `bracketleft`, `bracketright`, `backslash`, `semicolon`, `quote`, `comma`, `period`, `slash`, `grave` (positions of a US layout) (`keys`) | presses the modifiers in the order ctrl, alt, shift, meta, the key, then releases in reverse, as key events of this user's session | `needs Accessibility permission` (macOS, not granted); `not supported on this computer` |
| `media` | `key`: `play_pause`, `next`, `previous`, `stop`, `volume_up`, `volume_down`, `mute` | one media key press | as `hotkey`; `stop` on macOS: `not supported on this computer` |
| `text` | `text`: 1–4096 bytes, no NUL | types the text as Unicode key events; `\n` as Return | as `hotkey` |
| `page` | `page`: a page id of the same configuration | sends PAGE `{"page"}` to the keyboard | `no keyboard` (not linked, or no `deck` capability) |
| `multi` | `steps`: 1–16 actions of any type except `multi`; `delay_ms`: 0–10000, default 0 | the steps in order, `delay_ms` between them, stopping at the first failure | `step <k>: <detail>` (k from 1) |
| plugin (`<plugin>.<name>`) | the type's `validate` | the type's `run` | the type's detail |

**The keyboard's reasons** (*amended on 2026-11-15, design hand-off*; `design/foundations/wording.md` "Toast reasons
(keyboard)"). The failure details above, and the refusal texts of "Running a press", are the `detail` of `deck.log`,
`deck.test` and the `result` notification, unchanged: the app's activity list keeps the code, the signal, the step and
the system's own message. The ACK `reason` the keyboard shows is the short form below — lower case, no full stop, no
code, no signal name, at most 190 px of `type.text-m` for a reason of ours — and is then replaced against the toast's
glyph set and cut to 48 bytes as before. deck-host maps the detail when it builds the ACK:

| `detail` (log, IPC) | ACK `reason` (keyboard) |
|---|---|
| `not configured` | `not configured` |
| `no action` | `no action` |
| `not tested on this computer` | `not tested here` |
| `computer locked` | `computer locked` |
| `still running` | `still running` |
| `action not available` | `not available` |
| `exit code <n>` | `program error` |
| `stopped by signal <n>` | `was stopped` |
| `program not found` | `program not found` |
| `program not executable` | `program cannot run` |
| `argument cannot be passed safely` | `unsafe argument` |
| `needs Accessibility permission` | `needs permission` |
| `not supported on this computer` | `not supported here` |
| `no keyboard` | `no keyboard` |
| `cannot open <target>` (cut) | `cannot open <target>` (as the detail; the target is the person's own text) |
| other spawn errors: the OS message | the OS message, as it is |
| `step <k>: <detail>` | the step's own reason by this table, without "step <k>: " (`step 2: exit code 1` → `program error`) |
| a plugin type's detail | as it is |

A reason that is not ours (the OS message, a plugin's detail, "cannot open <target>") may be longer than 190 px; the
keyboard's toast then cuts it by the room rule ("Feedback on the keyboard"). A failure with no detail sends no `reason`
("<Label> failed"). `no reply` is the keyboard's own (no ACK in 5 s), never sent.

`deck.actions` lists them with their JSON-Schemas (`fixtures/ipc_deck_actions.json`). Every type runs with the
service's user, its rights and its session; nothing is elevated.

### Executor

Everything that touches the computer goes through one trait, internal to deck-host but normative in shape (a fake is
how every service test runs actions, the recorder is how the cross-stack suite does):

```rust
// host/crates/m80d/src/features/deck/exec/mod.rs
pub struct CommandSpec { pub program: std::path::PathBuf, pub args: Vec<String>,
                         pub cwd: Option<std::path::PathBuf>, pub env: Vec<(String, String)> }
pub enum ProcessEnd { Exited(i32), Signalled(i32) }
pub struct Finished { pub end: ProcessEnd, /** the last 4096 bytes of stdout + stderr */ pub output: Vec<u8> }
/// The failure detail ("program not found", ...).
pub struct ExecError(pub String);
pub enum MediaKey { PlayPause, Next, Previous, Stop, VolumeUp, VolumeDown, Mute }

pub trait Executor: Send + Sync + std::fmt::Debug + 'static {
    /// Starts `cmd` directly (argv, never a shell). Resolves when the process ends; dropping the future never
    /// stops the process (its output keeps being drained and discarded).
    fn command(&self, cmd: CommandSpec) -> crate::feature::BoxFuture<'static, Result<Finished, ExecError>>;
    fn open(&self, target: &str) -> Result<(), ExecError>;
    /// `keys` as validated: modifiers, then the key (Action types, `hotkey`).
    fn hotkey(&self, keys: &[String]) -> Result<(), ExecError>;
    fn media(&self, key: MediaKey) -> Result<(), ExecError>;
    fn type_text(&self, text: &str) -> Result<(), ExecError>;
    /// The session is locked, or another user has the console, now. Sampled at every run event.
    fn session_locked(&self) -> bool;
}
```

| implementation | where | notes |
|---|---|---|
| `SystemExecutor` macOS | `exec/macos.rs` (`#[allow(unsafe_code)]`, like power's idle source) | processes with `std::process`/tokio; key events with `CGEventCreateKeyboardEvent` + `CGEventPost`, media keys as system-defined events, text with `CGEventKeyboardSetUnicodeString`; hotkey, media and text first check `AXIsProcessTrusted()` (else `needs Accessibility permission`); lock: `CGSessionCopyCurrentDictionary` (the probe of `features::power::idle::macos::session_locked()`, which may be called) |
| `SystemExecutor` Windows (untested, like power's) | `exec/windows.rs` | `CreateProcessW` through Rust std; `SendInput` (virtual keys, `KEYEVENTF_UNICODE` for text, `VK_MEDIA_*`, `VK_VOLUME_*`); `ShellExecuteW`; lock: `WTSQuerySessionInformationW` (`WTSSessionInfoEx`, `WTS_SESSIONSTATE_LOCK`) |
| `SystemExecutor` other OS | `exec/mod.rs` | `command`, `open` (`xdg-open`); the rest `not supported on this computer`; never locked |
| `FakeExecutor` | tests | records every call, scripted results and durations, a `locked` switch |
| `RecordExecutor` (author) | `[deck] executor = "record"` | runs nothing: appends one JSON line per call to `record_file` (`{"t_ms", "op": "command" \| "open" \| "hotkey" \| "media" \| "text", …the call's arguments}`); every call succeeds at once, except a `command` whose program's file name is `false` (exit code 1); `session_locked()` is true while the file `<record_file>.locked` exists |

### The run log

Every run and refusal (presses and `deck.test`) is one `LogEntry` (`ipc.md`), written when the run ends (author: tests
too, `source` `test`). The last 500 are kept in `log.jsonl` across restarts; `deck.log` reads them, `deck.log_clear`
removes them (GAPS row 13). The entry holds the action as configured (no secret marking exists yet: open point).

## Safety rules

Normative for deck-host; the acceptance tests check each one.
1. **The keyboard never holds what a button does.** The section and channel 5 carry ids, labels, icons and colours
   only; a press names a page and a button. A compromised keyboard can at worst press buttons the user configured.
2. **Actions come only from this computer's local configuration**, written through IPC by the local user
   (`deck.set`, and `profile.import` through the deck provider; the IPC socket is the user's own,
   `host/docs/IPC.md`). Nothing else writes it: no channel message, no plugin (plugins add action *types*; a plugin
   action runs only when the user put it on a button).
3. **No shell.** `command` executes the program with an argument vector; no string is ever interpreted by a shell or
   expanded (no globbing, no variables, no `~`), unless the user chose their shell as `program` and gave it the
   arguments. `program` and `cwd` are absolute paths. On Windows a `.bat`/`.cmd` program runs only when Rust std can
   pass every argument safely.
4. **Imported buttons do not run** until tested or confirmed on this computer (GAPS row 17, "Import and export"): a
   press is refused `not tested on this computer`.
5. **A locked computer refuses presses**: every run event while `session_locked()` is true is refused `computer
   locked`, for every button (the design asks for no per-button choice). `deck.test` is not affected (it is asked by
   the person at the computer).
6. **The run is the one the editor shows**: the button id is looked up in the current stored configuration; an unknown
   id is refused. A press acts only after this session's ACTIVE named this computer.
7. **One run per button at a time**; every run event is acknowledged (refusal at once, `running` after 2 s, the final
   ACK at the end), so the keyboard always learns what happened.
8. Everything runs as the service's user, never elevated, with the service's environment plus the action's `env`.

## Import and export

GAPS row 17, decided. The `deck` provider's profile part (`docs/contracts/profiles/README.md` "Export archive"),
`fixtures/deck_part_example.json`:

| member | type | meaning |
|---|---|---|
| `format` | uint | 1 |
| `pages` | [PageCfg] | the configuration, without the read-only members (`icon`, `imported`, `state`) |
| `images` | {sha256 hex: base64 text} | every stored image an `icon_src` `img:<hex>` names, its PNG bytes |

* `export()`: the part above. If the images would exceed 3 MiB of base64 (the archive is capped at 4 MiB), it fails
  with "Quick Actions images too large to export" (profile.export then fails naming the section).
* `check_import(part)`: the rules of `deck.set`, except that no file system path is checked for existence; `format`
  1; every `img:` named has its image in `images`, which decodes and hashes to its key. A refusal names the first
  problem; nothing changes.
* `apply_import(Some(part))`: stores the images, replaces the configuration (`rev` + 1), sets **`imported` true on
  every button that has an action**, clears all live state, renders the icons, calls `changed("deck")`, notifies.
  `apply_import(None)` (the archive has no part): the default configuration, live state cleared.
* An `imported` mark is cleared by `deck.test` with that `button` and its stored action (whatever the outcome), by a
  `deck.set` that changes the button's action, or by a `deck.set` carrying `"imported": false` for it, which the
  editor sends for an imported button the person opened in the inspector before saving ("re-saved"). Otherwise it
  stays, so an editor that drops the member never unmarks a button (`ipc.md`). The editor shows the mark (design
  request 10).

## Seams

Stubs are committed by the maintainer with the scaffold, before the lanes branch (`docs/contracts/README.md` "Seams
between lanes"); the owning lane replaces the bodies and keeps every signature.

### Service: plugin action registry (owner `deck-host`; consumer: the plugin runtime, a later wave)

`host/crates/m80d/src/features/deck/actions.rs`, re-exported from the feature module:

```rust
/// How a toggle whose action is of this type decides on or off (GAPS row 16).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StateSource {
    /// The deck feature flips the toggle after every run that ends ok (every built-in type).
    Press,
    /// The action type reports it with `DeckActions::set_state`.
    Reported,
}

/// A plugin action type as `deck.actions` lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct ActionTypeInfo {
    /// `<plugin>.<name>`: `[a-z0-9_-]+` "." `[a-z0-9_.-]+`, at most 64 bytes, starting with `plugin` and a dot.
    pub id: String,
    /// The Action select's label, 1-48 bytes.
    pub name: String,
    /// The plugin id.
    pub plugin: String,
    /// JSON-Schema of `params` in the form subset (ipc.md "ActionType").
    pub params: serde_json::Value,
    pub state: StateSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputEv { Down, Up, Long, Cancel }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunSource { Press, Long, Test }

/// One run, as the action type sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunCtx {
    /// The button id; None for a `deck.test` without `button`.
    pub button: Option<String>,
    pub source: RunSource,
}

/// How a run ended. `Failed` carries the detail ("Failed: <detail>"; the ACK reason is it cut to 48 bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunOutcome { Ok, Failed(String) }

/// `params` refused by `validate`: the member (a path below `params`, e.g. "city") and a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParamError { pub key: String, pub message: String }

pub trait ActionType: Send + Sync + 'static {
    fn info(&self) -> ActionTypeInfo;
    /// May `params` be stored (deck.set, profile.import)? No I/O; changes nothing.
    fn validate(&self, params: &serde_json::Value) -> Result<(), ParamError>;
    /// Runs once. Never called again for the same button before the previous run ended.
    fn run<'a>(&'a self, h: &'a crate::service::ServiceHandle, ctx: RunCtx, params: &'a serde_json::Value)
        -> crate::feature::BoxFuture<'a, RunOutcome>;
    /// Every INPUT of a button whose action is of this type, in arrival order, before the run its run event
    /// starts. Must not block.
    fn on_input(&self, h: &crate::service::ServiceHandle, button: &str, ev: InputEv) {
        let _ = (h, button, ev);
    }
}

/// A change of a button's live state. Per member: None = unchanged, Some(None) = back to the layout's value,
/// Some(Some(v)) = set (STATE_SET, channel.md).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StatePatch {
    pub on: Option<Option<bool>>,
    pub label: Option<Option<String>>,
    pub hue: Option<Option<u8>>,
    pub badge: Option<Option<String>>,
    pub progress: Option<Option<u8>>,
}

/// The registry, owned by the deck feature.
pub struct DeckActions { /* ... */ }

impl DeckActions {
    /// Registers a plugin action type (the plugin runtime, when a plugin's computer part loads). Err if the id is
    /// taken, not of the `<plugin>.<name>` form or not starting with `info().plugin`, or the schema is outside the
    /// form subset.
    pub fn register(&self, t: std::sync::Arc<dyn ActionType>) -> Result<(), String>;
    /// Removes every type of `plugin` (its computer part stopped). Buttons keep their actions; their presses are
    /// refused `action not available` until the types are back.
    pub fn unregister_plugin(&self, plugin: &str);
    /// Sets `button`'s live state if its action's type belongs to `plugin` (else ignored and logged). Sent to the
    /// keyboard at once when linked, and again after every handshake. Never blocks.
    pub fn set_state(&self, plugin: &str, button: &str, patch: StatePatch);
    /// The registered type ids, sorted (diagnostics, tests).
    pub fn ids(&self) -> Vec<String>;
}

/// The deck feature's registry, or None if the deck feature is not part of this service.
pub fn actions(h: &crate::service::ServiceHandle) -> Option<std::sync::Arc<DeckActions>>;
```

Rules (normative for deck-host; the plugin runtime may rely on them): built-in types are the deck feature's own and
are never registered (bare ids); `deck.actions` lists built-ins, then registered types by id; `validate` is called by
`deck.set` and `check_import` for actions of that type (an unregistered type's params are stored as they are);
`run` is called at most once per run event, after the refusal checks, and the deck feature applies the 2 s `running`
ACK, the final ACK and the log around it; a type whose `state` is `press` gets its toggles flipped like a built-in's.

**Stub** (maintainer, with the scaffold): the types and trait above; `register` stores types (refusing a taken id,
an id without a dot, or one not starting with `<plugin>.`; the stub does not check the schema), `unregister_plugin`
removes a plugin's types, `set_state` does nothing, `ids` lists them; the scaffolded `DeckFeature` holds an
`Arc<DeckActions>` and `actions(h)` returns it.

The firmware side adds no seam: deck-fw only consumes existing ones.

### Seams this contract uses

| lane | calls | owned by | until that is on `main` |
|---|---|---|---|
| deck-fw | `PROFILE_SECTION(deck_section, .name = "deck", .max_bytes = 262144, .order = 200, .on_activate = …, .on_store_changed = …)` (after theme's order 100, so a profile's theme is in place when its layout is drawn); `profile_each_section("deck", …)`; `profile_active()` (`profile.h`) | profiles-fw (built, in the wave-2 firmware integration) | tested through `dbg.deck_act` regardless |
| deck-fw | `sd_toast(SD_TOAST_FAILED / SD_TOAST_FINISHED / SD_TOAST_INFO, text)` (`sd_rows.h`) | settings-device-fw (built, same integration) | the stub logs the text |
| deck-fw | the theme seam: `ui_color`, `ui_style_bg/_text/_border`, `UI_ON_THEME`, `ui_switch(UI_SWITCH_TILE_STYLE)`, `ui_radius(UI_RADIUS_TILE)`, `UI_TK_HUE_FIRST`/`UI_TK_HUE_STRIDE`, `UI_TK_HUE_NEUTRAL*`; type roles `ui_font(UI_TYPE_MONO_S)`, `UI_TYPE_TEXT_M` (`ui_theme.h`, `ui_screen.h`) | theme seam (built) | — |
| deck-fw | `UI_SCREEN(… .no_dock = true …)`; `appstate_linked()`; `M80_CHANNEL(.chan = 5, .cap = "deck")`; `M80_SETTING` for `dbg.deck`, `dbg.deck_act` | UI core (`no_dock` from the wave-2 firmware integration), m80reg (built) | — |
| deck-host | `profile::sections(h)` → `register` the `deck` `SectionProvider` (`max_bytes` 262144; `build`, `export`, `check_import`, `apply_import`) and `changed("deck")`; `h.feature::<ProfileFeature>()` → `get()`, `subscribe_notes()` (delivery); channel 7 ACTIVE EVTs in `on_event` (read only) | profiles-host (built) | — |
| deck-host | the `m80-image` crate (`docs/contracts/imaging/`; operations above) | the Home wave's imaging lane | its stub (committed with the imaging scaffold) and deck-host's own fake renderer in every test |
| deck-host | m80-sim's profile channel (`m80_sim::chan::profile::cached`, the sim's SD directory) to read the active `deck.cbor` in its channel 5 module | profiles-host (built) | — |
| deck-ui | its own client method `deckProfileName()` → `profile.get` → `name` (null on any error), for "<computer> only" and the trust notes | — (IPC only) | — |

## Lanes and ownership

| lane | branch | may touch |
|---|---|---|
| firmware | `deck-fw` | `firmware/components/deck/**` (the Deck screen, section decoder, tiles, pages and folders, press handling and feedback, live state, the channel 5 handler and `"deck"` capability, icon loading and the icon cache clean-up, the Back/check/x/monitor glyphs it draws — generated from `design/assets/icons/lucide/` with a script in the component, at most 128 KiB of flash —, `dbg.deck`, `dbg.deck_act`, its `test_host/`), `tests/test_m80fw_deck*.py` |
| service | `deck-host` | `host/crates/m80d/src/features/deck/**` (configuration and validation, the `deck` section provider and encoder, icon rendering through `m80-image`, the icon library loader, press handling, toggles and live state, the executors, the run log, the plugin action registry, delivery, IPC), `host/crates/m80-ipc/src/api/deck.rs`, `host/crates/m80ctl/src/cmd/deck.rs`, `host/crates/m80-proto/src/chan/deck.rs`, `host/crates/m80-proto/tests/golden_deck.rs`, `host/crates/m80-sim/src/chan/deck.rs`, `host/tests/deck*.rs`, `host/docs/ipc/deck.md` |
| ui | `deck-ui` | `host/ui/src/features/deck/**` (route `{ id: "deck", label: "Quick Actions", order: 60 }`, which replaces the planned entry; the page, tile grid editor, inspector, icon picker, hue picker use, action forms, Test, Activity panel, delivery captions; client and mock slices) |
| assets | `deck-icons` | `host/assets/icons/**` (the Lucide 1.72.0 library as `library.json`, its `LICENSE`, `README.md` with provenance, the script that builds it and its check) |
| integration | maintainer | this contract, the seam stub, the `m80d` `Cargo.toml` lines (request 14), the stub `host/assets/icons/library.json`, `tests/crossstack/test_deck.py`, `docs/protocol/chan-5-deck.md`, the registry lines |

Registry lines and stubs: `tools/new-feature.sh deck --chan 5 --lanes firmware,service,ui,crossstack` (no `contract`
lane: this directory exists), then the plugin action registry stub, `host/assets/icons/library.json` as a copy of
`fixtures/library_test.json` (so `include_bytes!` compiles before deck-icons merges), and the `Cargo.toml` lines.
Lane paths overlap neither each other nor the Home wave's (`firmware/components/{imaging,media,home}/**`,
`host/**/{imaging,media,home}*`, `host/crates/m80-image/**`).

**`host/assets/icons/library.json`** (deck-icons; read by deck-host with `include_bytes!`): `{"format": 1, "packs":
[{"id", "name", "version", "license", "notice"}], "icons": [{"id": "<pack>/<name>", "name": text, "pack": text,
"tags": [text], "svg": text}], "suggested": [id]}` — icons sorted by `id`, `svg` the vendored file byte for byte
(lucide-static 1.72.0 `icons/<name>.svg`), `tags` from the package's tag data, `suggested` the icons an empty search
shows first. `fixtures/library_test.json` is a 14-icon library in this format.

## Acceptance tests

Firmware (host tests under ASan/UBSan, portable code with the card and the clock behind an injected ops struct;
emulator with an SD image and virtual time, the test acting as the host; `tests/test_m80fw_deck*.py`):
* Decoder host tests: `section_example.json` decodes to `decoded`; every row of "Device behaviour when reading the
  section" (empty file, truncated CBOR, top level an array, `v` absent / 0 / 2 / `"1"`, `pages` absent / `[]` / 17
  pages, duplicate page and button ids, footprints outside the grid, overlaps, a button on a folder page's (0, 0),
  37 buttons, `kind` `"knob"`, a 49-byte label with a multi-byte character at the cut, a 31-byte icon, hue 9, `bg`
  0x1000000, a folder targeting the root); the worst-case section of `section_worst_case.json` (generated by the
  rule) decodes with 561 buttons and its `sha256`.
* Geometry host tests: every case of `fixtures/grid.json` (body, glyph box and size, label line and width).
* Icon host tests: the theme's `image_fmt0.json`, `image_fmt1.json`, `image_fmt2.json` decode to their pixels; wrong
  magic, a wrong length, fmt 3, `w` 0 and `w` 481 count as no icon; the files of `fixtures/icons.json` load from
  `/cache/icons/<hh>/<hex>`; an fmt 2 icon takes the tile's content colour (`hue-<n>`, `hue-<n>-on` when a toggle is
  on, `fg` when present, `hue-neutral` for hue 0), fmt 0 and 1 are never tinted.
* Press host tests (fake clock): down/long/up/cancel timing (long at 500 ms, not at 499), the run event, press ids
  from 1 and +1 per press, no INPUT for folder, Back and Unavailable tiles; feedback table: `running` then final ok
  → Finished toast, quick ok → no toast, failed with and without reason, a 60-byte reason cut to 48 at a character
  boundary, no ACK for 5 s → "no reply" and a later ACK ignored, an ACK for an unknown press ignored, a ninth waiting
  press forgets the first; waiting presses forgotten at an activation and at link loss.
* Live state host tests: `deck_state_set_*` vectors set, reset (`null`) and keep (absent) each property; unknown ids
  ignored; every activation clears them. Folder stack: open, Back, a 17th page, a host PAGE to the root and to a
  missing id, an activation keeping or dropping the page shown.
* Clean-up host tests (fake `profile_each_section` through the ops struct): referenced files of two profiles kept, a
  staged `.incoming/deck.cbor`'s files kept, others and empty subdirectories removed.
* Emulator: the HELLO capabilities include `deck`; a host REQ of method 1 gets exactly `deck_layout_set_retired_err`
  (seq aside); goldens of the reference states `deck` (4 × 4: idle, on, off, badge, progress, folder tiles), `deck-3x3`,
  `deck-6x6`, `deck-folder`, `deck-none`, and the new "no computer, with a layout" and "No Quick Actions yet", in
  graphite and paper, plus slate for the `glyph` tile style, reviewed against `design/reference/png/keyboard/`
  (icons rendered by the test from the Lucide SVGs at the glyph size); the seam's audit: every filled area of every
  Deck frame is a token of the active theme, except own colours and fmt 0/1 pixels.
* Emulator: touches produce INPUT equal to the `deck_input_*` vectors (seq, `t_ms`, `press` aside), a drag off the
  tile `cancel`, a swipe starting on a tile `cancel` and a page change; on a folder page a swipe changes nothing;
  STATE_SET vectors change exactly one cell; ACK vectors give the flash for 300 ms and the toasts above; PAGE vectors
  in both directions; `dbg.deck_act` with `cache` and `sync` swaps layouts with one full repaint, an identical one
  repaints nothing; applying another theme recolours every tile with no activation; a missing icon file draws the
  tile without icon; with no link for 15 s the tiles turn Unavailable and a tap shows "<Label> needs the computer";
  `{"gc": true}` after removing a profile removes its icons.

Service (`cargo test`; against `m80-sim` with the profile and deck channels; fake executor and fake renderer unless
stated; fixtures from `fixtures/`):
* Golden: every `deck_*` vector decodes to its typed message and encodes back byte for byte (`golden_deck.rs`).
* Encoder: the pages of `ipc_deck_get.json` (with their `icon` hashes) encode to `section_example.json` `cbor_hex`
  byte for byte; the worst-case rule encodes to `section_worst_case.json` `bytes` and `sha256`; no button → `build()`
  is `Ok(None)`; assets: every distinct icon once, `/cache/icons/<hh>/<hex>`, size and local file matching.
* Glyph set: every case of `fixtures/label_glyphs.json`: a label with a character outside the set (`Café`, a CJK
  word, an emoji) arrives in `deck.cbor` as `?` (one per code point), and `deck.get` returns the text typed; the same
  replacement in a STATE_SET `label` and `badge` and in an ACK `reason`; text inside the set is untouched.
* Validation: each `ipc_deck_set_error_*.json` gives its `error` (`code`, `data`); plus a test per row of the
  `deck.set` table and per built-in type rule; nothing stored, no `changed`, no notification on an error; `deck.set`
  of `ipc_deck_set.json` against a service whose stored configuration is that of `ipc_deck_get.json` (its
  `config.json` written before start, so the unchanged actions' paths are not checked) gives its result and calls
  `changed("deck")` once; saving identical content changes no `rev` and calls no `changed`; a new action naming a
  missing program gives `reason` `missing`.
* Icons (fake renderer): library icons at the page's glyph size as fmt 2; images as fmt 1 with transparency, fmt 0
  without; `fill` at the body size; a grid size change re-renders; an unchanged configuration renders nothing after a
  restart; with the real `m80-image` (once on `main`): a Lucide SVG at 36 gives a 1,308-byte fmt 2 file, twice the
  same bytes.
* Presses against m80-sim (the sim's channel 5 module injects INPUT and records STATE_SET, PAGE, ACK): an `up` runs the
  action once (the fake records the exact argv `["/usr/bin/open", "-a", "Terminal"]` for `term`) and gives
  `deck_ack_ok` (seq aside); `long` then `up` runs once; `cancel` runs nothing; every refusal of "Running a press" with
  its reason and log entry; a run of 3 s (virtual time) gives `running` at 2 s, then the final ACK; a failing command
  gives `reason` `exit code 1`, a 60-byte detail gives `deck_ack_reason_cut`'s payload; INPUT before ACTIVE is ignored.
  *Amended on 2026-11-15 (design hand-off):* a failing command gives the ACK `reason` `program error`
  (`fixtures/ack_reason.json`) and the log entry's `detail` `exit code 1`; every row of "The keyboard's reasons" has a
  test (detail → ACK reason, the `multi` step without its number, an OS message and a plugin detail passed as they
  are); the 60-byte detail of `deck_ack_reason_cut` is a plugin type's detail (passed as it is, then cut).
* Toggles: a successful run flips and sends STATE_SET before the ACK; a failed one does not; after a service restart
  and a new handshake the states come back after ACTIVE and not before; `deck.set` dropping a toggle drops its state.
* Executors: `SystemExecutor` argv construction for `command` and `open` per OS (unit tests on the built command, no
  process started); no code path builds a shell command line; the recorder writes the documented JSON lines and honours
  `<record_file>.locked`; hotkey key-name parsing.
* Registry: the stub's rules hold for the real body; a registered fake plugin type is listed (`ipc_deck_actions_plugin.json`),
  validated, run, receives `on_input`, sets state only for its own buttons; unregistering refuses its presses.
* Import and export: `export()` of the `ipc_deck_get.json` state gives `deck_part_example.json`; `check_import`
  refuses a missing image, a bad hash, an invalid button, and changes nothing; `apply_import` gives
  `ipc_deck_get_imported.json` (`delivery` aside); imported presses are refused; `deck.test` with the button clears
  the mark; `deck.set` keeps it only as `ipc.md` says.
* IPC: every other `ipc_deck_*.json` with `params` and `result` (loosely: `png_base64` decodes to a PNG of `size`,
  `t_ms` and `ms` as numbers); `deck.icons.search` against `library_test.json` injected as the library; `deck.log`
  keeps 500 across a restart; `deck.log_clear`; notifications on subscribe (`rev`, then `delivery`) and on each event;
  `delivery` through `waiting` → `sending` → `delivered`, `unsupported` (no `deck` cap), `failed` (a COMMIT error).
* The embedded library (`host/assets/icons/library.json`) loads, ids are unique, every `suggested` id exists.

UI (vitest, mock client answering with `fixtures/ipc_deck_*.json`; `src/features/deck/**`):
* The preview draws `ipc_deck_get.json` with `grid.json`'s geometry at 0.85 (cell rectangles to 0.01 px), tiles per
  the mini-tile looks, Back in the first cell of the Media page, live state (`lights` on).
* Editing: drag to an empty cell, swap, a span needing free cells (invalid drop tooltip), add on an empty cell, the
  keyboard paths of `tile-grid-editor.md`; grid sizes too small disabled; page add, rename, move, delete; Save sends
  `deck.set` with exactly `ipc_deck_set.json`'s params for the same edits; `-32602` from each
  `ipc_deck_set_error_*.json` lands on its field; the client-side validation messages of the design.
* Inspector: hue picker writes `hue`, "Custom colours" with "Use theme colours" clears `bg`/`fg`; icon search through
  `deck.icons.search` (limit 15) and previews tinted by hue; image drop sets a path `icon_src`; each built-in action
  form round-trips its params; a plugin type's form generated from `ipc_deck_actions_plugin.json`; the command trust
  note shows the exact argv; Test calls `deck.test` with `button` and shows the result box.
* Activity panel from `ipc_deck_log.json` (result words "Finished in 12 ms", "Failed: exit code 1", "Refused:
  computer locked"), Clear log → `deck.log_clear`, the `result` notification updates the last-run bar; the
  `delivery` captions; the "Imported" pill from `ipc_deck_get_imported.json`, and Save sends `"imported": false`
  exactly for the imported buttons opened in the inspector; no colour literal in the feature.

Icons (deck-icons): `host/assets/icons/library.json` follows the format above; every icon of lucide-static 1.72.0 is
present with its SVG byte for byte (each SHA-256 recorded in `README.md` against the tarball's
`3d3b3a42…` of `design/assets/icons/README.md`); ids unique and sorted; `LICENSE` present (ISC with the Feather MIT
notice); the design's Quick Actions sample icons (`folder`, `mic-off`, `video`, `focus`, `lock`, `volume-1`,
`volume-2`, `square-terminal`, `globe`, `code`, `mail`, `lightbulb`, `arrow-up-from-line`, `rocket`) present and in
`suggested`; the check script passes.

## Cross-stack scenario

`tests/crossstack/test_deck.py` (integration), `m80d` with `[deck] executor = "record"` and the emulated firmware:
1. `m80ctl deck set` with the pages of `ipc_deck_get.json`, the `cover` image `icon_src` replaced by a test PNG path
   and the programs of `lights` and `deploy` by `/usr/bin/true` and `/usr/bin/false` (`deploy`'s `cwd` dropped:
   `deck.set` checks that new programs exist) → after the profile sync `dbg.deck` shows page `main` with 7 tiles and
   `delivery` is `delivered`; the icons exist under `/cache/icons/`.
2. A tap on `term` in the emulator → the record file gets one `command` line with argv `["/usr/bin/open", "-a",
   "Terminal"]`; the tile flashes ok; `deck.log` lists it first. A tap on `lights` → STATE_SET on; the tile shows on.
   A tap on `deploy` → "Deploy failed: exit code 1".
3. Creating `<record_file>.locked` → a tap on `term` shows "Terminal failed: computer locked" and logs `refused`.
4. The `more` folder opens `media` (PAGE to the host); the `main` button there (a `page` action) returns to `main`.
5. Restart `m80d` → after the handshake `lights` is on again. Stop `m80d` → after 15 s the tiles are Unavailable and a
   tap shows "Terminal needs the computer"; the layout stays.
6. Two `m80d` instances (different config dirs, layouts) taking turns: each layout appears with its computer.

## Requests to other contracts

Exact amendments for their owners; nothing outside `docs/contracts/deck/` was edited.

1. **`docs/contracts/profiles/README.md` "Sections"**, the `deck` row becomes: `` | `deck` | deck contract
   (`docs/contracts/deck/`, "Profile section `deck.cbor`") | 262144 bytes | deck wave | ``.
2. **`docs/contracts/profiles/README.md` "Activation"**, last paragraph: "(e.g. Deck's empty state)" becomes "(Deck:
   the tiles turn Unavailable and a tap says the computer is needed, `docs/contracts/deck/README.md` "Views")".
3. **`docs/contracts/profiles/README.md` "Sync" step 3 (optional, for profiles-host; nothing in Deck depends on it)**,
   add: "An asset confirmed present in the current session (STAT with the same size, or uploaded) is not STATed again
   in a later sync of the same session." Today every sync STATs every asset: one round trip per icon per label
   change.
4. **`docs/contracts/theme/README.md` "Image files"**, first sentence: "(`/cache/icons/<sha256 hex>`, Deck contract)"
   becomes "(`/cache/icons/<first two hex digits>/<sha256 hex>`, Deck contract)". In "Deck contract … wording
   (record)" add after the heading: "LAYOUT_SET was retired by the Deck wave; 'until the next LAYOUT_SET' now reads
   'until the next profile activation' (`docs/contracts/deck/channel.md`)."
5. **`docs/protocol/README.md` "Channels"**, row 5: `` | 5 | deck | Deck screen ("Quick Actions"): button state,
   presses, page, acknowledgements; the layout is the profile section `deck` (contract `docs/contracts/deck/`) | — |``;
   at integration the last column becomes `chan-5-deck.md`.
6. **`docs/DESIGN-profiles-and-deck.md`**, the paragraph "The contracts refine this design…", add: "Deck: there is no
   LAYOUT_SET; the layout is the profile section `deck` with its icons as section assets, and channel 5 carries state,
   presses, the page and acknowledgements (`docs/contracts/deck/`)."
7. **`docs/contracts/GAPS.md`**: rows 13, 16 and 17, status "settled in `docs/contracts/deck/`" (13: `deck.log_clear`;
   16: README "Toggles and live state", `ActionType.state`; 17: README "Import and export", `ButtonCfg.imported`,
   cleared by `deck.test` with `button` or by `deck.set`); the closing sentence drops 16 from "rows 4, 6, 10/11, 16 and
   32 need a decision first".
8. **`design/screens/keyboard/quick-actions.md`** (design-system lane): "Data shown": LAYOUT_SET → "the profile section
   `deck` of the active computer's profile; a new layout shows when its sync commits, icons included", the hue is
   accepted (not "proposed"), ACK may first say `running`; "States": replace "No computer (15 s of silence, or never
   linked)" by three rows — "No computer, with this computer's layout: the grid stays; push and toggle tiles
   Unavailable; a tap raises the information toast "<Label> needs the computer"; folders and Back work" (new reference
   `deck-away`), "No layout and no computer: the empty state as now" (`deck-none`), "Computer attached, no Quick
   Actions: the empty state "No Quick Actions yet" / "ADD BUTTONS IN THE APP"" (new reference; copy is the author's
   proposal); add "No reply (no acknowledgement 5 s after the press): failed flash, "<Label> failed: no reply""; "Toast
   after an action": the finished toast only for a run that took longer than 2 s; "Open points": remove the ACK reason
   point (applied) and the `page` action point (decided: opens the page as a folder page with Back; a host PAGE never
   switches the pager).
9. **`design/components/keyboard/tile.md`**: "Explicit `bg` and `fg`": "a toggle with own colours shows them when on and
   the standard Off look when off"; "Behaviour": "A run longer than 2 s is acknowledged twice: a flash when the computer
   takes it, and at its end the flash with the toast "<Label> finished" or the failed toast. No acknowledgement within
   5 s: the failed flash and "<Label> failed: no reply"."; "Unavailable … a toast with the reason" → "… the information
   toast "<Label> needs the computer"".
10. **`design/screens/desktop/quick-actions.md`**: "Clear log" → `deck.log_clear` (shown); "Save" → the keyboard shows
    the layout per `delivery`, with captions under the preview for `sending` ("Sending to the keyboard…"), `failed`
    ("The keyboard did not get these buttons: <message>") and `unsupported` ("This keyboard's firmware cannot show
    Quick Actions."), and the existing no-keyboard caption for `waiting` (copy proposed by the author); a new state
    "Imported": a status pill "Imported" with a `color.warn` dot in the inspector head and the caption "From an imported
    profile. Test it once before it runs from the keyboard.", cleared by Test, by changing the action, or by Save after
    the button was opened in the inspector (the editor then sends `"imported": false`); the icon count
    comes from `total`; "Open points": remove the items this contract settles (duration, refused, clear log, imported,
    icon count; "Not tested" stays app-local). The two search limits (48 on the page, 15 in `icon-picker.md`) should
    agree; the contract allows both.
11. **`design/patterns/trust.md`**: "On the keyboard", add "A press while the computer is locked is refused ("<Label>
    failed: computer locked")."; "Open points": imported buttons, duration, refused state and clearing the log are
    settled by the Deck contract; secret values stay open. **`design/components/desktop/list-and-table.md`** and
    **`tile-grid-editor.md`** "Contract notes": `deck.log` has `ms` and `result` ("Finished in <n> ms", refused rows
    listed).
12. **`design/foundations/type.md` "Open points"**: Quick Actions tile labels are `type.mono-s` upper case too, so the
    ASCII-plus question covers them.
13. **The imaging contract** (`docs/contracts/imaging/`): provide the operations of "What Deck needs from `m80-image`".
14. **`host/crates/m80d/Cargo.toml`** (maintainer, with the scaffold): `m80-image = { path = "../m80-image" }` (once
    the imaging stub exists); the `windows-sys` feature `"Win32_UI_Shell"` (`ShellExecuteW`); the comment listing the
    FFI modules gains `src/features/deck/exec/{macos,windows}.rs`.

## Open points

1. **Long-press action.** v1 has one action per button and a long press runs it; a separate `long_action` needs the
   editor's design first.
2. **Full-tile images.** `fill` / `icon_fill` work end to end, but the editor has no control for them yet (design).
3. **Plugin icons through STATE_SET** need uploads outside the profile sync (and the clean-up to keep them); the
   plugin wave decides. The device already draws STATE_SET `icon` when the file exists.
4. **Secret values** (Type text, environment variables) have no marking; the log stores the action as configured.
5. **Labels outside ASCII plus** cannot be drawn on the keyboard (`type.md` open point); until design widens the set
   the service shows them as `?` (Labels and the keyboard's glyph set), and the editor keeps the typed text. Whether
   the app should warn while typing is a design question.
6. **Chrome glyphs** (back, check, x, monitor) are generated per component (settings-device does the same for its
   rows); a shared firmware glyph set would remove the duplication.
7. **macOS Accessibility permission**: hotkey, media and text fail with `needs Accessibility permission` until the
   person grants it to `m80d`; how the app guides them there is a design question.
8. **Navigation**: the design's page indicator and navigation strip are not built; until then the Deck hides the dock
   (`no_dock`) and pages change by swiping.
9. **Windows** executor and lock probe are untested, like power's idle source.
10. **Follow-ups outside this wave**: the Appearance page's Quick Actions preview (`deck.get`) and Overview's "Recent"
    (`deck.log {"limit": 5}`) are changes to theme-ui and overview.
