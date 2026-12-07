# MASS80 Manager (desktop UI)

Tauri 2 app (React + TypeScript + Vite) that manages the keyboard's screen module through the local
`m80d` service. The UI is optional and disposable: all device state lives in `m80d`; closing the UI
never affects it. Contract: [`../docs/IPC.md`](../docs/IPC.md).

Screens: Overview, System stats, Settings (brightness, sync time), Plugins, Files (browse the SD card,
upload/download with a transfer queue), Sleep. The sidebar follows `design/components/desktop/sidebar.md` (`src/nav.ts` says which route is which item); a planned page with no route yet (Quick Actions) has no item until its feature lands.
Each screen lives in a self-contained feature folder (`src/features/<name>/`); see
[Add a feature UI](#add-a-feature-ui).

## Prerequisites

* Node 20+ and npm
* Rust stable 1.95 or later (`src-tauri/Cargo.toml`'s `rust-version`, as `host/`'s) and the Tauri 2 system
  prerequisites (macOS: Xcode command line tools)
* A running `m80d` (see below), or one the app can start (it starts the m80d it finds when none answers:
  "Start at login and removing the app"). Everything else is installed locally by `npm install`.

## Develop against the simulator

```sh
# terminal 1-2 (from host/): simulator + service on a short, private socket
cargo run -p m80-sim -- --listen 127.0.0.1:7880 --root /tmp/simcard --subscribe-ms 1000
cargo run -p m80d -- run --endpoint tcp://127.0.0.1:7880 --socket /tmp/m80d-ui.sock --lock-file /tmp/m80d-ui.lock --fake-stats

# terminal 3 (from host/ui/)
npm install
M80D_SOCKET=/tmp/m80d-ui.sock npm run tauri dev
```

Without `M80D_SOCKET` the app uses the default socket (`m80_ipc::paths::endpoint`), or the `[ipc] path` its
m80d reports. **When nothing answers, the app starts a service itself** (the lifecycle contract): with the m80d
named by `M80D_BIN`, else the one next to its executable (the bundle's), else `m80d` on `PATH`; on macOS through
launchd (`m80d start`: the login item's job, or a session job), so in development start your own `m80d run` first,
or set `M80D_BIN` to the build you want it to use. The app's first run on a computer also turns Start at login on
(it writes `~/Library/LaunchAgents/dev.m80.m80d.plist` pointing at that m80d); the notice it shows offers "Turn off". `npm run dev`
alone (plain browser, <http://localhost:1420/>) uses a demo mock with fake data; add `?demo=down` (service not
running) or `?demo=nodevice` (service up, no keyboard) to the URL to see the empty states. The whole app wears the
active theme (`--m80-*` variables from `src/styles/tokens.css`, replaced at runtime by the theme feature's applier);
switch it on the Appearance page, which works against the same mock. No colour literal is allowed in `src/`
(`src/noColourLiterals.test.ts`); use the tokens.

## Build

```sh
npm run build              # frontend only (tsc + vite) into dist/
node scripts/bundle.mjs    # the release bundle with the service it carries (m80d, m80ctl as sidecars)
node scripts/bundle.mjs --target universal-apple-darwin   # both macOS architectures (lipo)
node scripts/bundle.mjs --dry-run                         # print the steps only
node scripts/bundle.mjs --firmware ../../releases/firmware/0.2.0   # carrying that keyboard firmware ("Firmware update")
```

`scripts/bundle.mjs` builds `m80d` and `m80ctl` from this tree (`cargo build --release -p m80d -p m80ctl` in
`host/`), copies them to `src-tauri/binaries/<name>-<target triple>` (git-ignored) and runs `tauri build --config
src-tauri/tauri.bundle.conf.json`. That release-only config adds the sidecars (`bundle.externalBin`: in the bundle
they are `MASS80 Manager.app/Contents/MacOS/m80d` and `m80ctl`, next to the app's executable on Windows) and the
NSIS uninstall hook (`src-tauri/windows/hooks.nsh`), so `tauri dev` and `cargo test` need no staged binaries. A
plain `npm run tauri build` makes a bundle without the service. Signing and notarisation are not set up (not
decided); nothing here signs anything. `m80ctl` in the bundle is for people and scripts
(`/Applications/MASS80 Manager.app/Contents/MacOS/m80ctl status`); the app does not use it.

The Builds workflow runs the same script on macOS, Windows and Linux, with the firmware
([`../../docs/BUILDS.md`](../../docs/BUILDS.md)). For its macOS bundle it adds `-- --config
src-tauri/tauri.adhoc.conf.json`, which signs the whole bundle ad hoc (`signingIdentity` `"-"`: no identity, no
hardened runtime, nothing notarised) so that a downloaded copy can be opened once its quarantine is cleared. The same
works locally; `tauri build` then runs `xattr -cr` and `codesign` from `PATH`, and an `xattr` without `-r` ahead of
`/usr/bin/xattr` (some Python packages install one) makes it fail.

## Tests

```sh
npm test               # vitest, non-watch (features, registry conventions, units, errors, shell)
npm test -- src/features/sleep   # one feature's tests only (any path filter works)
npm run lint           # eslint + tsc --noEmit
cd src-tauri && cargo test   # the bridge (mapping, passthrough) and the Supervisor (states, reasons, commands, packaging)
```

The Supervisor's tests never start a real service, run `launchctl` or `reg`, or touch a login item or the real
configuration: the app's m80d is a recorder answering with `docs/contracts/lifecycle/fixtures/cli_*.json`, the
services are in-memory fakes (on tokio's paused clock) or fakes on temporary Unix sockets, and every directory is a
temporary one.

## Code map

| path | what |
|---|---|
| `src-tauri/src/bridge.rs` | The connection's users: forwards requests unchanged, re-emits `link`/`stats` notifications as events (`m80:connection`, `m80:link`, `m80:stats`; feature topics such as `transfers` and `power` arrive as `m80:notification`). Generic passthrough: `Bridge::rpc` (any method) and `Bridge::subscribe_topics` (extra topics, remembered across reconnects, emitted as `m80:notification` `{method, params}`). In the app the Supervisor gives it its connection, only while the service is confirmed (`set_confirmed`); `Bridge::run` (its own reconnect loop) is kept for its tests. |
| `src-tauri/src/lifecycle/` | The Supervisor (`docs/contracts/lifecycle/`): starts, confirms, probes, restarts and stops the m80d the app carries; the nine states and their moves (`machine.rs`), why it is not running (`reason.rs`), the first run and `lifecycle.json` (`state_file.rs`), Copy details (`details.rs`), the app's environment and m80d (`env.rs`), the OS seams (`runner.rs`: `ProcessRunner`, `Dialer`). Emits `m80:service`. |
| `src-tauri/src/lib.rs` | Tauri commands: one thin wrapper per pre-existing IPC method, the generic `rpc(method, params)` and `subscribe_topics(topics)`, the lifecycle's app commands (`service_state`, `start_service`, `stop_service`, `restart_service`, `login_item`, `set_login_item`, `use_this_copy`, `service_log`, `reveal`, `service_details`, `ack_notice`, `dismiss_incident`); app setup (the only `AppEnv::real`). |
| `src-tauri/tests/bridge.rs`, `passthrough.rs` | Fake services on temp Unix sockets; mapping, errors, forwarding, restart; generic passthrough and topics. |
| `src-tauri/tests/lifecycle_*.rs`, `packaging.rs`, `support/` | The Supervisor against the lifecycle fixtures: every scenario on a paused clock, the reason rule, actions, first-run cases, each app command, real-socket confirmation, the real m80d; the bundle config and `bundle.mjs --dry-run`. |
| `src-tauri/tauri.bundle.conf.json`, `windows/hooks.nsh`, `scripts/bundle.mjs` | Packaging: the release-only config with the sidecars, the NSIS uninstall hook, the build script ("Build"). |
| `src-tauri/Cargo.toml` | Own `[workspace]`, own `Cargo.lock`; depends on `../../crates/m80-ipc` by path. Not a member of `host/`. |
| `src/features/<name>/` | One folder per feature: `index.ts` (manifest), `client.ts`, `mock.ts`, `types.ts`, screens and their tests. Today: `overview`, `stats`, `settings`, `plugins`, `files`, `power` (the Sleep screen). |
| `src/features/feature.ts` | The `Feature` manifest type (`routes`, `client`, `mock`, `topics`, `demo`) and `RouteDef`. |
| `src/features/registry.ts` | Finds every `src/features/*/index.ts` (`import.meta.glob`); no hand-written list. `registry.test.ts` checks every feature against the conventions. |
| `src/routes.tsx` | The routes: feature routes plus the planned entries (`PLANNED`) they do not replace, sorted by `order`. The sidebar shows the real ones only. |
| `src/service/client.ts` | `ServiceClient`, the only interface screens use to reach the service: core methods here, feature methods added by module augmentation. |
| `src/service/transport.ts` | `Transport` (`rpc`, `command`), what a feature's real client slice is built on. |
| `src/service/tauriClient.ts` | Real client: core methods, feature `client` slices, Tauri events (incl. `m80:notification`), asks the bridge for the feature topics. |
| `src/service/mockClient.ts`, `demo.ts` | In-memory mock (tests, browser demo): core methods and test controls (`calls`, `callsOf`, `fail`, `hold`, `emit`, `notify`, `setConnected`, `latency`), feature `mock` slices; fake core data. |
| `src/service/types.ts` | Core wire types and the `ServiceEvent` union (incl. the generic `notification` event). Feature-only types live in the feature's `types.ts`. |
| `src/service/units.ts`, `errors.ts`, `paths.ts`, `factory.ts` | Protocol-unit conversion (percent and temperature x10), error messages, path checks; real vs demo client. |
| `src/state/ServiceProvider.tsx` | Connection, link, status, latest stats; derives `availability` (service-down / no-device / linked). |
| `src/state/useNotification.ts` | `useNotification(method, handler)`: a feature's own notification topic. |
| `src/state/Toasts.tsx` | Toast notifications. |
| `src/lifecycle/` | The webview's side of the lifecycle: `LifecycleClient` (the app commands, `m80:service`), the service row, body and panel, the problem banners. |
| `src/components/` | `Sidebar` (with `src/nav.ts`: the sections, item names, glyphs and hues), `PageHeader`, `Icon` (Lucide subset in `src/assets/icons/`), `DeviceGate` (empty states), `States`, `ConfirmDialog`. |
| `src/test/` | `renderWith` (providers + a `MockServiceClient`), `flush`, setup. |

## Start at login and removing the app

The app manages the service it carries (`docs/contracts/lifecycle/`): when it starts and no service answers it
starts one, it keeps confirming it is there (Service panel: running, starting, stopped, did not start, stopped
unexpectedly, restarting, needs a restart), restarts it after a crash (three within a minute and it stops trying),
and says why it is not running. Quitting the app does not stop the service; Stop is on the Service panel.

**Start at login** is turned on by the app's first run on a computer (a notice says so, with "Turn off"); after that
only the switch changes it, and the app never turns it back on. On macOS it is the LaunchAgent
`~/Library/LaunchAgents/dev.m80.m80d.plist` (the file `m80d install` writes; it starts this app's
`Contents/MacOS/m80d`); on Windows the Run value `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\m80d`; Linux is
not supported in the app (`m80d install` writes a systemd user unit for terminal users).

* **Moved the app**: Start at login points at the old place; the app repairs it at its next start ("Start at login
  was updated").
* **Two copies of the app**: Start at login starts the other copy's service; the switch row offers "Use this
  app's copy".
* **Deleting the app**: turn the switch off first. Otherwise the login item stays and fails silently at every login
  (nothing runs to notice); reinstalling the app repairs it, or remove `~/Library/LaunchAgents/dev.m80.m80d.plist`.
  On Windows the uninstaller stops the service and removes the Run value itself.

### Uninstalling and what stays

Turning the switch off removes the login item only (the plist, the Run value); it does not stop the running service.
Removing the app (and `m80d uninstall`, which also unloads the job) leaves the configuration, the data and the logs:

| macOS | what |
|---|---|
| `~/Library/Application Support/dev.m80.m80d/` | the service's `config.toml`, data, `m80d.exit.json` (how it last ended), `launchd/dev.m80.m80d.plist` (the session job) |
| `~/Library/Application Support/dev.m80.manager/` | the app's own state: `lifecycle.json` (first run done, the pending notice, the acknowledged incident) |
| `~/Library/Logs/m80d.log`, `m80d.log.1` | the service's log |

Delete them by hand to remove everything. Windows: `%APPDATA%\m80\m80d\` (the service's config and data), `%APPDATA%\dev.m80.manager\`,
`%LOCALAPPDATA%\m80\m80d.log*`.

### By-hand checks on a Mac (not run in CI: the app is not driven there)

1. A first run (no `~/Library/Application Support/dev.m80.manager/lifecycle.json`): Start at login is turned on, the
   notice shows; "Turn off" removes `~/Library/LaunchAgents/dev.m80.m80d.plist`.
2. Move the app to another folder and start it: Start at login is repaired (the notice "Start at login was updated").
3. `kill -SEGV <service pid>`: "Restarting the service", then running, with the incident banner. Three within a
   minute: "Service stopped unexpectedly", it stopped restarting.
4. A typo in `config.toml`: "The service did not start", with the line.
5. System Settings → General → Login Items, switch the service off: the row says it is turned off there (lifecycle
   open point 1: whether macOS reports it).
6. An older `m80d run` from a terminal: "Outside the app: <path>", no Stop or Restart.

## Firmware update from the app (the bridge's part)

The service (`m80d`, feature `fw`) writes the keyboard's firmware; the webview (`src/fw/`) shows its states. The
bridge only relays (`docs/contracts/fw-update/ipc.md` §3): it holds no flashing logic and opens no port.

* **Commands**: `fw_status`, `fw_check {source}`, `fw_start {source, confirm}`, `fw_cancel`, `fw_retry`,
  `fw_dismiss {job_id}`, each one `fw.*` call through the Supervisor's connection (`service_down` while the service
  is not running; the service's errors as `rpc` with `code`, `message`, `data`). The app never sends `dry_run`.
* **Only these reach `fw.*`**: the generic `rpc` command refuses every `fw.*` method (`internal`, "fw.* is only
  reachable through the fw_* commands") without calling the service, and the `fw_*` commands are granted to the main
  window only (`src-tauri/capabilities/fw.json`). Because the app defines its own permissions
  (`src-tauri/permissions/commands.toml`), Tauri checks every app command: **a new command must be added to one of
  the two permissions there**, or the webview cannot call it (`tests/fw_capabilities.rs` fails until it is).
* **Event `m80:fw`**: the service's `FwStatus`, after every `fw` notification (several within 100 ms: the last) and
  once when the service becomes running. The topic arrives only as `m80:fw`, not as `m80:notification`.
* **Restart and Stop** are left out of `ServiceLifecycle.actions` while `FwStatus.job` runs (no `result` yet), so
  `restart_service` and `stop_service` change nothing; a write is never cut by the app. A stop from a terminal still
  interrupts it (the service's journal recovers).
* **The firmware the app carries**: `node scripts/bundle.mjs --firmware <release folder | image>` takes a release of
  the firmware store (`releases/firmware/<version>/`, which holds `m80fw.bin` and its manifest `m80fw.bin.json`;
  `releases/README.md`) or an image with `<image>.json` beside it (`tools/hw/preflight.sh --manifest`). It refuses a
  manifest that does not describe the image (SHA-256, size, project, an `hw` build), stages both in
  `src-tauri/firmware/` (git-ignored) and merges `src-tauri/tauri.firmware.conf.json`: the bundle carries them as
  `MASS80 Manager.app/Contents/Resources/firmware/m80fw.bin` and `.json` (Windows: `<install dir>\firmware\`; Linux:
  `/usr/lib/MASS80 Manager/firmware/`, in the AppImage under its `usr/`), where the service looks (`FwEnv::real()`,
  `bundled_dirs`: `<exe>/../Resources/firmware`, `<exe dir>/firmware`, on Linux also
  `<exe dir>/../lib/MASS80 Manager/firmware`). Without `--firmware`
  the app carries none and the Device page says "This copy of the app carries no firmware." No test checks the real
  bundle (dry runs only); the Builds workflow builds it on each platform and checks that the bundled image is the
  firmware it was given and that the macOS signature verifies (`docs/BUILDS.md`). Nothing checks that the service
  finds the image in an installed Windows or Linux build.

| path | what |
|---|---|
| `src-tauri/src/fw/mod.rs` | the six commands, `passthrough` (the `rpc` command's body), `FwRelay` (topic → `m80:fw`, the job → `Supervisor::set_fw_job`) |
| `src-tauri/permissions/commands.toml`, `capabilities/fw.json` | the app's two command permissions; `fw_*` for the main window only |
| `src-tauri/tauri.firmware.conf.json` | the release-only firmware resources, merged by `bundle.mjs --firmware` |
| `src-tauri/tests/fw_*.rs` | the commands against fake services answering `fixtures/app_fw_*.json`, the `rpc` refusal, `m80:fw`, the actions rule (also end to end through the relay), the resolved ACL, the packaging dry runs |

## Add a feature UI

A feature adds files under `src/features/<name>/` only; no shared file changes (no registration
line). Scaffold: `tools/new-feature.sh` (template in `tools/templates/ui/`). The pieces, for
example in the sleep lane (folder and route `sleep`, IPC namespace and topic `power`):

```
src/features/sleep/
  index.ts         export default { id: "sleep", routes, client, mock, topics: ["power"] } satisfies Feature
  client.ts        interface SleepClient { powerGet(): Promise<PowerGet>; ... }  + module augmentation
                   export const sleepClient = (t: Transport): SleepClient => ({ powerGet: () => t.rpc("power.get"), ... })
  mock.ts          export function sleepMock(m: MockServiceClient, opts: MockOptions): SleepClient
  types.ts         wire types from docs/contracts/sleep/ipc.md
  Sleep.tsx        screen(s), using useService().client.powerGet() and useNotification("power", ...)
  Sleep.test.tsx   tests against the mock
```

* **Client methods.** Flat names, wire namespace + verb (`power.get` → `powerGet`). Declare them in
  an interface and add it to `ServiceClient` from the feature's own file:
  `declare module "../../service/client" { interface ServiceClient extends SleepClient {} }`.
  The real slice calls `t.rpc("<method>", params)`: the generic `rpc` command forwards any IPC
  method, so src-tauri needs no change. (`t.command(...)` is for the pre-existing dedicated
  commands only.)
* **Mock.** The mock slice is called by the `MockServiceClient` constructor: initialise the
  feature's mock state on `m` (from `opts`), return the methods. Declare the state and options by
  augmenting `MockServiceClient` / `MockOptions` in `declare module "../../service/mockClient"`,
  so tests can write `renderWith(<Sleep />, { powerState: {...} })` and `client.powerState = ...`
  (suffix the names so they cannot clash with the core fields). Each method
  starts with `await m.enter("powerGet", [args])`, which gives it `calls`/`callsOf`, `fail`, `hold`,
  `latency` and the service-down behaviour. Import only types from `mockClient` (runtime imports
  from `service/demo.ts` are fine). `registry.test.ts` checks that client and mock slices have the
  same methods, that no two features define the same method, and that every mock method goes
  through `enter`. `Feature.demo` seeds the browser demo (`npm run dev`).
* **Route.** `routes: [{ id, label, order, component }]`. Existing order keys: overview 10, stats
  20, settings 30, plugins 40, files 50, planned deck 60, profiles 70, sleep 80; new features 100+
  (ties sort by id). A route whose id is a planned "Soon" entry (`deck`, `profiles`, `sleep`)
  replaces that entry automatically; keep its order.
* **Notifications.** List the topic in `topics: ["power"]`. The client asks the bridge for it once
  at startup (`subscribe_topics`); the bridge subscribes it on every (re)connect and forwards its
  notifications (method `power` or `power.*`; topic `log` gives `device.log`) as
  `{type: "notification", method, params}` events. Read them with
  `useNotification<Params>("power", (p) => ...)`; in tests, `client.notify("power", {...})`.
  An unknown topic (older service, -32602) is logged and affects nothing else.
* **Tests.** `npm test -- src/features/sleep` runs only the feature's tests. Use `renderWith`
  (`src/test/render.tsx`) and the mock's controls.

Linux/Windows: the named-pipe path on Windows is untested, like in the service.
