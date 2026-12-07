# Contract: desktop gaps, first pass (`gaps1`)

The data and actions the desktop pages need that no contract provided (`docs/contracts/GAPS.md`), for the rows the
maintainer picked on 2026-11-14: 2, 3, 4, 6, 7, 9, 10, 11, 18, 24, 29, 30, 32, 35, 36 and 40 (row 33 is already
built, see "Row 33"). Every addition extends a built feature or the core; nothing existing changes meaning. Fixtures and golden frames: `fixtures/` (`fixtures/README.md`). Not built yet.

**Amended by `docs/contracts/lifecycle/` (2026-11-14).** Rows 2 (Start at login), 29 (the log file and Open logs) and
35 (Start the service) are specified there, and their ownership moved to that contract's lanes; the sections below
that it replaces say so, and its README "What this contract replaces in gaps1" lists every replaced passage. Row 30
(`last_time_sync_ms`) stays here. The same contract adds the activity kind `problem` (Row 4), problem reporters to
gaps1-core-host, gaps1-files-host, gaps1-activity-host and gaps1-stats-host (the work areas in "Lanes and ownership"), and changes Row 36's
`main.rs` hook.

Not in this contract: rows 5, 27, 38 (imaging), 13, 16, 17 (deck), 19–23 (plugin runtime), 28, 31, 41. The desktop
pages that use these additions are specified in `design/screens/desktop/`; where those pages are not built yet (the
desktop redesign), the UI lanes add the client methods and the controls on the screens that exist today.

## Review record

**Decided by the maintainer** (2026-11-14), written in here:
1. Rows 10/11: a profile section `stats` read by the device instead of choosing its own SUBSCRIBE; IPC
   `stats.layout.get/set`; cadence 1000, 2000 or 5000 ms ("Rows 10 and 11").
2. Row 6: a policy key `brightness` (0–100) in the power policy driving the device's user level; the power feature
   is the one owner of the value, and a change on the keyboard updates the active slot through CHANGED ("Row 6").
3. Row 32: `SerialPortEntry.role`; the reason only after the next normal start; the safe-mode console is not read.
4. Row 4: an `activity` namespace in m80d with a seam through which features add entries ("Row 4").

**Decided by the author, to be confirmed** (each is also marked where it is specified):
1. `service.*` is served by m80d's core, like `status`: `service` is a reserved feature id
   (`tools/new-feature.sh`: it is the core module `crate::service` and the UI's `src/service/`), so it cannot be a
   feature. `activity` is an ordinary feature (`features/activity/`), optional like any non-core feature.
   (*Amended by `docs/contracts/lifecycle/`*: `service.stop` and the topic `problems` are served by the core feature
   `lifecycle`, `features/lifecycle/`, which `WithoutFeatures` cannot leave out; `service` stays a reserved id.)
2. *Superseded by `docs/contracts/lifecycle/`*: the IPC methods are dropped; the rule (written or removed, never
   loaded, started or stopped; macOS and Windows only) holds for `m80d login-item on` / `off`.
3. *Superseded by `docs/contracts/lifecycle/` "The log"*: m80d writes its own log file (`--log-file`), which closes
   the Windows gap; the standard-error rule stays as the fallback.
4. Brightness in a slot can be **unset** (`null`, the default for every slot, also those written before this
   contract): the keyboard then keeps its own level. The service tells a firmware that knows the policy key from
   one that does not by POLICY_GET and falls back to control SET `brightness` for the latter.
5. A new `power` notification part `{"policy", "scope"}`, and `slot` in the results of `power.get` /
   `power.set_policy` and `slots` in `theme.get`, so a client can tell a service that honours `slot` from one that
   would silently ignore it (an unknown param is ignored by the built services).
6. REFRESH is refused while the display is not ON (ERR 3 `display not on`) and while a pass runs (ERR 3 `busy`).
7. RENAME follows the files channel's built error conventions (an existing target is ERR 2, as WRITE_BEGIN and MKDIR
   report it); it never replaces a target; a change of case only is allowed.
8. Stats: seven stat ids, 1 to 4 shown, the layout in a `[stats_layout]` config section, no `stats.cbor` while the
   layout is the default (profiles, revs and existing tests stay as they are), the device's SUBSCRIBE carries no
   `keys` (the desktop's Live and CPU cores panels need every key), a stale threshold of 3 × the interval, and a
   profile export part.
9. Activity bounds: 200 entries and 30 days, in memory and on disk; entries carry `id` and an optional `data`
   object beside the proposed `t_ms`, `kind`, `title`, `detail`.
10. `devices.select {"device_id"}` persists `[devices] device_id` (the devices feature's own section) instead of
    `[link] endpoint`: the shared config writer writes feature sections only, and a port path changes with the
    USB socket while the device id does not. It applies to the `auto` endpoint only.
11. *Superseded by `docs/contracts/lifecycle/`*: how the app starts the service, its log file and "Open logs" (app
    commands `start_service`, `reveal`, …).
12. `PluginEntry.description` comes from the service's own plugin store only (null for a plugin installed from
    another computer) and is cut to 1024 bytes.

**Amended on 2026-11-14.** The twelve author decisions are confirmed. The Home
wave's contracts ask for these additions, all accepted (`docs/contracts/home/README.md` "Requests to other contracts"
G1 and G2; `docs/contracts/media/README.md` "Requests to other contracts"; this contract's "Open points and requests
to other contracts"):
* **G1.** The stats component declares, in `firmware/components/stats/include/stats_layout.h`,
  `uint32_t stats_layout_interval_ms(void); /* the active layout's interval_ms (1000 for the default); any task */`,
  so Home's strips go stale on the same rule as the Stats screen. gaps1-stats-fw implements it from the layout it
  already keeps; its stub (returning 1000) is part of pre-commit S3 ("Scaffold and shared files"), committed in the
  same commit as the move of Home.
* **G2.** The device's SUBSCRIBE stays without `keys` (as written in "Rows 10 and 11"); if it ever names keys, it
  includes every key Home's strips need (`home::layout(h)` → `HomeLayout::stat_keys()`).
* **Activity kinds.** Two rows are added to the allocation record in "Row 4": `media` (reserved: capability facts
  only, never a title, artist, album or artwork) and `deck_run` (Deck: Quick Action runs, never typed text).
* **Pre-commit S3 and Home.** S3 is done in one commit with moving `screen_home.c` to `firmware/components/home/`
  (Home contract H1, the Home wave's W4), including the `stats_layout.h` stub of G1.

**Method numbers checked free** (built code on `main` and `wave2-fw-integ`, m80-proto, m80-sim, the protocol docs):
control 9 (1–8, 16, 17 are taken; 8 is CHANGED), power 7 (1–6 taken), files 9 (1–8 taken).

**Deviations from the shapes proposed in GAPS.md**, with the reason: row 2 adds `path` to the result; row 3's
`page` is omitted (not `null`) while unknown, like the other optional `DeviceInfo` fields; row 4 adds `id` and
`data`; row 7 adds `slot` / `slots` to results (point 5 above); row 9 refuses every state but ON (GAPS: OFF only),
because a pass in DIM or AMBIENT would run behind a dark or dimmed screen; row 24's "exists" is ERR 2 (built
convention, point 7); row 36 takes `device_id` only (no `path`) and persists it in `[devices]` (point 10).

## Rows and lanes

| row | need | shape | lanes |
|---|---|---|---|
| 2 | Start at login | **moved to `docs/contracts/lifecycle/`**: `m80d login-item`, app commands `login_item` / `set_login_item` | lifecycle-host, lifecycle-bridge, lifecycle-ui |
| 3 | Showing | control GET `ui.page`; control method 9 PAGE_SHOWN EVT `{"page"}`; `status.link.device.page` | gaps1-stats-fw (device), gaps1-core-host, gaps1-ui-core |
| 4 | Recent | `activity.recent {"limit"?, "kinds"?}` → `{"entries"}`; topic `activity`; seam `ActivityLog::register` | gaps1-activity-host (and the emitters in gaps1-power-host, gaps1-files-host), gaps1-ui-core |
| 6 | brightness per scope | policy key `brightness` (0–100 \| null) in `power.*` and POLICY_SET/GET; settings-device key `brightness` owned by power | gaps1-power-fw, gaps1-power-host, gaps1-ui-features |
| 7 | the shared slot | `power.get {"slot"}`, `power.set_policy {"policy", "slot"}`, `theme.get {"slot"}`, `theme.set {"id", "slot"}` | gaps1-power-host, gaps1-theme-host, gaps1-ui-features |
| 9 | Clear ghosting | channel 6 method 7 REFRESH; `power.refresh` | gaps1-power-fw, gaps1-power-host, gaps1-ui-features |
| 10, 11 | stats shown, order, cadence | profile section `stats`; `stats.layout.get/set`; device SUBSCRIBE from the section | gaps1-stats-fw, gaps1-stats-host, gaps1-ui-features |
| 18 | plugin description | `PluginEntry.description` | gaps1-core-host, gaps1-ui-features |
| 24 | rename and move | channel 2 method 9 RENAME `{"from", "to"}`; `files.rename` | gaps1-files-fw, gaps1-files-host, gaps1-ui-features |
| 29 | Open logs | **moved to `docs/contracts/lifecycle/`**: `status.service.log_path` (rule amended); app command `reveal` | lifecycle-host, lifecycle-bridge, lifecycle-ui |
| 30 | last clock sync | `status.service.last_time_sync_ms` | gaps1-core-host, gaps1-ui-features |
| 32 | safe mode in the app | `SerialPortEntry.role` | gaps1-core-host, gaps1-ui-core |
| 33 | M-Panel facts | **dropped: built** (`DeviceStatus.panel`) | — |
| 35 | Start the service | **moved to `docs/contracts/lifecycle/`**: the app manages the service (`start_service`, `stop_service`, `restart_service`, `m80:service`) | lifecycle-bridge, lifecycle-ui |
| 36 | choose the keyboard | `devices.select {"device_id"}`; `devices.list` `selected` | gaps1-core-host, gaps1-ui-core |
| 40 | save an edited theme | `theme.save {"source", "replace"?}` → `{"id"}` | gaps1-theme-host, gaps1-ui-features |

## Compatibility

Every addition is additive. How each degrades:

| addition | old service, new firmware | new service, old firmware | new client, old service | old client, new service |
|---|---|---|---|---|
| GET `ui.page`, PAGE_SHOWN | the EVT is ignored (no feature claims control EVT 9) | GET → ERR 4 `unknown key`: `page` stays omitted | `page` absent: the "Showing" row stays hidden | `page` is an unknown field, ignored |
| POLICY_SET/GET `brightness` | no `brightness` is sent: the keyboard keeps its level; a keyboard change gets ERR 4 as today | POLICY_GET has no `brightness`: the service sends the slot's brightness with control SET `brightness` | `policy.brightness` absent: the slider falls back to `settings.set` as built | the UI ignores `brightness`; an `m80ctl` built before this contract cannot decode `power.get` (its `Policy` refuses unknown keys; m80ctl ships with m80d) |
| REFRESH | never sent | ERR 1 → `power.refresh` answers -32003 | `power.refresh` → -32601: Clear ghosting stays disabled | — |
| RENAME | never sent | ERR 1 → `files.rename` answers -32003 | `files.rename` → -32601: Rename and Move are not offered | — |
| section `stats.cbor` | never built: the device uses its built-in layout and SUBSCRIBEs 1000 ms, which the old service honours | stored in the profile but read by nobody; the device never SUBSCRIBEs; `stats_stream.interval_ms` stays 1000 | `stats.layout.get` → -32601: the panel is read-only, as today | — |
| `slot` params | — | — | the built services ignore an unknown param and would read or write the **active** slot: a client sends `slot` only when `power.get` reported `slot` / `theme.get` reported `slots` | — |
| new methods (`activity.recent`, `devices.select`, `theme.save`; `service.*` is `docs/contracts/lifecycle/`'s) | — | — | -32601: the control is hidden or disabled ("Not available yet"); Save in the theme editor falls back to `theme.import` with a temporary file | — |
| new result fields (`last_time_sync_ms`, `role`, `selected`, `description`, `slot`, `slots`; `log_path` is `docs/contracts/lifecycle/`'s) | — | — | absent = not reported: the dependent control is hidden or disabled | ignored (clients ignore unknown fields; the Rust types decode them with `#[serde(default)]`) |
| `power` notification part `{"policy", "scope"}` | — | — | never sent: the page re-reads `power.get` after its own changes, as today | an unknown part, ignored |

## Row 2 — Start at login

**Moved to `docs/contracts/lifecycle/` (2026-11-14); not built.** The IPC methods `service.login_item.get` / `.set`
specified here were dropped before anything was built: the app manages the login item through the m80d it carries
(`m80d login-item [status|on|off|repair] --json`, app commands `login_item`, `set_login_item`, `use_this_copy`), Start
at login is on by default from the app's first run, and the `LoginItem` shape gains `program`, `health` and
`mechanism`. The seam (`LoginItem`, `LaunchAgent`, `RunKey`, `Unsupported`) moved, extended, to
`host/crates/m80d/src/features/lifecycle/login_item.rs` (lifecycle-host). See lifecycle README "Start at login" and
`ipc.md` §2. The `service` core namespace (`api/service.rs`, S2) now carries `service.stop` and the topic `problems`.

## Row 3 — Showing: the page the keyboard displays now

### Device (control channel)

| what | dir | payload |
|---|---|---|
| GET key `ui.page` (method 7) | host→dev | `{"key": "ui.page"}` → `{"value": text}` |
| method 9 **PAGE_SHOWN** | dev→host EVT | `{"page": text}` |

* The value is the `.name` of the pager page shown now (`UI_SCREEN` registrations: `home`, `stats`, `settings` in
  m80fw today; `deck` and others as features add pages; `[a-z][a-z0-9_]*`, shorter than 16 bytes). A sub-page of a
  page (the Settings page's Theme picker, About, the restart confirmation) counts as that page. Overlays are not
  pages: the ambient clock, the refresh pass and toasts leave the value unchanged, and so does the display being off.
  `""` only before the UI has started (m80fw starts its link after that, so a host never sees it).
* `ui.page` is read-only: SET → ERR 4 `unknown key` (a key without `.set`, `docs/EXTENDING.md`).
* PAGE_SHOWN is sent from the link task (an `M80_TICK`) within 200 ms of a change of the value, while a session is
  live (`appstate_linked()`); several changes within one tick send only the last value. A change while not linked
  is not sent later: the host reads the value after its handshake. Not sent after a HELLO by itself.
* Golden frames: `gaps1_control_get_ui_page_req`, `_rsp`, `_old_err`, `gaps1_control_page_shown_evt`,
  `gaps1_control_page_shown_settings_evt`.
* m80fw: a new self-registering component `firmware/components/ui_page/` (the GET key and the tick; the value is the
  `appstate` UI text `screen` that the pager already publishes), so no core file changes. `dbg.screen` stays as it is.

### Service

* After every handshake m80d sends GET `ui.page` (from the devices feature, spawned off the controller). A text
  value sets the page; ERR 4, any other error or no answer leaves it unknown.
* Every PAGE_SHOWN with a text `page` sets the page; a PAGE_SHOWN that arrives after that GET was sent wins over the
  GET's answer, whichever is processed last. The page is forgotten when the session ends.
* `status` → `link.device.page`: string, **omitted while unknown** (no answer yet, or a firmware without the key),
  like the other optional `DeviceInfo` fields. Every change of the page sends a `link.state` notification (the whole
  `LinkStatus`, as for any other change). `fixtures/ipc_status.json`, `ipc_link_state_page.json`.

UI (gaps1-ui-core): the Overview's "Showing" row shows the page by name ("Home", "Stats", "Settings"; another name
capitalised as given) and is hidden while `page` is absent.

## Row 4 — Recent: one activity history

A feature of m80d, id **`activity`** (`features/activity/`), with no device side. It keeps one bounded history of
things that happened, recorded by the features that know about them through the seam below.

| method | params | result |
|---|---|---|
| `activity.recent` | `{"limit"?: uint, "kinds"?: [text]}` | `{"entries": [Entry]}`, newest first |

Topic **`activity`**, notification method `activity`, params one `Entry`, sent when an entry has been added (in
memory; before it is written to disk). Nothing is sent on subscribe: a client reads `activity.recent` first and
merges notifications by `id`.

`Entry`: `{"id": uint, "t_ms": uint, "kind": text, "title": text, "detail": text, "data": object | null}`.

| field | meaning |
|---|---|
| `id` | strictly increasing, kept across service restarts (with the file; it starts again at 1 if the file is lost) |
| `t_ms` | when it was recorded, the service's wall clock, Unix ms |
| `kind` | one of the kinds in "Activity kinds" (open set: clients show unknown kinds by `title` and `detail`) |
| `title`, `detail` | English text for people, one line each: `title` 1–64 bytes, `detail` 0–128 bytes (longer text is cut at a character boundary) |
| `data` | the kind's facts as a JSON object (at most 1024 bytes serialised; anything else is stored as null), for clients that render their own wording |

* `limit` 1–200, default 50; `kinds` keeps entries of those kinds (an unknown kind matches nothing). Errors:
  `-32602` (`data.key` `limit` or `kinds`). `fixtures/ipc_activity_recent.json`, `ipc_activity_recent_kinds.json`.
* **Bounds** (*decided by the author*): at most **200 entries** (the oldest go first) and none older than **30 days**
  (dropped at start and every hour), in memory and on disk alike. The file `<data dir>/activity.json` is
  `{"v": 1, "next_id": uint, "entries": [Entry, oldest first]}`, replaced atomically (temporary file + rename) at most
  once every 2 s while entries are added, and at shutdown; with the limits above it stays under 300 KiB. A missing,
  unreadable or malformed file means an empty history (logged once); it is replaced at the next write.
* **Never recorded**: file contents, text typed or sent as keystrokes (e.g. a Quick Action that types text),
  clipboard contents, plugin data, credentials. File names, theme ids, computer names, setting values and device
  facts may appear. Emitters are responsible for what they pass; the review of each emitter checks this rule.
* No method clears the history in this pass.
* The data directory is `m80_ipc::paths::data_dir()` unless a test injects another one through
  `ServiceOptions::extensions` (as the theme store's directory is injected); no test writes the real one.
* CLI: `m80ctl activity [--limit N] [--kind KIND]...`.

### Activity kinds (allocation record; a new kind is added here by the maintainer, for exactly one feature)

| kind | owner (feature) | lane | recorded when | `title` | `detail` | `data` |
|---|---|---|---|---|---|---|
| `link` | activity | gaps1-activity-host | a device session starts (`on_linked`) | `Keyboard connected` | `USB · <fw> <fw_ver>` (`USB` for an `auto` or `serial://` endpoint, else the endpoint text) | `{"event": "linked", "generation", "device_id", "fw", "fw_ver"}` |
| `link` | | | a session ends (`on_unlinked`) | `Keyboard disconnected` | the link's `last_error` when it has one, else empty | `{"event": "unlinked", "generation"}` |
| `profile_sync` | profile | gaps1-activity-host | a sync's COMMIT succeeded | `Profile synced to the keyboard` | the section names uploaded, sorted, joined with `, ` (`name` when only the name changed) | `{"rev": hex, "sections": [text]}` |
| `profile_sync` | | | `Profile.error` becomes set (once per error, until the next success) | `Profile sync failed` | the error's message | `{"code": text}` (the `error.code`) |
| `keyboard_setting` | settings_device | gaps1-activity-host | a CHANGED report was answered | `theme`: `Theme picked on the keyboard`; `power.override`: `Keep awake set on the keyboard` / `Sleep now on the keyboard` / `Keep awake turned off on the keyboard`; `brightness`: `Brightness set on the keyboard`; another key: `<key> changed on the keyboard` | ok: the value in words (`paper`, `for 1 h`, `55%`); refused: `Refused: <reason>`; no owner: `Not applied` | the report log entry: `{"key", "value", "outcome", "reason"}` (`host/docs/ipc/settings_device.md`) |
| `transfer` | files | gaps1-files-host | a queued transfer ends `done` or `failed` (not `cancelled`) | `Sent <name> to the keyboard` / `Received <name> from the keyboard`; `Upload of <name> failed` / `Download of <name> failed` | done: `<size> to <remote folder>` / `<size> from <remote folder>`; failed: the error's message | `{"xfer_id", "dir", "remote", "bytes", "state", "error_code"?}` (no local path) |
| `display` | power | gaps1-power-host | a DISPLAY EVT to `on` from `off` or `ambient`; a DISPLAY EVT to `ambient` with `why` `static_watchdog` | `Screen woke` / `Screen protector took over` | the `why` value | `{"state", "from", "why"}` |
| `media` | media | — (later) | reserved, not recorded in the Home wave | — | — | capability facts only; never a title, artist, album or artwork |
| `deck_run` | deck | deck-host | a Quick Action run ends | the button's label | `"ok"` \| `"failed"` \| `"refused"` | `data` = `{"button", "ms"}`; never the action's parameters, its output or typed text |
| `problem` | lifecycle | lifecycle-problems | an `error` or `warning` problem is set (at most once per id per 10 min), and when it clears (`docs/contracts/lifecycle/` "Problems and activity"; added 2026-11-14, *to be confirmed*) | the problem's title, also when it clears (*amended 2026-11-15*, design hand-off: was `Resolved: <title>`) | its detail (cut to 128); `Resolved` when it clears | `{"event": "set" \| "cleared", "id", "severity", "feature"}` (`docs/contracts/lifecycle/fixtures/activity_problem_entries.json`) |

Dim and other transitions are not recorded (they would crowd out everything else). `<name>` is the last path
component of `remote`; `<size>` is bytes in B, KB, MB, GB with one decimal (1000-based, as the Files page).
Reserved for later contracts, not built here: the deck contract allocates its kind for Quick Action runs (suggested
`deck_run`), media its own. Example entries of every kind: `fixtures/activity_kinds.json`.

### Seam: recording entries (owner gaps1-activity-host; emitters gaps1-power-host, gaps1-files-host, later deck)

In `host/crates/m80d/src/features/activity/seam.rs`, re-exported from the feature module:

```rust
/// One entry a feature adds; the log stamps `id` and `t_ms`.
#[derive(Debug, Clone, PartialEq)]
pub struct NewEntry {
    /// A kind this feature registered.
    pub kind: &'static str,
    /// For people; cut to 64 bytes at a character boundary.
    pub title: String,
    /// For people, may be empty; cut to 128 bytes.
    pub detail: String,
    /// The kind's facts: a JSON object of at most 1024 bytes serialised (anything else is stored as null).
    pub data: Option<serde_json::Value>,
}

/// Where a feature records its entries. Never blocks, never fails.
pub trait ActivitySink: Send + Sync + std::fmt::Debug + 'static {
    /// Adds `entry` now. An entry of a kind this sink was not registered for is dropped (logged at warn).
    fn record(&self, entry: NewEntry);
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct ActivityError(pub String);

/// The history, owned by the activity feature.
pub struct ActivityLog { /* ... */ }

impl ActivityLog {
    /// Claims `kinds` (`[a-z][a-z0-9_]{0,23}`, allocated in "Activity kinds") for `feature` and returns the sink
    /// that records them. Called from the feature's `start`. Err if a kind is invalid or already claimed.
    pub fn register(
        &self,
        feature: &'static str,
        kinds: &[&'static str],
    ) -> Result<std::sync::Arc<dyn ActivitySink>, ActivityError>;
    /// The newest `limit` entries, newest first (`activity.recent` without `kinds`; tests read it).
    pub fn recent(&self, limit: usize) -> Vec<m80_ipc::api::activity::Entry>;
}

/// The activity feature's history, or None if that feature is not part of this service.
pub fn activity(h: &crate::service::ServiceHandle) -> Option<std::sync::Arc<ActivityLog>>;
```

Rules (normative for gaps1-activity-host; emitters may rely on them): `record` returns at once (no file or network
I/O on the caller's task) and may be called from any task, including the controller (`on_event`, `on_linked`); an
emitter whose service has no activity feature (`activity(h)` is None, e.g. under `WithoutFeatures`) records nothing
and works as before. `m80_ipc::api::activity::Entry` is the IPC `Entry` above.

**Stub** (maintainer, with the scaffold): the types above and `api::activity::Entry`; `register` validates and
stores the kinds and returns a sink that keeps entries in memory (the newest 200, stamped with `t_ms` and an
increasing `id`); `recent` returns them; no file, no IPC method, no topic. So an emitter's tests check their entries
through `activity(h).unwrap().recent(n)` before the activity lane merges, and keep passing after.

## Row 6 — Brightness per scope

The power feature owns brightness (*decided by the maintainer*): the user's backlight level becomes a key of the
power policy, kept per slot like the rest, sent to the device in POLICY_SET, and the settings-device key
`brightness` (the keyboard's Brightness row) is applied to the active slot.

### Channel 6 (device)

| policy key | range | meaning |
|---|---|---|
| `brightness` | uint 0–100 | the user's backlight level: the same value as control SET/GET `brightness` and INFO `brightness` |

* **POLICY_SET** with `brightness`: the device sets the user level exactly as control SET `brightness` does (the
  backlight through the brightness arbiter, at once; stored under the settings NVS key `brightness`, its only store:
  the policy blob does not carry it). Without the key the level is unchanged. A bad value → ERR 2 `brightness`,
  nothing applied (`gaps1_power_policy_set_brightness_err`); `brightness` is checked after every other key. Setting
  the level causes no display transition; DIM and OFF still cap the duty.
* **Pending keyboard change**: while a keyboard report of `brightness` is pending (`sd_pending("brightness")`), a
  POLICY_SET's `brightness` is not applied (the rest of the policy is): the person's value stays on the screen, and
  the report's answer settles it: ok means the active slot now holds that value (the service's own POLICY_SET for it
  may well have been the one held back); REJECTED reverts the keyboard as built (settings-device "Delivery"; theme's
  rule for picks is the same). Through the power platform ops, so `power_core` stays host-testable.
* **POLICY_GET** always includes `brightness` (the current user level): this is how the service tells this firmware
  from an earlier one (`gaps1_power_policy_get_brightness_rsp`).
* The keyboard's Brightness row is unchanged (settings-device-fw built it): drag sets the backlight live, release
  stores the level and reports `brightness`; REJECTED reverts to the value before the first unanswered change.

### Service

* `Policy.brightness`: uint 0–100 **or null**. Null = this slot sets no brightness: the keyboard keeps its own level.
  Null is the default for every slot, including those written before this contract (*decided by the author*). The
  "this computer" slot starts as a copy of the global one, `brightness` included.
* `PartialPolicy.brightness`: uint 0–100, or null to make the slot set none again (so a full `Policy` read from
  `power.get` is always valid input). Bad → `-32602` `data.key: "brightness"`; in the "first offending key" order it
  comes after `static_limit_s`. `fixtures/ipc_power_set_policy_brightness*.json`.
* Config: `brightness = 55` in `[power.global]` / `[power.computers.<host_id>]`; absent = null (setting null removes
  the key).
* `m80_ipc::api::power::Policy` is a result type and stops refusing unknown keys (`deny_unknown_fields` stays on
  `PartialPolicy`, which must refuse them), so the next key added does not break older Rust clients again.
* **Hand-off**: POLICY_SET carries `brightness` when the policy in effect has one, and omits it when null. After every
  handshake the service sends **POLICY_GET first**, then POLICY_SET as today. If the POLICY_GET answer has no
  `brightness` (or POLICY_GET fails), the device is a firmware before this contract: after each POLICY_SET whose
  policy in effect has a brightness, the service also sends control SET `brightness` with it (the built settings
  key). POLICY_GET failing does not fail the handshake work.
* **Keyboard changes**: at start the power feature registers a `DeviceSettingHandler` for the key `brightness`
  (`settings_device::device_settings(h)`). `apply(value)` is exactly `power.set_policy {"policy": {"brightness":
  value}}` on the active scope: validation, persistence, the `{"policy", "scope"}` notification, POLICY_SET (whose
  `brightness` the device holds back while the report is pending). Answered ok also when nothing changed.
  Rejections: not an integer 0–100 → `not a brightness` (`gaps1_control_changed_brightness_refused_rsp`); the
  configuration could not be written → `could not save`; the device refused the POLICY_SET → `refused`.
* **One owner, no fight**: a change on the keyboard with a computer attached becomes the active slot's value
  through CHANGED; with no computer attached it stays on the keyboard and is never reported (settings-device rule),
  and the next handshake's POLICY_SET replaces it with that computer's slot value when the slot has one.
* `settings.set {"key": "brightness"}` keeps its built meaning (a raw device setting the service does not store);
  the next POLICY_SET restores the slot's value if it has one. The desktop sets brightness with `power.set_policy`.
* New `power` notification part `{"policy": Policy, "scope": Scope}`: sent when the policy in effect or the active
  scope changes (`power.set_policy` on the active slot, a scope switch, a keyboard brightness report); not when only
  the inactive slot changes. On subscribe it is sent last, after `display`, `user`, `override`.
  `fixtures/ipc_power_notification_policy.json`.
* m80-sim: POLICY_SET `brightness` sets the sim's `brightness` setting (INFO, control GET); POLICY_GET reports it; a
  test switch makes the sim behave as a firmware before this contract (no `brightness` in POLICY_GET, the key
  ignored in POLICY_SET, ERR 1 for REFRESH): `power::set_legacy(sim, bool)` in `chan/power.rs`.

UI (gaps1-ui-features): Display & Sleep's Brightness slider sends `power.set_policy {"policy": {"brightness"}}`
(250 ms after the last change and on release) and shows the slot's value, or `status` `brightness` while the slot's
is null; the old Settings screen's slider does the same. Only when `power.get`'s `policy` has no `brightness` member
at all (a service before this contract) does the slider keep using `settings.set` as built.

## Row 7 — Read and write the shared slot while this computer uses its own

### Power

| method | params (new member in bold) | result (new member in bold) |
|---|---|---|
| `power.get` | `{**"slot"?: Scope**}` | as built, plus **`"slot": Scope`**: the slot `policy` belongs to |
| `power.set_policy` | `{"policy", "scope"?, **"slot"?: Scope**}` | `{"policy", **"slot": Scope**}` |

* `power.get {"slot"}`: `policy` is that slot's policy (the "this computer" slot as a copy of the global one while it
  was never written); `scope` is still the active scope and nothing changes. Without `slot`, `slot` equals `scope`.
* `power.set_policy {"policy", "slot"}` applies the keys to that slot **without switching the scope**; the result is
  that slot's full policy. Writing the active slot is exactly `power.set_policy {"policy"}`; writing the inactive one
  changes nothing on the device and sends no notification. Writing the "this computer" slot while it was never
  written first copies the global one (as with `scope`).
* `scope` and `slot` together → `-32602` `data.key: "slot"` (`fixtures/ipc_power_set_policy_slot_scope_error.json`).
  A bad `slot` → `-32602` `data.key: "slot"`.
* `fixtures/ipc_power_get.json`, `ipc_power_get_slot.json`, `ipc_power_set_policy_slot.json`.

### Theme

| method | params (new member in bold) | result (new member in bold) |
|---|---|---|
| `theme.get` | `{"id"?, **"slot"?: Scope**}` | as built, plus **`"slots": {"global": text, "this_computer": text \| null}`** |
| `theme.set` | `{"id"?, "scope"?, **"slot"?: Scope**}` | `{"active"}` as built |

* `theme.get {"slot"}`: `id` … `errors` describe the theme that slot puts in effect (its theme, or `graphite` when
  that theme is gone or fails validation, as for the active slot); `active` is unchanged. `id` and `slot` together →
  `-32602` `data.key: "slot"`.
* `slots` (every `theme.get`): the id each slot holds as stored; `this_computer` is null while that slot was never
  set (it is then a copy of the global one).
* `theme.set {"id", "slot"}` sets that slot's theme without switching the scope. The active slot: exactly
  `theme.set {"id"}`. The inactive slot: only the configuration changes (the section, which carries the effective
  theme, does not; no notification). `slot` without `id`, or with `scope` → `-32602` (`data.key` `id` / `slot`).
  Same validation and errors as `theme.set {"id"}` otherwise.
* `fixtures/ipc_theme_get_slot.json`, `ipc_theme_set_slot.json`, `ipc_theme_set_slot_error.json`.

UI (gaps1-ui-features): Display & Sleep's "All computers" view while this computer uses its own shows the global
slot (`power.get {"slot": "global"}`) and edits it with `{"slot": "global"}`; Appearance rings the global slot's theme
(`slots.global`) in that view and sets it with `theme.set {"id", "slot": "global"}`. Both send `slot` only when the
service reported `slot` / `slots`.

## Row 9 — Clear ghosting from the desktop

| chan 6 method | name | dir | request → response |
|---|---|---|---|
| 7 | REFRESH | host→dev REQ | — (empty payload; a map is ignored) → `{}` |

* The device starts one refresh pass (the protect component's 12 phases of 125 ms, what the Settings row "Clear
  ghosting" and `dbg.power {"refresh": true}` run) and answers at once, without waiting for the pass to end.
* Refused with ERR 3 `display not on` unless the display state is ON (DIM, OFF, AMBIENT), and with ERR 3 `busy`
  while a pass runs (requested or the one before display-off); nothing is started then. A retried REFRESH (same seq)
  is answered from the reply cache and does not start a second pass.
* Golden frames: `gaps1_power_refresh_req`, `_rsp`, `_not_on_err`, `_busy_err`, `_old_err`.

`power.refresh` → `{}` once the device answered. Errors: `-32000` not linked; `-32003` the device has no `power`
capability, or answered ERR 1 (a firmware before this contract; message `the keyboard's firmware cannot clear
ghosting`); `-32001` the device refused (`data.device_code` 3, `device_msg` `display not on` or `busy`); `-32002`
timeout. m80-sim: REFRESH as above against its display state; `power::refresh_count(sim)` counts passes.
`fixtures/ipc_power_refresh*.json`. CLI: `m80ctl power refresh`.

UI (gaps1-ui-features): Clear ghosting is enabled while linked and `display.state` is `on`; its tooltip otherwise:
"Wake the keyboard first"; toast on `-32001` with `busy`: "Clearing is already running".

## Rows 10 and 11 — Which stats the keyboard shows, their order and cadence

### Stat ids

| id | card on the keyboard | value | note | bar | hue | STATS keys |
|---|---|---|---|---|---|---|
| `cpu` | CPU | `cpu` % | `cpu_mhz` GHz · `cpu_temp` °C | `cpu` / 100 | blue | `cpu`, `cpu_mhz`, `cpu_temp` |
| `gpu` | GPU ACTIVE | `gpu` % | `TEMP <gpu_temp>` | `gpu` / 100 | purple | `gpu`, `gpu_temp` |
| `mem` | MEMORY | `mem_used` GB | `OF <mem_total> GB` | used / total | green | `mem_used`, `mem_total` |
| `net` | NETWORK | `net_up`, `net_down` (scaled to 4 characters) | — | none | orange, teal | `net_up`, `net_down` |
| `cpu_temp` | CPU TEMP | `cpu_temp` °C | — | °C / 100 | red | `cpu_temp` |
| `gpu_mem` | GPU MEMORY | `gpu_mem_used` GB | `OF <gpu_mem_total> GB` | used / total | purple | `gpu_mem_used`, `gpu_mem_total` |
| `gpu_temp` | GPU TEMP | `gpu_temp` °C | — | °C / 100 | red | `gpu_temp` |

The first four are the built cards; the last three are new cards in the same style (absent value: "—", empty
track, note `NOT AVAILABLE`, `design/screens/keyboard/stats.md` "Absent"). Hues are this screen's, from the theme's
hue tokens (`design/screens/desktop/stats.md` defaults). *Decided by the author, for the maintainer and design to
confirm (the keyboard design names only the first four).*

### Profile section `stats.cbor` (new section, owner: the stats feature; allocation row in `docs/contracts/profiles/README.md` "Sections": `stats`, 256 bytes)

Canonical CBOR of `{"v": 1, "shown": [text], "interval_ms": uint}`:

| key | meaning |
|---|---|
| `v` | 1 |
| `shown` | 1 to 4 distinct stat ids, in screen order: position 1 to 4 (the built 2 × 2 grid left to right, top to bottom; the design's four rows top to bottom) |
| `interval_ms` | the STATS cadence the device asks for: 1000, 2000 or 5000 from this service |

`fixtures/stats_section_default.json` (`["cpu", "gpu", "mem", "net"]`, 1000: what the device assumes without the
file; the service sends no file for it), `stats_section_example.json`.

### Device: reading the section (gaps1-stats-fw)

* The stats component registers `PROFILE_SECTION(stats_section, .name = "stats", .max_bytes = 256, …)` and keeps
  the layout of the last activation. **Neutral default** (the neutral profile; a host profile without `stats.cbor`;
  TOO_LARGE; UNREADABLE): `shown` `["cpu", "gpu", "mem", "net"]`, `interval_ms` 1000, which is the built screen.
* Reading a present file: not a CBOR map, `v` other than 1, or `shown` not an array → the whole file is ignored
  (default). Otherwise entries of `shown` that are not text or not a known id are skipped, repeats after the first
  are skipped, more than 4 are cut to the first 4, and none left → the default `shown`; `interval_ms` absent, not a
  uint or outside 250–60000 → 1000; unknown keys are ignored. Every case: `fixtures/stats_section_cases.json`.
* The Stats screen draws the positions of `shown`; positions past the end of `shown` are empty (no card). A change of
  layout redraws the screen once (a full repaint, as a page change).
* **SUBSCRIBE** (this replaces the device choosing its own): after every activation while a session is live
  (the handshake's, a COMMIT's, a FORGET's), the device sends system SUBSCRIBE `{"interval_ms": <layout's>}`
  (**no `keys`**: the host keeps sending every key, which the desktop's Live and CPU cores panels need), from the link
  task's tick, never from inside `on_activate`. An ERR or no answer is not retried until the next activation. The
  m80fw built so far never sent SUBSCRIBE, so the built behaviour was the host's default (1 s, every key); m80-sim's
  own `SimConfig::subscribe` and `Sim::subscribe` stay as they are. Golden frames: `gaps1_system_subscribe_req`,
  `_default_req`, `_rsp`.
* Stale: where the keyboard shows stale values (`design/screens/keyboard/stats.md` "Stale"), the threshold is
  3 × `interval_ms` (3 s at 1 s, unchanged), never less than 3 s.
* `dbg.stats_layout` (control GET, diagnostics): `{"shown": [text], "interval_ms": uint, "source": "default" |
  "section", "subscribed": uint | null}` (`subscribed`: the interval of the last SUBSCRIBE answered `{}` in this
  session).

### Service (gaps1-stats-host)

| method | params | result |
|---|---|---|
| `stats.layout.get` | — | `{"shown": [StatId], "interval_ms": uint}` |
| `stats.layout.set` | `{"shown"?: [StatId], "interval_ms"?: uint}` (at least one) | the layout after the change |

* `shown`: 1 to 4 distinct ids of the table above; `interval_ms`: 1000, 2000 or 5000. Errors: `-32602` with
  `data.key` `shown` (not an array, empty, more than 4, a repeat, an unknown id; also when neither member is given) or
  `interval_ms`; `-32004` the configuration could not be written (nothing changed). All or nothing.
* This computer's own (no scope). Persisted in the stats feature's config section (*decided by the author*):

  ```toml
  [stats_layout]
  shown = ["mem", "cpu", "net", "gpu_temp"]
  interval_ms = 2000
  ```

  absent = the default layout; the feature declares it as its `CONFIG` (`ConfigSection { name: "stats_layout" }`)
  and writes it with `config::edit_section`.
* **Section provider** `stats` (`profile::sections(h)`, registered in the feature's `start`): `build()` returns the
  canonical CBOR of the current layout (`stats_section_example.json` byte for byte for that layout), and `Ok(None)`
  (no `stats.cbor`) while the layout is the default one, which the device uses when the file is absent: a computer
  that never chose a layout keeps the profile, the rev and the sync it has today. `max_bytes` 256.
  `stats.layout.set` calls `changed("stats")` when the built content changes and does not wait for the device; it
  works with no device (the profile sync delivers it later).
* Profile part `stats` = `{"shown", "interval_ms"}` (`fixtures/archive_part_stats.json`): `export` writes it (none
  while the layout is the default), `check_import` checks it as `stats.layout.set` does, `apply_import` sets it; an
  archive without the part resets to the default layout.
* The cadence the service uses is unchanged: what the device asked for with SUBSCRIBE (`status.stats_stream`).
  So `stats_stream.interval_ms` shows the new cadence once the device has applied the section. No notification for
  layout changes (only clients change it; a client re-reads after its own `set` and after `profile.import`).
* m80-sim does not read `stats.cbor`; service tests act as the device with `Sim::subscribe`.
* `fixtures/ipc_stats_layout_*.json`. CLI: `m80ctl stats layout [--shown cpu,gpu,mem,net] [--interval-ms 2000]`.

UI (gaps1-ui-features): the Stats page's "Shown on the keyboard" panel (drag order, switches, refusing a fifth;
switching off the last one is refused with the tooltip "Keep at least one stat") and "Update every 1 s / 2 s / 5 s"
call `stats.layout.set`; the Live panel follows `shown`; its stale rule becomes 3 × `stats_stream.interval_ms`.

## Row 18 — Plugin description

`PluginEntry` gains `"description": text | null`: the `description` of the manifest in the service's plugin store
(the copy `plugins.install` keeps), trimmed, cut to 1024 bytes at a character boundary; null when the manifest has
none (or it is blank) or the store has no copy of the plugin (installed from another computer). *Decided by the
author*: the device is not read for it in this pass. `fixtures/ipc_plugins_list.json`. UI (gaps1-ui-features): the
description line under the plugin's name, left out when null.

## Row 24 — Rename and move files

| chan 2 method | name | request | response |
|---|---|---|---|
| 9 | RENAME | `{"from": text, "to": text}` | `{}` |

Moves the file or directory `from` to `to` on the card (any directory, also across directories), keeping its
timestamp. Never replaces anything. Checks, in this order (the first that fails is reported; "no SD card" and a
payload that is not a map are answered as for every files method):

| # | check | ERR |
|---|---|---|
| 1 | `from` and `to` are text | 2 `from: text required` / `to: text required` |
| 2 | the path rules (`docs/protocol/chan-2-files.md` "Paths"), `from` first | 2 `from: <rule's text>` / `to: <rule's text>`; 5 `reserved path` |
| 3 | neither is `/` | 5 `cannot rename the root` |
| 4 | `to` is not inside `from` (`from` + `/` a prefix of `to`, compared as FAT compares names) | 2 `to: inside from` |
| 5 | `from` exists | 4 `not found` |
| 6 | `to` names `from` itself (equal, or equal but for case): equal → `{}` and nothing changes; case only → renamed | — |
| 7 | `to`'s parent exists and is a directory | 4 `parent directory does not exist`; 2 `to: parent is not a directory` |
| 8 | nothing exists at `to` (names compare as FAT compares them: case-insensitively) | 2 `to: already exists` |
| 9 | the rename itself | as other methods' I/O errors (7 `SD card I/O error (<n>)`, 6, 5) |

* RENAME never answers ERR 3 and does not wait for or cancel an upload; an upload whose target directory was moved
  away fails at WRITE_END as a vanished parent does today.
* The case table every implementation runs: `fixtures/files_rename_cases.json`. Golden frames:
  `gaps1_files_rename_req`, `_rsp`, `_not_found_err`, `_exists_err`, `_no_parent_err`, `_inside_err`, `_root_err`,
  `_reserved_err`, `_old_err`.
* m80-sim (`sd.rs`, `chan/files.rs`): the same checks on its directory; names compare case-insensitively
  (Unicode lower case) also on a case-sensitive host file system, and a change of case only renames.

`files.rename {"from", "to"}` → `{}`. The service checks both paths with `validate_path` (`-32602`, `data.key`
`from` / `to`) and refuses `/` for either (`-32602`) before sending. Errors otherwise: `-32000`; `-32003` no `files`
capability, or ERR 1 (a firmware before this contract); `-32001` the device's error (`data.device_code`); `-32002`.
It does not go through the transfer queue. `fixtures/ipc_files_rename*.json`. CLI: `m80ctl files mv FROM TO`.

UI (gaps1-ui-features): Files gains Rename (inline, on the selected row, the New folder field's validation and
"That name is taken." for `to: already exists`) and Move (drag a row onto a folder row or a breadcrumb crumb).

## Rows 29 and 30 — The service's log file and its last clock sync

`ServiceInfo` (`status.service`) gains one member here, always present (gaps1-core-host):

| member | type | meaning |
|---|---|---|
| `last_time_sync_ms` | uint \| null | the service's wall clock when a TIME_SET was last answered by the device (after a handshake, hourly, or `time.sync`); null before the first in this service run; kept across link loss |

* `#[serde(default)]` in `m80_ipc::api::ServiceInfo`, so a client decoding an older service's `status` gets null.
* `fixtures/ipc_status.json`, `ipc_status_not_linked.json`.
* **Row 29 moved to `docs/contracts/lifecycle/`** (2026-11-14): `log_path` (the member, still in these fixtures) is
  that contract's, with its rule amended (m80d writes its own log file with `--log-file`, the standard-error rule
  stays as the fallback, and Windows reports its file), as is "Open logs" (the app command `reveal {"what": "log"}`).
  Its pre-committed line in `api/status.rs` is lifecycle's L3 (`ServiceInfo.process`).

UI: the old Settings screen's clock line (gaps1-ui-features) reads "set 10:12" from `last_time_sync_ms`.

## Row 32 — Safe mode in the app

`SerialPortEntry` (`devices.list`) gains `"role": "keyboard" | "chip_port" | "other"`:

| role | when |
|---|---|
| `keyboard` | `matches` is true (VID/PID and product string equal the configured filter) |
| `chip_port` | VID `303a`, PID `1001`: the chip's USB-Serial-JTAG, present in **safe mode or flash mode** (also while a flashing tool runs); the two cannot be told apart from the port |
| `other` | anything else (including a keyboard running the stock firmware: `303a:4001` without m80fw's product string) |

* The ports are enumerated, never opened. Reading the safe-mode console on the chip's port is out of scope: only the
  user-run hardware tools open that port.
* The reason of a safe-mode start reaches the app only after the next normal start, through INFO `reset_reason` and
  `boot_count` (built: `status.link.device.status`).
* `fixtures/ipc_devices_list.json`. UI (gaps1-ui-core): the States page's port list labels `chip_port` "Keyboard in
  safe mode or flash mode", and the safe-mode banner shows while the link is down and a `chip_port` is listed.
* Problem `devices.safe_mode` (gaps1-core-host, added by `docs/contracts/lifecycle/` "Problem ids"): while the link
  is not linked the devices feature enumerates every 5 s and sets it when a `chip_port` and no `keyboard` port are
  listed; cleared when linked or the `chip_port` is gone.

## Row 33 — dropped: already built

INFO `panel` reaches `status.link.device.status.panel` as `{"early", "late", "seen", "armed"}` (typed
`PanelStatus`, `host/crates/m80-ipc/src/api/status.rs`; `host/docs/ipc/status.md`), with `pogo` beside it and other
shapes in `extra`. Nothing to add; GAPS.md marks the row covered.

## Row 35 — Start the service (Tauri app command)

**Moved to `docs/contracts/lifecycle/` (2026-11-14); not built.** The app starts the service by itself when it is not
reachable, keeps confirming it, restarts it after a crash (with crash-loop detection) and shows one of nine named
states; `start_service` → `{"how"}`, `reveal_log` and the `ProcessRunner` / `Spawned` / `StartEnv` seam of
`host/ui/src-tauri/src/start.rs` are replaced by the lifecycle contract's app commands (`service_state`,
`start_service`, `stop_service`, `restart_service`, `service_log`, `reveal`, `service_details`, …), the `m80:service`
event and the Supervisor's seams (lifecycle README "Service states", "Seams for tests"; `ipc.md` §3). Owners:
lifecycle-bridge, lifecycle-ui.

## Row 36 — Choose between two keyboards

| method | params | result |
|---|---|---|
| `devices.select` | `{"device_id": text \| null}` | `{}` |

`devices.list` gains `"selected": text | null`: the chosen keyboard's device id as stored (also when the endpoint is
not `auto`, where it has no effect), null when any matching keyboard will do (the built behaviour).

* `device_id` is the 12 to 32 lowercase hex digits of `SerialPortEntry.device_id` / HELLO `device_id`; null clears
  the choice. Persisted as `[devices] device_id = "<id>"` in config.toml, the devices feature's own section, written
  with `config::edit_section` (absent = any keyboard). *Decided by the author* (`[link] endpoint` was proposed).
* With the `auto` endpoint the connector picks, on every attempt, the matching port whose `device_id` equals the
  choice; when that keyboard is not attached the link waits (`last_error` `no USB serial device <filter> with id
  <id>`) and does not fall back to another keyboard. When the call changes the choice while the link is linked to a
  different device id, the service ends that session (`SessionHandle::close`), and the next attempt starts at once
  (minimum back-off). Choosing the keyboard already linked, or null while linked, changes no session.
* Any other endpoint (`tcp://`, `serial://`): `-32602` `{"key": "device_id", "reason": "endpoint"}`. A bad id:
  `-32602` `data.key: "device_id"`. The config cannot be written: `-32004` (nothing changed).
* `fixtures/ipc_devices_select*.json`, `ipc_devices_list.json`. CLI: `m80ctl devices select <id> | --any`.

**Seam (gaps1-core-host, in m80-link)**: the `auto` serial connector reads the choice from a shared cell on every
connection attempt (`SerialConnector::auto_with_choice(filter, baud, choice: std::sync::Arc<std::sync::RwLock<Option<String>>>)`,
and `pick_port(ports, choice)` prefers the matching port with that id and returns none when the choice is set and
absent). *Amended by `docs/contracts/lifecycle/`* (`main.rs` moved to lifecycle-host): `main.rs` calls
`m80d::features::devices::connector(&cfg, &endpoint) -> Result<(Arc<dyn Connector>, DeviceChoice), LinkError>` and
inserts the `DeviceChoice` into `ServiceOptions::extensions` (pre-committed with a stub, lifecycle L7); the devices
feature's `connector.rs` (gaps1-core-host) builds the cell from `[devices] device_id` and the connector.

UI (gaps1-ui-core): with two keyboards, each "MASS80 keyboard" row of the port list gets "Use this one"
(`devices.select`), the chosen one "In use".

## Row 40 — Save an edited theme without a temporary file

| method | params | result |
|---|---|---|
| `theme.save` | `{"source": object, "replace"?: bool}` | `{"id": text}` |

Exactly `theme.import` with the source given inline: the same structural check, resolution and validation, the
same rules for a built-in id and an existing user id (refused without `"replace": true`), the same storage (the
canonical file `<data dir>/themes/<id>.json`), not activated; replacing the effective theme updates the section and
sends `active` before `themes`, as import does. The source, serialised compactly, is at most 64 KiB. Errors:
`-32602` `source` absent or larger than 64 KiB (`data.key: "source"`); a structural problem or a failed validation
(`data: {"key": "source", "errors": [Problem]}`); a built-in id, or an existing user id without `replace`
(`data.key: "id"`); `-32004` the theme store is not writable (nothing stored). `fixtures/ipc_theme_save*.json`.
CLI: `m80ctl theme save PATH [--replace]` (reads the file, sends it as `source`).

UI (gaps1-ui-features): the theme client gains `themeSave(source, replace?)`; the theme editor (desktop redesign)
saves with it instead of a temporary file.

## Scaffold and shared files

### Pre-commits by the maintainer, before the lanes branch

| # | what | files |
|---|---|---|
| S1 | the activity feature and the seam stub ("Row 4"): `tools/new-feature.sh activity --lanes service`, then the stub | `host/crates/m80d/src/features/mod.rs` (`activity,`), `host/crates/m80-ipc/src/api/mod.rs` (`activity,`), `host/crates/m80ctl/src/cmd/mod.rs` (`activity,`), `host/crates/m80d/src/features/activity/{mod.rs,seam.rs}`, `host/crates/m80-ipc/src/api/activity.rs` (`Entry`, `TOPICS = ["activity"]`), `host/crates/m80ctl/src/cmd/activity.rs` |
| S2 | the core namespace `service` and the m80ctl command modules that do not exist yet. *Amended by `docs/contracts/lifecycle/` (L2, L5)*: `api/service.rs` holds that contract's types (`service.stop`, the topic `problems`, `API_MAJOR`, `ProcessInfo`, `Problem`, `ExitRecord`, …) instead of `LoginItem`, and it and `cmd/service.rs` are lifecycle-host's | `host/crates/m80-ipc/src/api/mod.rs` (`service,` in `namespaces!`), `host/crates/m80-ipc/src/api/service.rs` (lifecycle `ipc.md` §1 types), `host/crates/m80ctl/src/cmd/mod.rs` (`service,` and `stats,`), `host/crates/m80ctl/src/cmd/{service,stats}.rs` (stubs) |
| S3 | the stats screen moved into its own component, **no behaviour change** (same screen name, order, goldens) | `git mv firmware/components/ui/{screen_stats.c,stats_fmt.c,include/stats_fmt.h,test_host/test_stats_fmt.c}` to `firmware/components/stats/` (+ its `CMakeLists.txt` with `m80_component(SRC_DIRS . INCLUDE_DIRS include REQUIRES ui appstate PRIV_REQUIRES …)` and `test_host/host.mk`); `firmware/components/ui/CMakeLists.txt` (drop `screen_stats.c stats_fmt.c` from `SRCS`), `firmware/components/ui/test_host/host.mk` (drop `stats_fmt.c`); afterwards everything under `firmware/components/stats/` is gaps1-stats-fw's |
| S4 | the section allocation | `docs/contracts/profiles/README.md` "Sections": `\| stats \| gaps1 contract (docs/contracts/gaps1/, "Rows 10 and 11") \| 256 bytes \| gaps1 \|` |
| S5 | the new optional core status fields in the UI's types (two UI lanes read them; lifecycle's U2 adds its own beside them) | `host/ui/src/service/types.ts`: `ServiceInfo.log_path?: string \| null`, `last_time_sync_ms?: number \| null`; `DeviceInfo.page?: string`; `SerialPortEntry.role?: "keyboard" \| "chip_port" \| "other"`; `DevicesList.selected?: string \| null` |
| S6 | the wave-2 seam test's exact lists become subset checks (they would fail as soon as gaps1-stats-host registers the `stats` provider and gaps1-power-host the `brightness` handler; the maintainer tightens them to the new lists at integration) | `host/tests/seams.rs`: `reg.names() == ["theme"]` → contains `"theme"`; `device_settings(..).keys() == ["power.override", "theme"]` and `recent["keys"] == ["power.override", "theme"]` → contain both |

### Files more than one wave touches (name them before Deck and Home branch)

| file | gaps1 lane | why others may need it |
|---|---|---|
| the five Rust registries | S1, S2 | Deck adds `deck` (union merge) |
| `firmware/components/ui/CMakeLists.txt` `SRCS`, `ui/test_host/host.mk` | S3 | Home may move `screen_home.c` out of `ui` the same way: do both moves in one scaffold commit |
| `docs/contracts/profiles/README.md` "Sections" | S4 | Deck sets `deck`'s size; Home's wallpaper keys travel in `theme.cbor` |
| `host/ui/src/service/types.ts` | S5 | any wave adding a core status field |
| `host/crates/m80-ipc/src/api/status.rs`, `host/docs/ipc/status.md` | gaps1-core-host | any wave adding a `status` field (e.g. media) |
| `host/crates/m80d/src/{service.rs,ipc.rs,convert.rs,lib.rs}` | gaps1-core-host | core; lifecycle's L4 pre-commits two lines in `service.rs` |
| `host/crates/m80d/src/main.rs` | lifecycle-host (`docs/contracts/lifecycle/`) | gaps1-core-host's row 36 through the pre-committed `features::devices::connector` call (lifecycle L7); sound's one line |
| `host/crates/m80-link/src/transport.rs` | gaps1-core-host | — |
| `docs/protocol/chan-0-control.md` | gaps1-core-host (method 9, `ui.page`) | a wave that adds a control method or a documented key |
| `host/crates/m80d/src/features/profile/**`, `features/settings_device/**` | gaps1-activity-host (emitters only) | Deck registers a section provider and maybe a settings-device key (both through seams, no file edit) |
| `host/ui/src-tauri/**` (`invoke_handler!` list included) | lifecycle-bridge (`docs/contracts/lifecycle/`) | any wave adding an app command asks the maintainer |
| `host/ui/src/service/{client,tauriClient,mockClient}.ts` | gaps1-ui-core | a wave adding a core client method |
| `host/ui/src/features/overview/**` | gaps1-ui-core | Home's Overview preview (row 5, a later pass) |
| `host/docs/IPC.md` namespace table | integration | every wave |
| `docs/contracts/GAPS.md` status column | this contract | every wave's rows (different lines) |

## Text for the authoritative documents

Each lane adds this text when it builds the row (in its own paths; the contract stays as written).

**`docs/protocol/chan-0-control.md`** (gaps1-core-host): a row after method 8:
`| 9 | PAGE_SHOWN | dev→host EVT | {"page": text} (the pager page shown now changed) | — |`, and after the paragraph on
`build`: "Settings key `ui.page` (GET only; SET → ERR 4): the `.name` of the pager page the keyboard shows now
(`home`, `stats`, `settings`, …; a page's sub-pages count as the page; overlays and the display being off do not
change it). The device sends PAGE_SHOWN `{"page"}` within 200 ms of a change while a session is live; hosts read
`ui.page` after the handshake (`docs/contracts/gaps1/`, "Row 3"; golden frames `gaps1_control_*` in that contract's
`fixtures/vectors.json`). A host without it ignores the EVT."

**`docs/protocol/chan-2-files.md`** (gaps1-files-host): a table row
`| 9 | RENAME | {"from", "to"} | {} — moves a file or directory; never replaces |` and a section "RENAME" with the
check table of "Row 24" and its two bullets.

**`docs/contracts/power/channel.md`** (gaps1-power-host): table row
`| 7 | REFRESH | host→dev | REQ | — → {} (one refresh pass; ERR 3 "display not on" unless ON, ERR 3 "busy" while a pass runs) |`;
after the policy keys: "`brightness` (0–100, optional: the user's backlight level, as control `brightness`; held
back while a keyboard `brightness` report is pending; not stored in the policy blob; POLICY_GET always reports it)
— `docs/contracts/gaps1/` "Row 6"."

**`docs/contracts/power/ipc.md` and `host/docs/ipc/power.md`** (gaps1-power-host): the `slot` param and result
member ("Row 7"), `Policy.brightness` (uint 0–100 \| null, default null) and its config key, `power.refresh` with
its errors, the `{"policy", "scope"}` notification part and its place on subscribe, the POLICY_GET-then-POLICY_SET
order and the control SET fallback, and the keyboard `brightness` handler with its three reasons.

**`docs/contracts/settings-device/README.md` and `channel.md`** (gaps1-power-host): in "Keys" and "Keys in v1" the
`brightness` row becomes `| brightness | uint 0–100 | power (docs/contracts/gaps1/ "Row 6") | power.set_policy
{"policy": {"brightness": value}} |`; "Brightness in v1" gets the note: "Superseded by `docs/contracts/gaps1/`
"Row 6": the power feature owns brightness; the report is applied to the active slot and answered ok, `not a
brightness`, `could not save` or `refused`."

**`docs/contracts/theme/ipc.md` and `host/docs/ipc/theme.md`** (gaps1-theme-host): `theme.get {"slot"}` and
`slots`, `theme.set {"slot"}`, `theme.save`, with their errors ("Row 7", "Row 40").

**`docs/contracts/files/ipc.md` and `host/docs/ipc/files.md`** (gaps1-files-host): `files.rename` ("Row 24").

**`host/docs/ipc/status.md`** (gaps1-core-host): `last_time_sync_ms`; `DeviceInfo.page` and the `link.state`
notification on its change (`log_path` and the other lifecycle members: one row pointing to `ipc/service.md`, by
integration). **`host/docs/ipc/devices.md`**: `role`, `selected`, `devices.select`. **`host/docs/ipc/plugins.md`**:
`description`. **New `host/docs/ipc/service.md`**: lifecycle-host's (`docs/contracts/lifecycle/` "Text for the
authoritative documents").

**`host/docs/ipc/stats.md`** (gaps1-stats-host): `stats.layout.get/set`, `[stats_layout]`, the section, and that
`stats_stream` follows the device's SUBSCRIBE. **New `host/docs/ipc/activity.md`** (gaps1-activity-host): "Row 4"
without the seam.

**`host/docs/IPC.md`** (integration): namespace rows `| core | service.stop | problems (problems) | ipc/service.md |`
(`docs/contracts/lifecycle/`) and `| activity | activity.recent | activity (activity) | ipc/activity.md |`; `devices.select`,
`files.rename`, `power.refresh`, `stats.layout.get`, `stats.layout.set`, `theme.save` added to their rows; the
`subscribe` paragraph's topic list gains `"activity"`.

**`docs/EXTENDING.md`** (integration): "What is still shared" mentions the activity seam beside the profile and
settings-device seams.

## Acceptance tests

Every lane loads the fixtures it names, keeps every existing test passing and runs its test lanes.

**gaps1-power-fw** (host tests under ASan/UBSan with the power platform fakes; emulator):
* POLICY_SET `gaps1_power_policy_set_brightness_req` → user level 55 (`m.ledc.duty()` under the ON cap, control GET
  `brightness` 55, INFO `brightness` 55, kept across a restart); without `brightness` the level is unchanged; `101` →
  `gaps1_power_policy_set_brightness_err`, nothing applied (also not the other keys of that request).
* POLICY_GET answers `brightness` (the vector's shape with the level in force).
* A keyboard brightness drag released with a computer attached (CHANGED pending, not yet answered) then a POLICY_SET
  with another `brightness`: the level stays the keyboard's; after the answer the next POLICY_SET applies.
* REFRESH while ON → `gaps1_power_refresh_rsp` at once and one pass (`dbg.power` `refresh_passes` + 1); while DIM, OFF,
  AMBIENT → `_not_on_err`; during a pass → `_busy_err`; the same seq again → the cached answer, no second pass.

**gaps1-power-host** (`cargo test`, against m80-sim):
* `power.get` / `set_policy` with every `ipc_power_*` fixture; `slot` and `scope` together refused; writing the
  inactive slot sends no POLICY_SET and no notification; writing the active one sends both.
* After a handshake: POLICY_GET then POLICY_SET; brightness in POLICY_SET when set, absent when null; with
  `power::set_legacy(sim, true)` a control SET `brightness` follows each POLICY_SET that has one.
* The `brightness` handler: `apply(55)` sets the active slot (config written, `{"policy", "scope"}` notified,
  POLICY_SET sent); `apply("x")`, `apply(101)` → `not a brightness`; a read-only config → `could not save`; the sim
  refusing POLICY_SET → `refused`. End to end through the settings_device feature: `Sim::request_raw(0, 8, …)` with
  `settings_device_changed_brightness_req`'s payload is answered `settings_device_changed_ok_rsp`'s payload, and with
  `{"key": "brightness", "value": 101}` exactly `gaps1_control_changed_brightness_refused_rsp`'s.
* `power.refresh` → `{}` and `power::refresh_count` + 1; display not on → -32001 (device_code 3); legacy sim → -32003;
  not linked → -32000.
* `display` activity entries for a DISPLAY EVT off → on and on → ambient (`static_watchdog`), none for on → dim
  (through `activity(h).recent`).

**gaps1-files-fw** (host tests on the test file system; emulator with an SD image): every case of
`files_rename_cases.json`, byte-exact ERR payloads for the vector cases; a renamed file keeps its `mtime`; a moved
directory keeps its content; RENAME of `/m80tmp` entries refused; no SD card → ERR 4.

**gaps1-files-host**: the m80-proto typed `Rename` round-trips the vectors (`golden_files.rs`); m80-sim runs every
case of `files_rename_cases.json` (also on a case-sensitive file system); `files.rename` fixtures; `-32602` for a bad
`from` / `to` and `/` without sending anything; ERR 1 → -32003; `transfer` activity entries for a done push, a done
pull, a failed push, and none for a cancelled one; problems `files.no_card` (m80-sim reporting `sd_total` 0) and
`files.card_full` (below max(16 MiB, 1 %), cleared only at max(32 MiB, 2 %)), both cleared at unlink
(`docs/contracts/lifecycle/` "Problem ids", through `problems(&h).list()`).

**gaps1-stats-fw** (host tests; emulator):
* Section parsing: every case of `stats_section_cases.json` gives its `layout` and `source`.
* Emulator: the neutral profile draws the built screen (goldens unchanged); a profile with `stats_section_example`
  draws memory, CPU, network, GPU temperature in that order (`dbg.stats_layout`, golden); after the handshake
  activation the device sends `gaps1_system_subscribe_req` (seq aside) once; the neutral profile sends
  `_default_req`; an ERR answer is not retried; new cards show absent values as specified.
* `ui.page`: GET answers the page shown (`dbg.screen` to switch); PAGE_SHOWN `{"page": "stats"}` follows a switch within
  200 ms while linked, nothing while not linked; SET `ui.page` → ERR 4.

**gaps1-stats-host**: `stats.layout.*` fixtures and errors; persistence in `[stats_layout]` (other sections kept);
the provider's `build()` equals `stats_section_example.json` byte for byte for that layout and is `Ok(None)` for the
default; `changed("stats")` on a change and not for an identical set; export / import round trip with
`archive_part_stats.json`, an archive without the part resets; with the real profile feature and m80-sim,
`stats.layout.set` puts `stats.cbor` on the sim's card and setting the default again removes it; the existing
profile tests pass unchanged; `Sim::subscribe(2000)` → `status.stats_stream.interval_ms` 2000; the problem
`stats.disabled` (info) with `[stats] enabled = false`, none otherwise (`docs/contracts/lifecycle/` "Problem ids").

**gaps1-core-host** (the `service.login_item.*` and log-path tests moved to `docs/contracts/lifecycle/`):
* `status`: `last_time_sync_ms` set after the handshake's TIME_SET and after `time.sync`, null before, kept after the
  link drops.
* Problems (through the lifecycle problems stub, `problems(&h).list()`): `time.sync_refused` set when m80-sim answers
  TIME_SET with ERR and cleared after an ok answer and at unlink; `devices.safe_mode` with a `StaticLister` listing a
  `303a:1001` port and no keyboard while not linked, cleared when linked
  (`docs/contracts/lifecycle/fixtures/problems_examples.json`).
* `features::devices::connector` (row 36): the cell from `[devices] device_id`, the chosen connector.
* Page: with `control::show_page(sim, "stats")` → `status.link.device.page` and one `link.state` notification;
  a GET answer older than a PAGE_SHOWN does not win; a sim without the key (ERR 4) → `page` omitted; unlinked → gone.
* `devices.list` roles from a `StaticLister` (`ipc_devices_list.json`); `devices.select` persists `[devices]`,
  reconnects when linked to another id, refuses a `tcp://` endpoint and a bad id; `pick_port` unit tests (choice
  present, absent, null).
* `plugins.list` `description` from the store, null without a copy, cut at 1024 bytes.

**gaps1-theme-host**: every `ipc_theme_*slot*` and `ipc_theme_save*` fixture; `slots` in every `theme.get`; an
inactive-slot `theme.set` changes the config only (no `changed("theme")`, no notification); `theme.save` stores the
same file `theme.import` stores for the same source, refuses a built-in id and an existing id without `replace`,
and over the effective theme sends `active` then `themes`.

**gaps1-activity-host**: `activity.recent` fixtures, limits and `kinds`; notifications in order; 201 entries keep
the newest 200; an entry older than 30 days is dropped at start; the file round-trips across a restart and a
malformed file starts empty; `register` refuses a taken or invalid kind; title, detail and data limits; `link`
entries on link and unlink; `profile_sync` entries for a sync with uploads, none for a matching rev, one failure entry
per error; `keyboard_setting` entries for ok, rejected and unknown-key reports (fixtures of `activity_kinds.json`);
the problem `profile.sync_failed` set with `Profile.error`'s message, cleared by the next successful sync and at unlink
(`docs/contracts/lifecycle/` "Problem ids").

**gaps1-ui-core** (vitest with the mock client and the fixtures): "Showing" (hidden without `page`), Recent from
`activity.recent {"limit": 5}` plus `activity` notifications merged by `id` ("Nothing has happened yet." when empty;
a `problem` entry by its `title` and `detail`); States: port roles, "Use this one". (Start at login, Open logs, Start
the service and the bridge's tests moved to `docs/contracts/lifecycle/`.)

**gaps1-ui-features** (vitest, mock client and fixtures): brightness slider through `power.set_policy` (value from the
slot, from `status` while null); "All computers" view reading and writing the global slot only when `slot` is
reported; Clear ghosting enabled only while `on`; Appearance ringing `slots.global`; `themeSave`; Files rename (the
taken-name message) and move; Stats "Shown on the keyboard" and "Update every" (`stats.layout.*`, the fifth and
last-one refusals); plugin description line; the clock line from `last_time_sync_ms`.

## Cross-stack scenarios (integration; real m80d against the emulated m80fw)

* `test_link.py`: `dbg.screen stats` → `status.link.device.page == "stats"` within 1 s and a `link.state` notification
  carries it; `status.service.log_path` equals the harness's `m80d.log`; `last_time_sync_ms` is set after linking.
* `test_power.py`: `power.set_policy {"policy": {"brightness": 30}}` → INFO `brightness` 30 and the PWM duty; Brightness
  dragged on the emulated keyboard → `power.get` `policy.brightness` equals it and a `{"policy"}` notification;
  `m80ctl power refresh` → `dbg.power` `refresh_passes` + 1; with the display off → -32001 device_code 3.
* `test_files.py`: push, `m80ctl files mv`, list shows the new name, stat of the old path → device_code 4.
* `test_stats.py`: `m80ctl stats layout --shown mem,cpu,net,gpu --interval-ms 2000` → the profile syncs, the
  emulator's `dbg.stats_layout` shows the order, `status.stats_stream.interval_ms` becomes 2000 within 5 s.
* `test_theme.py`: in the this-computer scope, `theme.set {"id": "paper", "slot": "global"}` → the device's theme is
  unchanged, `theme.get {"slot": "global"}` is paper.
* `test_settings_device.py`: the Brightness scenario ("moving Brightness on the keyboard → ERR 4") becomes the power
  path: the report is answered ok and `power.get` `policy.brightness` holds the value. `host/tests/seams.rs` gets the
  new exact lists (S6).
* `test_activity.py` (new): a `link` entry after start; a push gives a `transfer` entry; a keyboard brightness change
  gives a `keyboard_setting` entry; the history survives an m80d restart (disruptive).

## Open points and requests to other contracts

* **Deck contract**: record Quick Action runs through `activity::activity(h)` (allocate a kind here, suggested
  `deck_run`, with its `data`); never record typed text.
* **Media / Home contract**: the same if media events belong in Recent; Home's move of `screen_home.c` and S3 should
  be one scaffold commit.
* **Design**: the keyboard cards for `cpu_temp`, `gpu_mem`, `gpu_temp`; the desktop pages' "no contract yet" rows
  for these rows can point here; copy added here: "Keep at least one stat", "Wake the keyboard first", "Clearing is
  already running", "Use this one", "Not available on this system".
* **Profiles contract**: section row `stats` (S4).
* Not settled here: descriptions of plugins installed from another computer (the plugin runtime wave can read the
  device's manifest); whether `activity` should also record the display turning off. (Linux login item, Windows
  `log_path` and packaging m80d with the app: `docs/contracts/lifecycle/`.)
