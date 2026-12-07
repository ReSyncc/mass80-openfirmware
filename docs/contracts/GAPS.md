# Gaps: data and actions the desktop pages need that no contract provides

Collected on 2026-11-13 from `design/screens/desktop/*.md` ("no contract yet" rows and "Open
points"), checked against every contract and `host/docs/ipc/`. One row per need. This is a list, not a design:
only the **trivial** rows that are pure additive fields of a contract not yet built were applied in this pass
(status *applied*); everything else waits for a contract or a lane. Out of scope for this pass and not repeated
row by row: media / now playing, imaging and wallpapers, Home widgets, the plugin runtime and the desktop redesign
(they are named where a page depends on them).

Sizes: **trivial** = an additive field or a wording fix, no behaviour to decide; **small** = one method or channel
method with obvious behaviour, one lane; **needs design** = behaviour or ownership still to decide.

Owners in *italics* are built features or core files (`host/docs/ipc/*`, `docs/protocol/*` built channels): a change
there needs a lane of its own even when trivial, so none was applied here.

| # | page | need | owner (contract) | proposed shape | size | status |
|---|---|---|---|---|---|---|
| 1 | Overview | keyboard name ("NAME" row) | *control* | none: the product name "MASS 80" is a constant in the app; later, if needed, HELLO response `"model": text` | trivial | not needed now |
| 2 | Overview, Device | "Start at login" switch | new core namespace `service` (m80d) | `service.login_item.get` → `{"supported": bool, "enabled": bool}`; `service.login_item.set {"enabled"}` (what `m80d install` does: macOS LaunchAgent, Windows Run key) | small | contracted (`docs/contracts/lifecycle/`, amending `docs/contracts/gaps1/`) |
| 3 | Overview | "Showing": the page the keyboard displays now | *control* + *status* | `control.GET "ui.page"` → the pager screen's `.name`; a device EVT on change (control method 9 `PAGE_SHOWN {"page": text}`); IPC `status.link.device.page` + `link.state` | small | contracted (`docs/contracts/gaps1/`) |
| 4 | Overview | "Recent": one activity history (deck runs, profile syncs, transfers, display changes, link events, keyboard changes) | new core namespace `activity` (m80d) | `activity.recent {"limit"}` → `{"entries": [{"t_ms", "kind", "title", "detail"}]}`, topic `activity`; features add entries through a service seam (deck results, `profile` syncs, `transfers`, `power` display, `settings_device` reports) | needs design | contracted (`docs/contracts/gaps1/`) |
| 5 | Overview | preview with wallpaper and media widget | imaging, media contracts | — | needs design | data contracted (`docs/contracts/imaging/`, `docs/contracts/media/`, `docs/contracts/home/`); the preview itself belongs to the desktop redesign |
| 6 | Display & Sleep, Computers | brightness per scope ("All computers" / this computer) | power (proposed) or a brightness feature | a policy key `brightness` (0–100) in `power.set_policy` and POLICY_SET, driving the device's user level; the settings-device key `brightness` then handled by that feature (the keyboard already reports it) | needs design | contracted (`docs/contracts/gaps1/`) |
| 7 | Display & Sleep, Appearance | read and write the shared ("global") slot while this computer uses its own | *power*, theme | `power.get {"slot": "global" \| "this_computer"}` returns that slot; `power.set_policy {"policy", "slot"}` writes it without switching the scope; theme likewise `theme.get {"slot"}` / `theme.set {"id", "slot"}` | small | contracted (`docs/contracts/gaps1/`) |
| 8 | Display & Sleep | does the this-computer slot start as a copy of the shared one (power)? | *power* | wording: yes, as built | trivial | applied (`docs/contracts/power/ipc.md`, built behaviour stated) |
| 9 | Display & Sleep | "Clear ghosting" from the desktop | *power* | channel 6 method 7 `REFRESH` (host→dev REQ → `{}`, runs one refresh pass; ERR 3 while OFF) and `power.refresh` → `{}` | small | contracted (`docs/contracts/gaps1/`) |
| 10 | Stats | which four stats the keyboard shows, and their order | *stats* (system channel) | a profile section `stats` `{"v": 1, "shown": [key × 4], "interval_ms": uint}` read by the device instead of its own SUBSCRIBE choice; IPC `stats.layout.get` / `stats.layout.set {"shown", "interval_ms"}` | needs design | contracted (`docs/contracts/gaps1/`) |
| 11 | Stats | update cadence 1 / 2 / 5 s | *stats* | with row 10 (`interval_ms`) | needs design | contracted (`docs/contracts/gaps1/`) |
| 12 | Quick Actions | run duration ("Finished in 12 ms") and the refused state | deck | `deck.log` entries and the `deck` `result` notification gain `"ms"` and `"result": "ok" \| "failed" \| "refused"` | trivial | applied (`docs/contracts/deck/README.md`) |
| 13 | Quick Actions | "Clear log" | deck | `deck.log_clear` → `{}` | trivial (a method, not a field) | settled in `docs/contracts/deck/` |
| 14 | Quick Actions | icon count for the search placeholder | deck | `deck.icons.search` result gains `"total": uint` | trivial | applied (`docs/contracts/deck/README.md`) |
| 15 | Quick Actions | "Not tested" mark kept across sessions | none | app-local (local storage), as the page says | — | not needed |
| 16 | Quick Actions | how a toggle's on/off state is decided | deck | per action type: a state source (plugin STATE_SET, or the built-in types' last press) declared in `deck.actions` | needs design | settled in `docs/contracts/deck/` |
| 17 | Quick Actions | mark buttons that came from an imported profile (not yet tested here) | deck | `PageCfg` button `"imported": bool`, set by `profile.import`, cleared by `deck.test` or `deck.set` | small | settled in `docs/contracts/deck/` |
| 18 | Plugins | description line | *plugins* | `PluginEntry.description` (the manifest's) | trivial | contracted (`docs/contracts/gaps1/`) |
| 19 | Plugins | plugin icon and hue | *plugins* | manifest `icon` (an alpha image path) and `hue` 0–8; `PluginEntry.icon` (`{"$bytes"}` PNG) and `hue` | small | open |
| 20 | Plugins | turn a plugin on or off, and its settings, per computer | plugin runtime wave; profiles (section `plugins`, reserved) | the model is normative now (`docs/contracts/profiles/README.md` "Plugins and profiles"); `plugins.enable` / `disable` become per computer, `plugins.settings.get/set` | needs design | later wave |
| 21 | Plugins | "Computer part not installed" state | plugin runtime wave | `PluginEntry.host_part: "none" \| "installed" \| "missing"` | small | later wave (model normative now) |
| 22 | Plugins | install only the computer part | plugin runtime wave | `plugins.install_host {"path"}` (validates the package, stores `host.wasm`, uploads nothing) | small | later wave |
| 23 | Plugins | "Page not shown" (more than four plugin pages) | plugin runtime wave | `PluginEntry.page_shown: bool` | small | later wave |
| 24 | Files | rename and move | *files* | channel 2 method 9 `RENAME {"from", "to"}` (same path rules, ERR 4 / ERR 5) and `files.rename {"from", "to"}` | small | contracted (`docs/contracts/gaps1/`) |
| 25 | Computers | "Last synced" | profiles | `profile.get` `last_sync_ms` (persisted) | trivial | applied (`docs/contracts/profiles/ipc.md`) |
| 26 | Computers | what `profile.import` with `replace: false` does | profiles | v1 accepts only `true` (`-32602` otherwise) | trivial | applied (`docs/contracts/profiles/ipc.md`) |
| 27 | Computers, Appearance | wallpaper scope | imaging contract | travels with the theme in `theme.cbor` (`wp`, `wp_rotate_s`) | needs design | contracted (`docs/contracts/imaging/`) |
| 28 | Computers | names the keyboard cannot draw (non-ASCII header) | design + fonts-fw | a fonts decision (`design/foundations/type.md` open points), not a contract field | — | design |
| 29 | Device | "Open logs": the service's log file | *status* | `status.service.log_path`: text \| null | trivial | contracted (`docs/contracts/lifecycle/`, amending `docs/contracts/gaps1/`) |
| 30 | Device | time of the service's last clock sync | *status* / *time* | `status.service.last_time_sync_ms`: uint \| null | trivial | contracted (`docs/contracts/gaps1/`) |
| 31 | Device | firmware update from the desktop app | `fw-update` (`docs/contracts/fw-update/`; research: `docs/research/fw-update.md`) | the service (feature `fw`) puts the keyboard in flash mode (or catches it at power-on) and writes the `factory` slot only, through a guard crate over espflash: image SHA-256 and manifest, identity against the link, a keyboard record and the vendor boot region (no stock backup, no JEDEC id: weaker than `tools/hw`), read-back; no change to the partition table or bootloader; m80fw → m80fw only | needs design | **requested by the owner 2026-11-14**; contracted 2026-11-15 (`docs/contracts/fw-update/`): lanes fw-flash, fw-host, fw-bridge, fw-ui, fw-tools after pre-commits FU-P1 (Rust 1.95) to FU-P5; owner questions Q1–Q9 open |
| 32 | Device, States, every page | safe mode shown in the app, with its reason | *devices* + *control* | while in safe mode the link is down: `devices.list` `SerialPortEntry.role: "keyboard" \| "chip_port" \| "other"` (`303a:1001` = safe or flash mode, which cannot be told apart from the port alone); the reason only after the next normal start (INFO `reset_reason`, `boot_count` — already in `status`), unless the service learns to read the safe-mode console on the chip port | needs design | contracted (`docs/contracts/gaps1/`) |
| 33 | Device | M-Panel facts from the hardware-alignment work | *status* | `DeviceStatus.panel` passing through INFO `panel` (`docs/contracts/hw-align/`) once hw-align lands | trivial | covered (built; `docs/contracts/gaps1/` "Row 33") |
| 34 | Device | "Unconfirmed start" warning | *status* | `DeviceStatus.boot_count` exists | — | covered |
| 35 | States | "Start the service" button | UI core (Tauri bridge) | an app command `start_service` that runs the login item or `m80d run` detached; no service IPC (the service is not running) | small | contracted (`docs/contracts/lifecycle/`, amending `docs/contracts/gaps1/`) |
| 36 | States | choose between two keyboards | *devices* | `devices.select {"path" \| "device_id"}` (persists `[link] endpoint`, reconnects) | small | contracted (`docs/contracts/gaps1/`) |
| 37 | States | the USB port list | *devices* | `devices.list` (`vid`, `pid`, `product`, `matches`, `device_id`) and `status.link.endpoint` ("In use") | — | covered |
| 38 | Appearance | wallpaper thumbnails, add, order, remove, rotate, crop | imaging / wallpaper contract | — | needs design | contracted (`docs/contracts/imaging/`) |
| 39 | Appearance | a user theme that is not on the keyboard (ninth and later) | theme | `ThemeInfo.on_keyboard: bool` | trivial | applied (`docs/contracts/theme/ipc.md`, `ipc_theme_list.json`) |
| 40 | Theme editor | save an edited theme without a temporary file | theme | `theme.save {"source": object, "replace"?: bool}` → `{"id"}`, the checks of `theme.import` | small | contracted (`docs/contracts/gaps1/`) |
| 41 | Theme editor | Simple mode: neutrals from a tint, palette presets | theme + design | the derivation steps (theme contract "Open points" 1) | needs design | open (design-system) |
| 42 | every page with a scope pill | this computer's name | profiles | `profile.get` `name` (exists); `theme-ui` and `profiles-ui` read it with their own client methods | — | covered |

Rows still open: 19 is small enough for one lane once it is taken on; 41 needs a decision first
(the design system's derivation steps). Rows 20 to 23 wait for a later wave; row 31 is contracted
(`docs/contracts/fw-update/`) and waits for its pre-commits.

## Open design questions

Left open by the design, none blocking (from the build of Enter flash mode and About's build rows,
`docs/contracts/settings-device/README.md`):

1. Built shows the time ESP-IDF stamped into the image, which is the build container's clock in UTC; the design's
   example has no zone. Keep it as is, or mark it ("09:32 UTC", 38 px more)?
2. An image without the date stamp (a reproducible build) shows Built as "NOT RECORDED" in muted (copy proposed).
3. About is full with every v1 row. The test build (an extra test row) scrolls, as the contract's overflow rule says;
   a further real row needs the second page or a new layout.
4. The flash mode screen itself (`design/components/keyboard/flash-mode-screen.md`; `design/screens/keyboard/system.md`
   "Flash mode") is drawn by the safe-mode component behind `safemode_restart(SAFEMODE_RESTART_BOOTLOADER)`, not by the
   Settings page.
