# Channel 7 "profile" (device ↔ service)

Part of the profiles contract (`README.md`); framing and shared rules: `docs/protocol/README.md`. Moves to
`docs/protocol/chan-7-profile.md` at integration. HELLO capability: **`"profile"`**. Golden frames:
`fixtures/vectors.py` → `fixtures/vectors.json`; example payloads `fixtures/*.json` (`fixtures/README.md`).

| method | name | dir | kind | request → response |
|---|---|---|---|---|
| 1 | STATE | host→dev | REQ | — → `{"host_id": bytes(16) \| null, "rev": bytes(8) \| null, "name"?: text, "files"?: {text: bytes(32)}}` |
| 2 | BEGIN | host→dev | REQ | `{"rev": bytes(8), "name": text}` → `{}` |
| 3 | COMMIT | host→dev | REQ | `{"rev": bytes(8), "manifest": {text: bytes(32)}}` → `{}` |
| 4 | ACTIVE | dev→host | EVT | `{"host_id": bytes(16) \| null, "rev": bytes(8) \| null, "source": "cache" \| "sync" \| "neutral"}` |
| 5 | FORGET | host→dev | REQ | `{"host_id": bytes(16)}` → `{}` |
| 6 | LIST | host→dev | REQ | — → `{"profiles": [{"host_id": bytes(16), "name": text, "rev": bytes(8), "bytes": uint, "last_used": uint}], "more": bool}` |

Every request refers to the **session's host**: the `host_id` of the HELLO that started the session (control
channel, v1 clarifications). FORGET and LIST are the only methods that name or show other hosts.

## Methods

**STATE** — what the device has cached for the session's host. `host_id` is the session's host id (null when the
HELLO carried none; `rev` is then null too). `rev` is the cached profile's rev, or null when nothing is cached for
this host. With a `rev`, `name` is the cached profile's name and `files` maps every file of the cached profile
(section files `<name>.cbor`, relative to the profile directory) to its SHA-256, as recorded at its COMMIT. The
host uploads only the files whose hash differs (README "Sync").

**BEGIN** — starts a sync of the session's host's profile: the device discards any earlier staging for this host
and creates an empty staging directory `/hosts/<host_id hex>/.incoming/`, which the host then fills through the
files channel (`/hosts/<host_id hex>/.incoming/<name>.cbor`). A second BEGIN replaces the first. If the device
already holds the maximum number of profiles (16) and none is this host's, BEGIN first evicts the least recently
used profile that is neither active nor this host's.

**COMMIT** — finishes the sync begun with the same `rev`. `manifest` lists **every** file of the new profile (not
only the uploaded ones) with its SHA-256. For each entry the device takes the staged file
`.incoming/<path>` if present, else keeps the current profile's file at that path if its recorded hash equals the
entry's; staged files are hashed again and compared. Then it replaces the profile **atomically** (README "Device
storage"): files of the old profile that the manifest does not list are removed, staged files the manifest does
not list are discarded. The response is sent once the new profile is complete on the card; the activation and its
ACTIVE EVT follow (the EVT may arrive after the response). Nothing changes on any error: the staging and the
BEGIN stay valid, so the host may upload what was missing and COMMIT the same `rev` again.

**ACTIVE** — sent on every activation while a session is live: after each HELLO (the session host's cached
profile, or neutral), after each successful COMMIT (`sync`), and when FORGET removes the active profile
(`neutral`). Activations without a live session (the neutral activation at boot) are not sent. `source`: `cache`
= the session host's profile from the card, at the handshake, whether or not it is current; `sync` = the profile a
COMMIT just installed; `neutral` = no host profile (`host_id` and `rev` null).

**FORGET** — deletes `/hosts/<host_id hex>/` (any host, also the session's own; its staging too). If it was the
active profile the device activates neutral.

**LIST** — every cached profile, most recently used first. `last_used`: Unix seconds of the profile's last
activation (0 when the device had no valid time then); `bytes`: total size of the profile's section files
(`manifest.cbor` not counted). Cut to what fits the negotiated frame, most recently used first; `more` is true
when entries were left out.

## Limits and rules

* `host_id` exactly 16 bytes, `rev` exactly 8 bytes, file hashes exactly 32 bytes; `name` 1–48 bytes of UTF-8.
* A manifest path is a section file name `<section>.cbor`, `<section>` matching `[a-z][a-z0-9_]{0,23}`; no `/`.
  At most 16 entries. `manifest.cbor` is the device's own file and may not be listed.
* The device keeps at most 16 profiles. The channel needs a negotiated `max_frame` of at least 1024 bytes (STATE
  with 16 files); m80d negotiates 4096.
* Unknown map keys are ignored; unknown methods get ERR 1 (protocol rules).

## Errors

| method | ERR | msg | when |
|---|---|---|---|
| any | 2 | the key (`"rev"`, `"name"`, `"manifest"`, `"host_id"`) | a missing or ill-typed key, a value outside the limits above |
| STATE, BEGIN, COMMIT, FORGET, LIST | 4 | `"no sd card"` | no SD card mounted |
| BEGIN, COMMIT | 5 | `"no host id"` | the session's HELLO carried no `host_id` |
| COMMIT | 2 | `"rev"` | no BEGIN with this `rev` in this session (none, another rev, or discarded by a HELLO) |
| COMMIT | 4 | `"missing <path>"` | an entry is neither staged nor kept from the current profile with that hash |
| COMMIT | 7 | `"hash mismatch <path>"` | a staged file does not hash to its entry |
| COMMIT | 6 | `"no space"` | the card is full |
| FORGET | 4 | `"not cached"` | no profile for that host |

Staging (`.incoming/`) is discarded on every HELLO, at boot and by the next BEGIN, so an interrupted sync never
leaves anything active but the previous profile.
