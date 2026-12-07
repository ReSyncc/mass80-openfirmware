# Extending: adding a feature

Features (display sleep, file transfer, profiles, deck, plugins, theming, ...) are built in parallel, one branch per
lane (firmware / service / UI), against a contract (`docs/contracts/README.md`). The code is laid out so that
**adding a feature means adding files in the feature's own directories**; the only shared edits are one line per
Rust crate in an append-only registry, added once by the scaffold before the lanes branch and merged by git's
`union` driver (`.gitattributes`), so parallel branches never conflict. The firmware and the UI discover features
with no registry line at all.

```sh
tools/new-feature.sh <feature> [--chan N]     # scaffold every lane + contract skeleton + registry lines (--dry-run to preview)
tools/test-all.sh --quick                     # everything fast (C, vectors, Rust, UI); then commit and branch the lanes
tools/worktree.sh <feature>-fw                # one worktree per lane (also -host, -ui)
tools/test-all.sh --lane firmware|service|ui|protocol|crossstack   # one lane's suites (--list shows them)
```

The scaffold is green as generated: every suite passes and nothing observable changes (no HELLO capability, no
settings key, no screen; the service answers `<feature>.get` with `{}`; the UI gets one nav entry for the feature).
Templates: `tools/templates/` (`README.md` there lists them and the placeholders).

Naming: the feature id is lower case `[a-z][a-z0-9_]*` and is used verbatim for the firmware component, the m80d
feature directory, the IPC namespace (`<feature>.<verb>` methods, topic `<feature>`), the m80ctl subcommand, the
UI feature directory and the contract directory. Channel modules are named after the channel (normally the same).

## Firmware lane (`firmware/`)

| file (new) | what |
|---|---|
| `firmware/components/<feature>/CMakeLists.txt` | `include(${CMAKE_CURRENT_LIST_DIR}/../../cmake/m80_component.cmake)` + `m80_component(SRC_DIRS . ...)` — `idf_component_register` plus `REQUIRES m80reg` and `WHOLE_ARCHIVE` (registrations live in objects nothing references; a plain `idf_component_register` would silently drop them) |
| `firmware/components/<feature>/*.c`, `include/` | the feature; registrations below |
| `firmware/components/<feature>/test_host/test_*.c`, `host.mk` | host unit tests (ASan + UBSan), discovered by `firmware/test/host/Makefile`; `host.mk` appends the component's portable sources to `HOST_SRC` (`$(COMPONENT_DIR)/…`), suites register with `TT_SUITE(fn, 1000) { RUN(test_x); }` |
| `tests/test_m80fw_<feature>*.py` | the feature in the emulator (`tests/m80fw_util.py`) |

**Host tests share one binary.** `firmware/test/host` links every component's portable sources into a single test
binary, so a test must not define another component's functions (`profile_each_section`, `sd_changed`, `sd_pending`,
`sd_toast`, `appstate_*`, ...) as fakes: they collide with the real definitions. Reach a seam through the component's own
ops struct or function pointers and fake those (as `power_core` does with `power_platform_t`). A header that includes
`lvgl.h` (`sd_rows.h`, `ui_screen.h`) belongs in files that are not in the component's `host.mk`.

**No registry line**: `firmware/CMakeLists.txt` builds every directory under `components/`, and everything below
self-registers from the component (`m80_reg.h`, `ui_screen.h`; static structs linked into sorted lists by
constructors before `app_main`, no allocation; designated initializers):

| macro | registers | notes |
|---|---|---|
| `M80_CHANNEL(id, .chan=, .name=, .handler=, .ctx=, .cap=)` | a channel handler (`int h(void *ctx, const m80_msg_t *m, m80_reply_t *r)`: return 0 = RSP with what was written to `r->w`, or `M80_ERR_*` with optional `r->err_msg`) | `.cap` adds a HELLO capability (caps are the active channels' caps in channel order); `M80_CHANNEL_DEFAULT` is a placeholder any normal registration replaces (files/plugins stubs today) |
| `M80_SETTING(id, .key=, .get=, .set=, .ctx=)` | a control GET/SET key (`get` writes one CBOR item; `set(ctx, m, value, r)` returns 0 or `M80_ERR_*`) | keys < 24 bytes; `dbg.*` reserved for diagnostics; missing `.set` → ERR 4 "unknown key" |
| `M80_INIT(id, phase, order, fn)` | `void fn(m80_link_t *link)` at a boot phase | `M80_PHASE_SETTINGS` (NVS + appstate ready; the start-up screen is up and the SD card mounted), `M80_PHASE_UI` (after `ui_init`, LVGL lock held; the UI stays hidden under the start-up screen until start-up ends), `M80_PHASE_LINK` (transport open, channels attached, link task not started; `link` non-NULL only here, later `m80_reg_link()`) |
| `M80_BOOT_STAGE(id, .order=, .name=)` | a start-up stage the start-up screen's ring counts (`REQUIRES boot`, `boot_stage.h`) | signal it from the work: `boot_stage_start("id")` / `boot_stage_done("id")`; starting a stage completes every stage before it; `.order` places it among the built-ins below; `.name` (≤ 30 characters, upper case) is the stage line when it is slow |
| `M80_TICK(id, order, fn)` | `void fn(m80_link_t *link, uint32_t now_ms)` | on the link task after `m80_link_poll`, at most every `M80_TICK_MS` (100); same task as channel handlers (no locking needed between them); must not block; may send EVTs |
| `M80_ON_HELLO(id, order, fn)` | `void fn(m80_link_t *link, const struct m80_hello_req *req)` | on every HELLO, before the response is written; must not send frames (defer to a tick) |
| `UI_SCREEN(id, .order=, .name=, .title=, .icon=, .create=, .refresh=, .sub_page=)` | a pager page: a mark in the page indicator and a glyph in the navigation strip (`REQUIRES ui`; `components/ui/ui_nav.c`) | order: home 100, stats 200, features 300+, Settings 900 (last); `create(page)` builds widgets, `refresh()` runs every 250 ms on the LVGL task; `UI_MAX_SCREENS` 8; the strip glyph follows `.name` (home, stats, deck, settings; any other: plug); optional `.sub_page()` true while the page shows a sub-page of its own (no indicator, no strip, no swipe); publish shown texts with `ui_label_update(label, text, key)` |

**Start-up stages** (`components/boot`, `boot_stage.h`; design `design/screens/keyboard/boot.md`): `main.c` runs the
phases inside five stages, and the start-up screen lights its ring as they complete (fill rule: with S stages, stage k
done lights round(12·k/S) of 12). A stage a feature adds sits where its work runs; one nobody signals is completed when
start-up ends, so it can never hold the screen up.

| order | stage | what runs in it |
|---|---|---|
| 100 | `display` | NVS (`settings_init`), backlight PWM, panel, touch, LVGL; ends when the start-up screen is drawn and lit |
| 200 | `storage` | M-Panel contacts (log), SD card mount |
| 300 | `settings` | `M80_PHASE_SETTINGS` hooks before the boot activation |
| 400 | `profile` | the boot activation (`profile_boot`, `M80_PHASE_SETTINGS` 900), signalled by the profile component around it |
| 500 | `screens` | `ui_init` + `M80_PHASE_UI`, then the link (`M80_PHASE_LINK`, link task) |

The start-up screen is drawn before the backlight turns on, in the stored built-in theme, on `lv_layer_sys()`; Home
follows as a cut once every stage is done (at least 500 ms on screen, 150 ms with all twelve lit). `GET dbg.boot`
reports the stages' times; a deliberate restart (`control.REBOOT`, `safemode_restart()`) shows "RESTARTING" first.
Host tests: `components/boot/test_host/`; emulator: `tests/test_m80fw_boot*.py`.

Ordering is always (phase/kind, order, id), so link order never matters; two normal registrations of one channel
or key are reported at boot (`registry conflict`). Shared state between the link task and the LVGL task goes
through `appstate` (thread-safe; the UI polls). The UI helpers (`ui_label`, `ui_box`, `ui_label_update`,
`ui_get_text_setting`) and the token styles below are in `ui_screen.h`.

**Theme seam** (`ui_theme.h`, `ui_screen.h`; contract `docs/contracts/theme/`): every UI colour is a token of one
runtime table — the 49 colours of the generated `ui_tokens.h` indexed by `UI_TK_*`, plus the four switches —
which starts as the compiled-in default theme (Graphite) and is swapped as a whole. Name a token, never a value
(roles: `design/foundations/colour.md`), and a screen follows every theme with no code of its own.

| API | for | notes |
|---|---|---|
| `ui_label(parent, font, UI_TK_…, text)`; `lv_obj_add_style(obj, ui_style_bg(tk) / ui_style_text(tk) / ui_style_border(tk), selector)` | colouring widgets | shared styles, one per (property, token), made on first use and kept in step with the theme; swap one with `lv_obj_replace_style` on a state change; LVGL task |
| the ui LVGL theme (installed by `ui_init`) | the look of built-in widgets | screen = `bg` + `text`; plain `lv_obj` with a parent = card (`surface`, 1 px `line` rim, `radius.card`); `lv_button` = `surface-2` / pressed `raise` / checked `accent` + `on-accent` / disabled `off` text; `lv_bar` = `track` + `accent` indicator; `lv_tileview` transparent; labels inherit the text colour. **LVGL's default (dark) theme is not underneath**: any other widget class gets no style at all, so style it from tokens |
| `ui_color(tk)`, `ui_tk_rgb888(tk)`, `ui_switch(UI_SWITCH_…)`, `ui_radius(UI_RADIUS_…)`, `ui_theme_current()` | reading the table | LVGL task or LVGL lock held; a colour set as a local style is a snapshot — restyle it in a listener |
| `UI_ON_THEME(id, order, fn)` | restyling what was styled by hand (a canvas, a tinted image, a computed colour) | `void fn(const ui_theme_t *t)`, after the table and shared styles change, before the repaint, LVGL lock held, on the applying task; not called for a no-op |
| `ui_theme_apply(&t)`, `ui_theme_apply_builtin(id)`, `ui_theme_builtin(id)` | applying a theme (the theme component, the picker) | any task (takes the LVGL lock); a changed colour or switch = restyle + listeners + **one** full repaint (none while rendering is paused: waking redraws it); a changed `typeface` swaps the word roles' face (below) inside that repaint; an identical table = nothing; unknown switch values apply as the default; before `ui_init` only the table changes |
| GET / SET `dbg.theme` | diagnostics, tests | GET: `id`, `scheme`, `sw` (in effect), `repaints`, and the contract's provenance keys — written by a strong `ui_theme_dbg_provenance()` in the theme component, else the seam's view (`source` `default`/`pick`, `colors` 0, `stored` null, ...); SET `{"id": "<built-in>"}` applies a built-in |

Fixed surfaces never read the table: safe mode and the ambient clock use `UI_FIXED_*`, text over an image
`UI_IMAGE_*` (`ui_tokens.h`). The pixel-shift margin is the screen's own `bg`. Host tests of the table and the
apply logic: `components/ui/test_host/test_ui_theme.c`; emulator: `tests/test_m80fw_theme_seam*.py`.

**Type roles** (`ui_type.h`, `ui_fonts.h`, both through `ui_screen.h`; `design/foundations/type.md`): fonts are
tokens too. Name one of the eight roles, never a font object — `UI_TYPE_TEXT_S`, `_TEXT_M` (Geist, Latin-1, tabular
digits), `_MONO_S`, `_MONO_M` (Geist Mono, ASCII plus ° · —), `_NUM_M`, `_NUM_L` (Geist Mono, digits and
`. , : % / - + °` space —), `_CLOCK_L`, `_CLOCK_S` (Geist SemiBold, digits and the colon, proportional figures) —
and a screen gets the role's face, size, line box and tracking, and follows the theme's `typeface` with no code of its
own. A glyph outside a role's set is not drawn (LVGL shows a placeholder box): choose the role whose set covers the
text; there are no other sizes, and no LVGL built-in font (Montserrat is off; `LV_SYMBOL_*` glyphs do not exist).

| API | for | notes |
|---|---|---|
| `ui_label(parent, ui_font(UI_TYPE_…), UI_TK_…, text)` | a label | the role's shared style (face + tracking); text with no font of its own inherits `type.text-m` from the screen |
| `ui_font(role)`, `lv_obj_add_style(obj, ui_style_type(role), 0)` | any other widget's text | `ui_font` is a stable pointer whose face the seam swaps (word roles: Geist ↔ Alexandria) inside the one full repaint; tracking comes with `ui_style_type` / `ui_label` only; LVGL task |
| `ui_font_fixed(role)`, `ui_type_info(role)->tracking` | fixed surfaces (safe mode, the ambient clock) | Geist / Geist Mono whatever the theme; plain constants, no state, no `ui_init` needed |
| `ui_type_info(role)`, `ui_type_asset(role, typeface)` | the role table (size, line, tracking, which asset) | portable, host-tested (`test_host/test_ui_type.c`) |
| GET `dbg.type` | diagnostics, tests | `typeface`; per role the asset drawn, line, baseline, tracking, digit advances; per published label (`ui_label_update` key, or `ui_label_key`) the asset and tracking it draws with |

The fonts are generated, and committed, by `components/ui/fonts/gen_fonts.py` from the vendored variable fonts
(`design/assets/fonts/`, needs Pillow with libraqm; `--check` compares); `fonts.json` beside them holds every glyph's
metrics for tests (`tests/test_m80fw_fonts.py`); `measure_fonts.py <elf>` reports their linked flash size against the
design's budget. Emulator: `tests/test_m80fw_type.py`.

**Display layer and backlight** (seams added by the power feature; call them, do not bypass them):

| API | for | notes |
|---|---|---|
| `ui_display_set_offset(dx, dy)` (`ui.h`) | moving the whole UI a few pixels (pixel shift) | translates one full-screen container holding the pager and the navigation (indicator, strip), so every screen and anything drawn in one moves; overlays on `lv_layer_top()`/`lv_layer_sys()` do not; LVGL task |
| `ui_display_pause(bool)` (`ui.h`) | stopping all drawing (display asleep) | while paused nothing is rendered or flushed to the panel (input and LVGL timers keep running); resuming redraws the whole screen; LVGL task |
| `ui_chrome_add(obj)`, `ui_chrome_set_hidden(bool)` (`ui.h`) | chrome that auto-hides (the page indicator follows it; the navigation strip closes when it hides) | a screen may register its own status row; the protect component hides chrome 10 s after the last touch; a toast or the level bar hiding it closes the strip |
| `board_backlight_set(pct)` / `board_backlight_set_limit(pct)` (`board.h`) | the brightness arbiter | duty = min(user level, limit): `set` is the user's level (the `brightness` setting, `settings.c`), `set_limit` the power feature's cap (dim, off, ramps); never write the LEDC directly |
| `board_display_sleep(bool)`, `board_display_framebuffer()` (`board.h`) | panel DCS sleep / wake, read-only frame sampling | sleep = display off (0x28) + sleep in (0x10); wake = sleep out (0x11), 120 ms, display on (0x29); blocks, so not from the LVGL or link task |

The power feature owns the display's state (on / dim / off / ambient): a feature that wants the screen kept on asks
through channel 6 OVERRIDE (host side) rather than driving these directly; the USB transport reports bus
suspend/resume through `power_usb_bus_event()` (`power.h`, a weak reference so the transport does not depend on it).

Tests: `make -C firmware/test/host test` (all components, ~2 s); `tools/test-all.sh --lane firmware` (host tests +
emulator suite); one feature in the emulator: `firmware/build.sh && .venv/bin/python -m pytest
tests/test_m80fw_<feature>*.py -q`. Fixtures: load `docs/contracts/<feature>/fixtures/*.json` relative to the repo
root; golden wire vectors are in the generated `vectors.h` (`golden_find("<name>")`).

## Protocol: channels, vectors, docs

| what | file (new) |
|---|---|
| channel spec (until the feature lands: the contract's `channel.md`) | `docs/protocol/chan-<n>-<feature>.md` |
| wire vectors | `docs/contracts/<feature>/fixtures/vectors.py` → `fixtures/vectors.json`, or `tools/m80link_vectors/<feature>.py` → `docs/protocol/vectors/<feature>.json` |

* A vector definition module has `CASES = [(name, chan, kind, seq, method, payload), ...]`; `python tools/m80link.py`
  regenerates every vector file it finds, `--check` verifies them (suite `protocol`). Names are unique across all
  files (prefix them with the feature id); vectors are append only.
* Every vector file is picked up automatically by the C host tests (`firmware/test/host/gen_vectors.py`, look up by
  name with `golden_find("…")`), the Rust conformance tests (`host/crates/m80-proto/tests/golden.rs`: framing of
  every vector; add `golden_<feature>.rs` for typed checks with `common::check_typed`) and Python
  (`m80link.load_vectors()`, `m80link.vector(name)`).
* Channel numbers: 0–3 and 255 are built in, 4 keyboard / 5 deck / 6 power / 7 profile are reserved for those
  features, 8–15 free, 16–254 dynamic (plugins). The allocation table is in `docs/protocol/README.md`.
* Error codes are the protocol's (`docs/protocol/README.md`): 1 unknown method, 2 bad payload (name the key in
  `msg`), 3 busy, 4 not found, 5 denied, 6 no space, 7 internal, 8 unsupported. Unknown map keys are ignored.

## Service lane (Rust, `host/`)

| crate | file (new) | registry line |
|---|---|---|
| m80d | `crates/m80d/src/features/<feature>/mod.rs` (+ more files there) | `crates/m80d/src/features/mod.rs`: `features! { …, <feature>, }` |
| m80-ipc | `crates/m80-ipc/src/api/<feature>.rs` (method names, notify names, `TOPICS`, param/result types) | `crates/m80-ipc/src/api/mod.rs`: `namespaces! { …, <feature>, }` |
| m80ctl | `crates/m80ctl/src/cmd/<feature>.rs` (clap `Cmd` enum + `run`) | `crates/m80ctl/src/cmd/mod.rs`: `commands! { …, <feature>, }` |
| m80-proto (channel) | `crates/m80-proto/src/chan/<feature>.rs` (`ID`, `method`, typed payloads) | `crates/m80-proto/src/chan/mod.rs`: `channel_modules! { …, <feature>, }` |
| m80-sim (channel) | `crates/m80-sim/src/chan/<feature>.rs` (`SimChannel` impl; state in `SimState::ext::<T>()`) | `crates/m80-sim/src/chan/mod.rs`: `sim_channels! { …, <feature>, }` |
| tests | `tests/<feature>*.rs` (against `m80-sim`, harness `tests/common`), `crates/m80-proto/tests/golden_<feature>.rs` | — |
| docs | `docs/ipc/<feature>.md` (`host/docs/IPC.md` is the index; the directory is authoritative) | — |

**The `Feature` trait** (`crates/m80d/src/feature.rs`) — implement what you need, every hook has a default:

| hook | for |
|---|---|
| `name`, `as_any` | id; typed access from elsewhere: `h.feature::<MyFeature>()` |
| `start(self: Arc<Self>, h) -> Option<JoinHandle>` | the feature's own task (timers, periodic pushes); stop on `h.shutdown_token()` |
| `on_linked(h, info)` / `on_unlinked(h)` | every new device session (link generation; `info.device.caps`) / its end |
| `device_channels()`, `serves(chan, method)`, `on_request(h, req)` | device-originated REQs (must reply); owned channels answer unknown methods with ERR 1 "unknown method" |
| `on_event(h, frame)` | every device EVT (filter on `chan`/`method`) |
| `methods()`, `call(h, method, params)` | IPC methods; decode with `feature::params`, encode with `to_json`, errors via `rpc_err(ServiceError)` |
| `topics()`, `subscribe(h, topic, out)` | IPC notification topics (also declared in the m80-ipc module's `TOPICS`); `feature::forward(broadcast_rx, method, out)` |

Plus, in the module: `pub fn build(init: &mut FeatureInit) -> Arc<dyn Feature>` (take injected dependencies with
`init.extensions.take::<T>()`; tests pass them in `ServiceOptions::extensions`) and `pub const CONFIG:
Option<ConfigSection>` (a `[<feature>]` section in `config.toml`, validated at load; read it with
`h.config().section::<T>("<feature>")`). Shared state: `h.link()` (session, `request_raw`, state watch),
`h.linked()` (session + HELLO info or `NotLinked`), `h.config()`, other features through `h.feature::<T>()`.
Hooks run on the controller task in registry order: never block, spawn anything slow.

Conventions: IPC method names `<feature>.<verb>`; a feature's notification method is its topic name (or
`<topic>.<something>`) — the UI bridge forwards exactly those; errors are `ServiceError` variants
(`host/docs/IPC.md` §4: `-32602` invalid params with `data.key` for a bad value, `-32000` not linked, `-32001`
device error, `-32003` capability missing — check `info.device.has_cap("<feature>")`). Results are JSON objects;
unknown fields are ignored by clients.

Tests: `tools/test-all.sh --lane service` (fmt, clippy `-D warnings`, `cargo test --workspace`), or
`cd host && cargo test -p m80d --test <feature>` while iterating. Fixtures: load
`docs/contracts/<feature>/fixtures/*.json` relative to `env!("CARGO_MANIFEST_DIR")`.

## UI lane (`host/ui/`)

| file (new) | what |
|---|---|
| `src/features/<feature>/index.ts` | default-exported manifest `{ id, routes, client, mock, topics?, demo? } satisfies Feature` — discovered by `src/features/registry.ts` (`import.meta.glob`), **no registry line** |
| `src/features/<feature>/client.ts` | `interface <Feature>Client {…}` merged into `ServiceClient` (`declare module "../../service/client"`), implemented as `(t: Transport) => ({ … t.rpc("<feature>.get", params) … })` |
| `src/features/<feature>/mock.ts` | the same methods for `MockServiceClient`; each starts with `await m.enter("<method>", args)`; feature state and options are merged into `MockServiceClient` / `MockOptions` (`declare module "../../service/mockClient"`; name them `<feature>State` to avoid core names; type-only imports from `mockClient`, demo data in `service/demo.ts`) |
| `src/features/<feature>/types.ts`, `<Screen>.tsx`, `<Screen>.test.tsx` | wire types, screens, tests (`renderWith(ui, mockOptions)` from `src/test/render.tsx`) |

* Routes: `{ id, label, order, component }`; existing order keys overview 10, stats 20, settings 30, plugins 40,
  files 50, planned deck 60, profiles 70, sleep 80; new features 100+. A route whose id equals a planned "Soon"
  entry (`deck`, `profiles`, `sleep` in `src/routes.tsx`) replaces it automatically.
* Notifications: list the topic in `topics`; read it with `useNotification<T>("<method>", handler)`
  (`src/state/useNotification.ts`); in tests `client.notify("<method>", params)`.
* The Tauri bridge needs no change: `rpc(method, params)` forwards any IPC method, `subscribe_topics` adds topics
  (kept across reconnects) and their notifications arrive as the `m80:notification` event.
* `src/features/registry.test.ts` checks every feature (id = folder, client and mock slices define the same
  methods, no duplicates, mocks are instrumented).

Tests: `tools/test-all.sh --lane ui` (vitest, eslint + tsc, Tauri bridge), or `cd host/ui && npm test --
src/features/<feature>` while iterating.

## Cross-stack and emulator tests

* `tests/crossstack/test_<feature>.py` (one file per feature, written at integration time): use the session-wide
  `stack` fixture (`stack.m80d.ipc.call(...)`, `stack.m80d.ctl(...)`, `stack.m80d.get(key)`,
  `with stack.device.locked() as kb:` for emulator state). Scenarios that restart m80d or the device are marked
  `@pytest.mark.disruptive` (they run last); shared checks live in `tests/crossstack/harness.py`.
* Firmware in the emulator: `tests/test_m80fw_<feature>.py` (helpers in `tests/m80fw_util.py`, link access through
  `emu/harness.py`: `kb.link_request(chan, method, payload)`, `kb.link_get(key)`, ...).
* `tools/test-all.sh` runs every `tools/test.d/*.sh` (header `# suite:`, `# lane:`, `# speed: quick|slow`; exit 77
  = skip); a new kind of suite is one new file there.

## What is still shared

| file | when | how |
|---|---|---|
| the five Rust registries above | a feature adds a crate module | one line, added by the scaffold; `merge=union` |
| `docs/protocol/README.md` channel table | a channel is allocated | maintainer (the scaffold refuses a channel reserved for another feature) |
| `host/docs/IPC.md` namespace table, `README.md` overviews | informative only | maintainer, at integration |
| `firmware/components/board`, `appstate`, `ui`, `services` internals | a feature needs a hook that does not exist yet: e.g. control OPEN/CLOSE (fixed ERR 8 in `svc_control.c`), more than 24 published UI texts (`appstate.c`); the display offset / pause / chrome and the brightness arbiter exist now ("Display layer and backlight" above) | a seams change by the maintainer, then used from the feature's component (touch wake needs none: an `M80_PHASE_UI` hook can wrap the LVGL input read callback) |
| built-in features' files (`features/stats`, `features/files`, ...) | a contract extends an existing feature (files, GPU stats) | that feature's lane owns those files for the duration |
