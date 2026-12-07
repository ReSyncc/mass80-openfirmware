# Contract: multi-computer profiles

Behaviour: `docs/DESIGN-profiles-and-deck.md` §1 (this directory wins where they differ). Feature id **`profile`**
(this directory keeps the name `profiles`). Device channel **7** (`channel.md`). Service ↔ UI: `ipc.md`. Fixtures
and golden frames: `fixtures/` (`fixtures/README.md`). Not built yet.

Built in wave 2 together with the theme contract (`docs/contracts/theme/`), whose keyboard theme travels as the
profile section `theme.cbor`; both contracts are built in parallel by six lanes, and every seam between them is
listed under "Seams" with its owner and the stub the other lane builds against.

## Review record

Wave-2 pass by the maintainer (2026-11-13):
1. **Sections and their seams** (theme request 7): the firmware activation notification `PROFILE_SECTION` and the
   service trait `SectionProvider` are defined here, with stubs committed before the lanes branch.
2. **Scope** (theme request 16): `profile.settings_scope` is removed; each feature's own method is authoritative
   for its scope, as in power ("Scope").
3. **Plugin model** ("Plugins and profiles"): installed once on the keyboard, turned on and set up per computer
   through the reserved section `plugins`; the runtime is a later wave.
4. **HELLO `profile_rev` is not used.** The device activates the session host's cached profile at every
   handshake, current or not, and the service compares revisions with STATE afterwards. This gives the same
   result as the earlier rule ("activate if the rev matches") without m80d having to compute a rev inside the
   link layer's HELLO, which is core code no lane owns. Devices ignore the key; m80d keeps omitting it.
5. Defined what the earlier text left open: device storage and atomic replacement, the activation table
   (including link loss, no SD card, no `host_id`), eviction, the rev formula, sync and retry rules, the export
   archive, error codes, and `last_sync_ms` (desktop gap list, `docs/contracts/GAPS.md`).
6. **Decided** (2026-11-13, the editor's recommendations accepted): export and import go through the providers'
   parts, with only the theme part in wave 2 ("Export archive"); a profile stays active after link loss
   ("Activation"); the seam stubs are committed by the maintainer's scaffold ("Seams").

## What a profile is

A profile is the device-facing configuration of one computer, identified by the `host_id` its service sends in
HELLO (16 bytes, stable per install, control channel "Session identity"). It consists of a **name** and a set of
**sections**, one file each (`<section>.cbor`), contributed by features ("Sections"). The computer's service owns
it and is its only writer; the device caches one copy per computer and activates the copy of the computer it is
talking to.

* **Name**: `[profile] name` in the service's config.toml if set (`profile.rename`), else the HELLO `host_name`
  (config `[link] host_name`, else the OS host name). 1–48 bytes of UTF-8: a fallback name has control
  characters removed and surrounding whitespace trimmed, is cut to 48 bytes at a character boundary, and is
  `"Computer"` when nothing is left.
* **rev** (8 bytes): the first 8 bytes of SHA-256 over the canonical CBOR (RFC 8949 §4.2.1, as everywhere in the
  protocol) of `{"name": <name>, "files": {<section file name>: <SHA-256 of the file, bytes(32)>}}`. The same
  name and section bytes always give the same rev, on any computer and across restarts. Example with every value:
  `fixtures/rev_example.json`.
* Shared content-addressed caches (`/cache/icons/`, `/cache/wallpapers/`) are not part of a profile; sections
  refer to their files by SHA-256 and the service uploads missing ones before the COMMIT that refers to them
  ("Sync"; `SectionContent.assets` in "Seams").

## Device storage

```
/hosts/<host_id, 32 lowercase hex>/
  manifest.cbor      {"v": 1, "host_id": bytes(16), "rev": bytes(8), "name": text, "files": {text: bytes(32)}}
  <section>.cbor     one per section the profile has (theme.cbor, ...)
  .incoming/         staging of a sync in progress (BEGIN creates it; a successful COMMIT, HELLO, boot and the next BEGIN clear it)
```

* `manifest.cbor` is written by the device at COMMIT (`files` = the COMMIT manifest) and is what STATE and LIST
  report. A profile directory without a valid `manifest.cbor`, or whose listed files are missing, does not exist
  for any purpose (STATE `rev` null, not activated, not listed) and is removed at boot.
* **Atomic replacement.** After any power loss or reset during a COMMIT the device ends up with either the complete
  previous profile or the complete new one, never a mix; boot finishes or rolls back an interrupted replacement
  before the first activation. How (renames within the card) is the firmware lane's choice; the acceptance tests
  interrupt it at every step.
* At most 16 profiles (BEGIN evicts, `channel.md`). The device records each profile's last activation time and its
  total size for LIST; these do not change the rev. An activation before the device has a valid clock (the
  handshake activation precedes TIME_SET) records 0 and is stamped with the current time as soon as the clock
  becomes valid, so the active profile never looks the least recently used.
* No SD card: no profile can be cached or activated; the device runs on the neutral profile and answers every
  channel 7 request with ERR 4 `"no sd card"`.

## Activation (device)

Exactly one profile is active: a host profile (one cached `/hosts/<id>/`) or the **neutral** profile (no host
profile: every section reads as "none"). Every activation is announced to the registered sections ("Seams",
firmware) and, while a session is live, to the host (ACTIVE).

| situation | active afterwards | `source` | ACTIVE sent |
|---|---|---|---|
| boot | neutral | `neutral` | no (no session yet) |
| HELLO carrying `host_id` H, H cached | H's cached profile, current or not | `cache` | yes |
| HELLO carrying `host_id` H, H not cached | neutral | `neutral` | yes |
| HELLO without `host_id`, or no SD card | neutral | `neutral` | yes |
| COMMIT succeeded | the profile it installed | `sync` | yes |
| FORGET of the active profile | neutral | `neutral` | yes |
| link lost (no frame for 15 s, USB unplugged, service stopped) | unchanged until the next HELLO or restart | — | no |
| FORGET of another profile, eviction, a failed COMMIT | unchanged | — | no |

The handshake activation happens on the link task in the first tick after the HELLO response (within about
100 ms), before the device answers any COMMIT of that session. A profile that stays active after its computer has
gone keeps showing that computer's sections (its theme, its Quick Actions layout); screens that need a live
computer show their own "no computer" state (Deck: the tiles turn Unavailable and a tap says the computer is needed, `docs/contracts/deck/README.md` "Views").

## Sync (service ↔ device)

The service builds **snapshots**: the current content of every section plus the name, and their rev (section
providers: "Seams", service). A sync brings the device's copy of this computer's profile to the latest snapshot:

1. After every handshake with a device advertising `profile` (and a `host_id` in HELLO): STATE and LIST.
2. If STATE's `rev` equals the snapshot's rev: synced (no transfer at all). Otherwise:
3. BEGIN `{rev, name}`; upload, through the files channel, each section file whose SHA-256 differs from STATE's
   `files` (or that STATE does not list) to `/hosts/<id>/.incoming/<section>.cbor`; upload each asset the device
   lacks (files STAT: absent, or another size) to its own path; then COMMIT with the full manifest. On success:
   synced, `last_sync_ms` = now, LIST. (optional, profiles-host follow-up) An asset confirmed present in the current
   session (STAT with the same size, or uploaded) is not STATed again in a later sync of the same session. Today
   every sync STATs every asset: one round trip per icon per label change.
4. When a section changes (`ProfileSections::changed`) or the profile is renamed, a new snapshot is built 200 ms
   after the first change of a burst (never sooner; later changes within the 200 ms join it); if linked and no sync is running, step 3 runs for it. A change during a sync waits for that
   sync to end, then syncs the newest snapshot. One sync at a time; a COMMIT always carries one snapshot.
5. Failures: device busy (files ERR 3: another transfer runs) → retry every 2 s for up to 30 s, then `error.code`
   `busy` and a new attempt every 60 s while linked (and at the next change or handshake); link lost during a
   sync → the device discards the staging at the next HELLO, the next handshake starts again at step 1; any other
   device error → `error` set, retried after the next change or handshake (never in a tight loop). Uploads use
   the files channel directly (`m80_proto::chan::files`), one file at a time; they do not go through the files
   feature's transfer queue and do not appear in `files.transfers`.

The service keeps, in its data directory, the rev the device last confirmed with `last_sync_ms` (for `synced`)
and the last good content of every section (for failing providers), so both survive restarts.

**The first snapshot of a service run.** Providers register synchronously in their feature's `start` (which runs
for every feature before the controller delivers the first `on_linked`). The profile feature builds every
registered provider once before its first sync; until a provider's first build of this run, its section is the
persisted last good content. So the first handshake after a start never syncs a profile that is missing a
section only because its provider had not built yet.

## Sections

A section is one file `<section>.cbor` of a profile, owned by exactly one feature, at most its registered size.

| section | owner | size limit | status |
|---|---|---|---|
| `theme` | theme contract (`docs/contracts/theme/`, "Profile section `theme.cbor`") | 8192 bytes | wave 2 |
| `deck` | deck contract (`docs/contracts/deck/`, "Profile section `deck.cbor`") | 262144 bytes | deck wave |
| `stats` | gaps1 contract (`docs/contracts/gaps1/`, "Rows 10 and 11") | 256 bytes | gaps1 |
| `home` | home contract (`docs/contracts/home/`, "The profile section `home.cbor`") | 1024 bytes | Home wave |
| `plugins` | this contract, "Plugins and profiles" | 8192 bytes | **reserved** — name and placeholder shape only |
| `manifest` | the device | — | reserved: never a section |

A feature's section content is opaque to this feature: the device hands the bytes to the registered consumer, the
service takes them from the registered provider. Names match `[a-z][a-z0-9_]{0,23}`; the table above is the
allocation record (a new section is added here by the maintainer).

## Plugins and profiles

**Normative now** (the model every contract and screen follows; `design/patterns/plugin-kit.md` rule 12,
`design/patterns/scope.md`):
1. A plugin **package is installed once, on the keyboard**: its files live on the SD card under `/plugins/<id>/`
   and are shared by every computer. Installing, upgrading and uninstalling act for every computer
   (`docs/protocol/chan-3-plugins.md`).
2. **Whether a plugin is turned on, and its settings, are per computer**: they belong to that computer's profile
   and travel as the profile section `plugins`. A plugin turned on for one computer is off while another
   computer's profile is active, unless that computer turned it on too.
3. A two-part plugin's **computer part** (`host.wasm`) is **installed per computer**, in that computer's service.
   A keyboard plugin whose package declares a computer part that the current computer's service does not hold is
   in the state **"computer part not installed"** on that computer: it cannot be turned on there, and the desktop
   shows that state with the action to install the computer part (`design/screens/desktop/plugins.md`).

**Reserved** (defined by the plugin runtime wave, not built now; no lane writes or reads it in wave 2):
* The section `plugins.cbor`, placeholder shape `{"v": 1, "on": [text], "settings": {text: map}}`: `on` = the ids of
  the plugins turned on for this computer, in install order; `settings` = per plugin id, that plugin's settings for
  this computer (opaque to everything but the plugin). The runtime wave fixes the shape, limits and fallbacks.
* How the "computer part not installed" state is reported (`plugins.list`), installing only the computer part,
  and per-computer enabling over IPC.
* Until then the built behaviour stays: channel 3 ENABLE/DISABLE and `plugins.enable`/`plugins.disable` act on the
  keyboard for every computer.

## Scope

Some settings can be shared by every computer ("global") or be one computer's own ("this computer"). The **feature
that owns a setting is authoritative for its scope**, through its own IPC method, exactly as power does: theme
`theme.set {"scope"}` / `theme.get` `active.scope`, power `power.set_policy {"policy": {}, "scope"}` / `power.get`
`scope`. This contract has no scope method (`profile.settings_scope` is removed). A scoped feature puts the value
of its active scope into its section (theme) or sends it over its own channel (power), so the device never sees a
scope. Wallpaper scope is the theme's (`docs/contracts/imaging/` "Scope"); brightness scope is the power policy's (`docs/contracts/gaps1/README.md` "Row 6"); Quick Actions and plugin
on/off and settings are always per computer.

## Export archive

`profile.export` writes, and `profile.import` reads, one UTF-8 JSON file (default extension `.m80profile`, at most
4 MiB):

```json
{"format": 1, "kind": "m80profile", "name": "Work Mac", "exported_ms": 1794500000000,
 "parts": {"theme": {"scope": "this_computer", "this_computer": "dusk", "user_themes": []}}}
```

* `format` 1 and `kind` `"m80profile"` are required (else "not a profile"); `name` and `exported_ms` are
  informational. `parts` maps a section name to that section provider's **part**: the provider's own
  per-computer configuration as a JSON object (not the device bytes: e.g. Quick Actions with their actions),
  defined by the owning contract (theme: `docs/contracts/theme/README.md` "Profile part").
* Export: every provider whose `export()` returns a part. Import (`replace` true): every registered provider gets
  its part, or none if the file has no part for it (the provider resets its per-computer configuration to its
  defaults); parts for unknown sections are ignored. All providers check their part before any applies.
  Example: `fixtures/archive_example.json`.

## Seams

Every seam has one owning lane, a signature fixed here, and a **stub committed by the maintainer together with
the scaffold, before the lanes branch** (`docs/contracts/README.md` "Seams between lanes"). The owning lane
replaces the stub's body and keeps the signature; the other lanes build and test against the stub or their own
fakes.

### Firmware: section activation (owner `profiles-fw`; consumers `theme-fw` (sections), `settings-device-fw` (`profile_active_name` for the Computer row and the chip); later `deck-fw`)

In `firmware/components/profile/include/profile.h`, registered in the style of `m80_reg.h` (static struct linked
into a sorted list by a constructor before `app_main`; the consumer component `REQUIRES profile` and is linked
whole-archive):

```c
typedef enum { PROFILE_SOURCE_NEUTRAL = 0, PROFILE_SOURCE_CACHE = 1, PROFILE_SOURCE_SYNC = 2 } profile_source_t;

typedef struct {
    profile_source_t source;
    bool has_host;                /* false for the neutral profile */
    uint8_t host_id[16];          /* valid when has_host */
    uint8_t rev[8];               /* valid when has_host */
    char name[49];                /* the profile's name, "" for neutral */
} profile_activation_t;

typedef enum {
    PROFILE_SECTION_NONE = 0,     /* neutral profile: no host profile is active */
    PROFILE_SECTION_ABSENT,       /* the active host profile has no <name>.cbor */
    PROFILE_SECTION_PRESENT,      /* data, len: the whole file */
    PROFILE_SECTION_TOO_LARGE,    /* the file is larger than max_bytes (not read) */
    PROFILE_SECTION_UNREADABLE,   /* an I/O error while reading it */
} profile_section_status_t;

typedef struct {
    profile_section_status_t status;
    const uint8_t *data;          /* PRESENT only; valid until the callback returns */
    size_t len;
} profile_section_data_t;

typedef struct profile_section {
    struct profile_section *next; /* registry use */
    const char *id;               /* set by the macro */
    const char *name;             /* section name, [a-z][a-z0-9_]{0,23}: file "<name>.cbor" */
    uint32_t max_bytes;           /* largest file handed over (theme: 8192) */
    int order;                    /* callbacks run in ascending order, ties by id */
    void (*on_activate)(void *ctx, const profile_activation_t *a, const profile_section_data_t *d);
    void (*on_store_changed)(void *ctx);  /* optional: after every COMMIT, FORGET and eviction */
    void *ctx;
} profile_section_t;

/*   PROFILE_SECTION(theme_section, .name = "theme", .max_bytes = 8192, .order = 100,
 *                   .on_activate = theme_on_activate, .on_store_changed = theme_on_store);   */
#define PROFILE_SECTION(id_, ...)                                                                      \
    static profile_section_t profile_section_##id_;                                                   \
    M80_REG_CTOR(profile_section_##id_##_ctor) { profile_section_register(&profile_section_##id_); }  \
    static profile_section_t profile_section_##id_ = { .id = #id_, __VA_ARGS__ }

void profile_section_register(profile_section_t *s);

/** The active profile (any task; a consistent copy). */
void profile_active(profile_activation_t *out);
/** The active host profile's name into buf (NUL-terminated, cut to n); false (buf "") for the neutral profile. */
bool profile_active_name(char *buf, size_t n);

/** Calls fn once per cached profile with that profile's section `name` (status ABSENT, PRESENT, TOO_LARGE or
 *  UNREADABLE; data valid during fn). Link task only. Returns the number of profiles visited. For clean-up of
 *  shared caches (theme: /cache/wallpapers/). */
size_t profile_each_section(const char *name,
                            void (*fn)(void *ctx, const uint8_t host_id[16], const profile_section_data_t *d),
                            void *ctx);
```

Rules (normative for profiles-fw; consumers may rely on them):
* The boot activation is the hook `M80_INIT(profile_boot, M80_PHASE_SETTINGS, 900, …)`: a consumer that needs its
  own initialisation first (theme-fw reading its NVS key) does it at `M80_PHASE_SETTINGS` with an order below 900,
  or lazily inside `on_activate`. The boot activation is also the start-up stage `profile` of the start-up screen
  (`components/boot`, `boot_stage.h`): the profile component signals it, begun right before the first section's
  callback and done right after the last (integration, 2026-11-13; boot-screen's order-899 marker is gone).
* **Every activation calls every registered section's `on_activate` exactly once**, in order, also when the
  section's bytes did not change (a consumer makes re-applying identical content a no-op). What a consumer sees:
  `neutral` → status NONE; `cache` → the cached file of the session's host (PRESENT, ABSENT, TOO_LARGE or
  UNREADABLE); `sync` → the file the COMMIT just installed (same statuses).
* Tasks: the boot activation (neutral) runs on the main task at `M80_PHASE_SETTINGS` — before the UI is built,
  so a consumer's state is in place for the first frame (no SD card access is needed for neutral); every other
  activation runs on the link task. Callbacks must not block on the link (they may take the LVGL lock, e.g.
  `ui_theme_apply`, and read the card).
* `on_store_changed` runs on the link task after the activation callbacks of a COMMIT, after a FORGET (and its
  neutral activation, if any) and after an eviction; consumers clean shared caches there with
  `profile_each_section`.
* `profile_active_name()` is for screens that show the computer's name (the Settings page chip); for the neutral
  profile they fall back to the HELLO `host_name` (`appstate_get_host_name`).

**Stub** (maintainer, with the scaffold): `profile.h` as above; `profile_section_register` keeps the list;
the `M80_INIT(profile_boot, M80_PHASE_SETTINGS, 900, …)` hook calls every registered section once with the neutral activation
(source NEUTRAL, status NONE); `profile_active` reports neutral; `profile_active_name` returns false;
`profile_each_section` visits nothing and returns 0. So a consumer gets its boot activation against the stub, and
tests every other source through its own test hook (theme: `dbg.theme_act`).

### Service: section providers (owner `profiles-host`; consumer `theme-host`; later `deck-host`, plugins)

In `host/crates/m80d/src/features/profile/section.rs`, re-exported from the feature module:

```rust
/// One section's content for a snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionContent {
    /// The file `<name>.cbor`, at most `max_bytes()`.
    pub bytes: Vec<u8>,
    /// Files in the device's shared caches this section refers to (uploaded before the COMMIT).
    pub assets: Vec<SectionAsset>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionAsset {
    /// Device path, e.g. "/cache/wallpapers/<sha256 hex>".
    pub remote: String,
    pub sha256: [u8; 32],
    pub size: u64,
    /// Where the service reads the bytes when the device lacks the file.
    pub local: std::path::PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct SectionError(pub String);

pub trait SectionProvider: Send + Sync + 'static {
    /// Section name ([a-z][a-z0-9_]{0,23}), allocated in docs/contracts/profiles/README.md "Sections".
    fn name(&self) -> &'static str;
    /// Size limit of the section file (theme: 8192).
    fn max_bytes(&self) -> usize;
    /// The section for the next snapshot; Ok(None) = this computer's profile has no such file.
    fn build(&self) -> Result<Option<SectionContent>, SectionError>;
    /// This computer's configuration for profile.export (README "Export archive"); None = nothing to export.
    fn export(&self) -> Result<Option<serde_json::Value>, SectionError> { Ok(None) }
    /// profile.import, phase 1: may `part` (None = the file has no part) be applied? Changes nothing.
    fn check_import(&self, part: Option<&serde_json::Value>) -> Result<(), SectionError> { let _ = part; Ok(()) }
    /// profile.import, phase 2: apply and persist `part` (None = reset to defaults), all or nothing for this
    /// provider; call `changed()` afterwards as for any other change.
    fn apply_import(&self, part: Option<&serde_json::Value>) -> Result<(), SectionError> { let _ = part; Ok(()) }
}

/// The registry, owned by the profile feature.
pub struct ProfileSections { /* ... */ }

impl ProfileSections {
    /// Registers a provider (from the owning feature's `start`). Err if the name is taken or invalid.
    pub fn register(&self, provider: std::sync::Arc<dyn SectionProvider>) -> Result<(), SectionError>;
    /// The provider's content may have changed: build a new snapshot 200 ms later (never sooner) and sync it.
    /// Never blocks and never fails; returns at once.
    pub fn changed(&self, name: &str);
}

/// The profile feature's registry, or None if the profile feature is not part of this service.
pub fn sections(h: &crate::service::ServiceHandle) -> Option<std::sync::Arc<ProfileSections>>;
```

Rules (normative for profiles-host; providers may rely on them):
* **When `build()` is called**: once after `register`, 200 ms after a `changed(name)` (never sooner; calls
  within those 200 ms give one build), and never concurrently with itself; on the profile feature's own task. It must not block
  (no device or network I/O); it encodes from the provider's in-memory state.
* **Atomicity with COMMIT**: a snapshot holds the latest content of every section; a sync uploads and COMMITs
  exactly one snapshot, and the device replaces the whole profile at once, so sections that changed together
  reach the device together and a provider's content is never half-applied. `changed()` does not wait for the
  device; the provider's own IPC call has already returned (theme `ipc.md` "Device delivery").
* **When a provider fails** (`build()` returns Err, panics, or returns more than `max_bytes()`): the snapshot keeps
  that section's last good content (persisted, so also after a restart), or leaves the file out if the provider
  never built successfully; `Profile.sections[].error` carries the message and the `profile` notification is
  sent; every other section and the sync proceed. The next `changed()` builds again.
* `export`, `check_import`, `apply_import` run only inside `profile.export` / `profile.import`, on the profile
  feature's task.

**Stub** (maintainer, with the scaffold): the types and trait above; `ProfileSections::register` stores
providers (refusing duplicate or invalid names), `changed` does nothing; the scaffolded `ProfileFeature` holds an
`Arc<ProfileSections>` and `sections(h)` returns it. A provider is unit-tested by calling its methods directly.

### UI

No shared UI code between the two features. `profiles-ui` reads and switches theme scope over IPC with its own
client methods `profileThemeScope(): Promise<Scope>` (`theme.get` → `active.scope`) and
`profileSetThemeScope(scope)` (`theme.set {"scope"}`), and power scope with the existing `powerGet` /
`powerSetPolicy` of the built power feature. `theme-ui` reads this computer's name with its own client method
(theme contract). The method names are distinct, so the registry test's "no two features define the same method"
holds.

## Lanes and ownership

| lane | branch | may touch |
|---|---|---|
| firmware | `profiles-fw` | `firmware/components/profile/**` (store on the card, manifest, atomic replacement and boot recovery, eviction, activation and the `PROFILE_SECTION` registry, channel 7 handler + `"profile"` capability, `dbg.profile`, its `test_host/`), `tests/test_m80fw_profile*.py` |
| service | `profiles-host` | `host/crates/m80d/src/features/profile/**` (snapshot + rev, `ProfileSections`, sync engine, persistence, export/import, IPC), `host/crates/m80-ipc/src/api/profile.rs`, `host/crates/m80ctl/src/cmd/profile.rs`, `host/crates/m80-proto/src/chan/profile.rs`, `host/crates/m80-proto/tests/golden_profile.rs`, `host/crates/m80-sim/src/chan/profile.rs` (the simulated device side of channel 7 on the sim's SD directory), `host/tests/profile*.rs`, `host/docs/ipc/profile.md` |
| ui | `profiles-ui` | `host/ui/src/features/profile/**` (route id `profiles` replaces the "Soon" entry: the Computers page — name, sync state, last synced, profile id, export/import, profiles on the keyboard with forget, the "What is shared" scope rows) |
| integration | maintainer | this contract, the seam stubs above, `tests/crossstack/test_profile.py`, `docs/protocol/chan-7-profile.md`, the registry lines |

Registry lines and stubs: `tools/new-feature.sh profile --chan 7 --lanes firmware,service,ui,crossstack` (no
`contract` lane: this directory exists), then the seam stubs above, before the lanes branch.

`dbg.profile` (control GET, diagnostics): `{"active": {"host_id": bytes(16) | null, "rev": bytes(8) | null,
"source": text}, "activations": uint, "sections": [{"name": text, "status": "none" | "absent" | "present" |
"too_large" | "unreadable", "bytes": uint}], "cached": uint, "incoming": bool}` (sections of the last activation, in
registration order).

## Acceptance tests

Firmware (host tests under ASan/UBSan; emulator with an SD image, virtual time, the test acting as the host):
* Store host tests: manifest round trip; COMMIT with staged files, with kept files, with a file neither staged nor
  kept (ERR 4 `missing theme.cbor`), with a staged file of the wrong hash (ERR 7), with another rev than BEGIN
  (ERR 2 `rev`), with a bad path or 17 entries (ERR 2 `manifest`); files the manifest does not list are removed;
  a 17th host's BEGIN evicts the least recently used profile and never the active one or the session's.
* Atomic replacement: a reset injected (test-build hook) at every step of a COMMIT leaves, after reboot, exactly
  the previous or the new profile, complete, and no staging.
* Activation host tests: every row of "Activation"; every registered section called exactly once per activation,
  in `order`, with statuses NONE, ABSENT, PRESENT, TOO_LARGE (a file of max_bytes + 1) and UNREADABLE (fault
  hook); `on_store_changed` after COMMIT, FORGET and eviction only.
* Emulator: each request vector of `fixtures/vectors.json` gets its response vector byte for byte from a matching
  SD state; ACTIVE EVTs equal `profile_active_cache` / `_sync` / `_neutral` (seq aside); two hosts alternating
  across device restarts get their own profile each time (`dbg.profile`); neutral before any HELLO and after a
  HELLO without `host_id`; no SD card → neutral, every request ERR 4; a HELLO or restart between BEGIN and COMMIT
  leaves the previous profile active and removes the staging; FORGET removes the files (and activates neutral
  when it was active); the active profile stays active after the link is lost; LIST order and `more` when cut.

Service (`cargo test`, against `m80-sim` with fake providers; fixtures from `fixtures/`):
* rev of `fixtures/rev_example.json` inputs equals its `rev`; rename changes the rev, identical content does not.
* Matching rev → STATE and LIST only, zero file transfers; one changed section → exactly one upload, the
  unchanged ones listed in the COMMIT manifest only; an asset missing on the device is uploaded before the
  COMMIT, a present one is not.
* A provider returning Err, panicking or exceeding `max_bytes` → the last good content stays (also after a
  service restart), `sections[].error` set, other sections still sync; the next `changed()` recovers.
* Link drop during a sync → nothing active changes on the device, the next handshake syncs; files busy → retried;
  STATE ERR 4 → `error.code` `no_sd_card`; a device without `profile` → `unsupported`, no channel 7 request sent.
* Two m80d instances (different config dirs and `host_id`s) taking turns against one m80-sim with a persistent SD
  directory: each sees its own profile active, and a second turn with no change transfers nothing.
* IPC: `fixtures/ipc_profile_*.json`; rename rules; export → import round trip with two fake providers; a part
  refused in `check_import` → `-32602`, nothing applied; `replace: false` → `-32602`; forget of the own id →
  `-32602` `reason` `own`; `profile` notifications on subscribe and on every change.
* m80-sim channel 7: every row of `channel.md` "Errors" and the vectors.

UI (vitest, mock client answering with `fixtures/ipc_profile_*.json`):
* Computers page from `ipc_profile_get.json`: name inline edit calls `profile.rename` on Enter and blur, Escape
  restores, empty and too-long names are refused before sending; the sync pill follows
  `design/screens/desktop/computers.md` "Sync states" from `synced`, `syncing`, `active_on_device` and the link
  state; "Last synced" shows `last_sync_ms` and is hidden when null; profile id in groups of four.
* On the keyboard: this computer first, then by `last_used`; Forget (not on the own row) after the confirmation
  calls `profile.forget_on_device`; without a keyboard the last list shows with Forget disabled.
* Export and import (import confirmed as a replacement, sends `"replace": true`); errors shown as the design says.
* What is shared: the theme row calls `theme.set {"scope"}` (via `profileSetThemeScope`), the sleep row
  `power.set_policy {"policy": {}, "scope"}`; wallpaper and brightness disabled ("Not available yet"); Quick
  Actions and Plugins show their fixed text.

Cross-stack (integration): two `m80d` instances with different config dirs taking turns against one emulated
firmware with a persistent SD image; with the theme feature merged, `m80ctl theme set paper` reaches the emulated
device through a sync (theme contract).
